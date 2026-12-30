use {
  std::{net::SocketAddr, process::Stdio, time::Duration},
  tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader, Lines},
    net::{TcpListener, TcpStream},
    process::{ChildStderr, Command},
    time::{Instant, timeout, timeout_at},
  },
  tokio_rustls::{
    TlsAcceptor,
    rustls::{ServerConfig, pki_types::PrivatePkcs8KeyDer},
  },
};

async fn serve_capsule(
  listener: TcpListener,
  root: &str,
) -> anyhow::Result<()> {
  let certificate =
    rcgen::generate_simple_self_signed(vec!["localhost".into()])?;
  let key = PrivatePkcs8KeyDer::from(certificate.key_pair.serialize_der());
  let configuration = ServerConfig::builder()
    .with_no_client_auth()
    .with_single_cert(vec![certificate.cert.into()], key.into())?;
  let acceptor = TlsAcceptor::from(std::sync::Arc::new(configuration));

  for (path, response) in [
    (
      "/robots.txt",
      "22 text/plain; charset=utf-8\r\nUser-agent: webproxy\nDisallow: \
       /private # local\n",
    ),
    ("/start", "32 /page\r\n"),
    (
      "/page",
      "20 text/gemini\r\n# *Title*\n=> /a.png?q#top Photo\n=> /raw?q#top \
       Notes\n",
    ),
    ("/missing", "51\r\n"),
    ("/gone", "52 A & B\r\n"),
    ("/ask", "10 Question\r\n"),
    ("/ask?a%2Bb", "32 /answer?a%2Bb\r\n"),
    ("/answer?a%2Bb", "20 text/gemini\r\nReceived\n"),
    ("/plain", "20 text/plain\r\nOriginal bytes\n"),
  ] {
    let (stream, _) = listener.accept().await?;
    let mut stream = BufReader::new(acceptor.accept(stream).await?);
    let mut request = String::new();

    stream.read_line(&mut request).await?;
    assert_eq!(request, format!("{root}{path}\r\n"));
    stream.write_all(response.as_bytes()).await?;
    stream.shutdown().await?;
  }

  Ok(())
}

async fn listening_port(
  stderr: &mut Lines<BufReader<ChildStderr>>,
  label: &str,
) -> anyhow::Result<u16> {
  while let Some(line) = stderr.next_line().await? {
    eprintln!("{line}");

    if let Some((_, address)) = line.split_once(label) {
      return Ok(address.parse::<SocketAddr>()?.port());
    }
  }

  anyhow::bail!("proxy closed stderr before reporting {label}")
}

async fn exchange(port: u16, request: &str) -> anyhow::Result<String> {
  let mut stream = TcpStream::connect(("127.0.0.1", port)).await?;
  let mut response = String::new();

  stream.write_all(request.as_bytes()).await?;
  stream.read_to_string(&mut response).await?;

  Ok(response)
}

async fn exercise_proxy(
  port: u16,
  http09_port: u16,
  host: &str,
) -> anyhow::Result<()> {
  let get = async |path: &str| {
    let request = format!(
      "GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n"
    );

    exchange(port, &request).await
  };
  let page = get("/start").await?;

  assert!(page.starts_with("HTTP/1.1 200"));
  assert!(page.contains("<title>Title</title>"));
  assert!(page.contains("<img src=\"/a.png?q#top\""));
  assert!(page.contains(&format!("href=\"/proxy/{host}/raw?q#top\"")));
  assert!(get("/private").await?.starts_with("HTTP/1.1 403"));

  for (path, status, body) in [
    ("missing", "HTTP/1.1 404 Not Found", "<p>404 Not Found</p>"),
    ("gone", "HTTP/1.1 410 Gone", "<p>A &amp; B</p>"),
  ] {
    let response = get(&format!("/nocss/{host}/{path}")).await?;
    let (headers, content) = response.split_once("\r\n\r\n").unwrap();

    assert_eq!(headers.lines().next(), Some(status));
    assert_eq!(content, body);
  }

  assert!(get("/ask").await?.contains("<form method=\"post\">"));

  let oversized_form = format!("input={}", "a".repeat(33_000));

  for (body, status, message) in [
    ("other=bad", 400, "400 Bad Request"),
    (oversized_form.as_str(), 413, "413 Payload Too Large"),
    ("input=a%2Bb", 200, "Received"),
  ] {
    let request = format!(
      "POST /ask HTTP/1.1\r\nHost: localhost\r\nConnection: \
       close\r\nContent-Type: \
       application/x-www-form-urlencoded\r\nContent-Length: {}\r\n\r\n{body}",
      body.len()
    );
    let response = exchange(port, &request).await?;
    let (headers, content) = response.split_once("\r\n\r\n").unwrap();

    assert!(headers.starts_with(&format!("HTTP/1.1 {status}")));
    assert!(
      headers
        .lines()
        .any(|line| line.eq_ignore_ascii_case("cache-control: no-store"))
    );
    assert!(content.contains(message));
    assert!(!response.contains("a%2Bb"));
  }

  assert!(exchange(http09_port, "GET plain\r\n").await?.is_empty());
  assert_eq!(
    exchange(http09_port, "GET /plain\r\n").await?,
    "Original bytes\n"
  );

  Ok(())
}

#[tokio::test]
async fn proxies_a_local_capsule_over_both_http_listeners() -> anyhow::Result<()>
{
  let capsule = TcpListener::bind("127.0.0.1:0").await?;
  let host = format!("localhost:{}", capsule.local_addr()?.port());
  let root = format!("gemini://{host}");
  let directory = temp_dir::TempDir::new()?;

  std::fs::File::create_new(directory.child(".env"))?;

  let mut proxy = Command::new(env!("CARGO_BIN_EXE_september"))
    .current_dir(directory.path())
    .env_clear()
    .env("ROOT", &root)
    .env("PORT", "0")
    .env("HTTP09", "true")
    .env("HTTP09_PORT", "0")
    .env("EMBED_IMAGES", "2")
    .env("RUST_LOG", "september=info")
    .stderr(Stdio::piped())
    .kill_on_drop(true)
    .spawn()?;
  let mut stderr = BufReader::new(proxy.stderr.take().unwrap()).lines();
  let deadline = Instant::now() + Duration::from_secs(15);
  let ports = timeout_at(deadline, async {
    let port = listening_port(&mut stderr, "HTTP server listening on ").await?;
    let http09_port =
      listening_port(&mut stderr, "HTTP/0.9 server listening on ").await?;

    anyhow::Ok((port, http09_port))
  })
  .await;
  let mut reader = tokio::spawn(async move {
    while let Some(line) = stderr.next_line().await? {
      eprintln!("{line}");
    }

    anyhow::Ok(())
  });
  let requests = tokio::spawn(timeout_at(deadline, async move {
    let (port, http09_port) = ports??;

    tokio::try_join!(
      serve_capsule(capsule, &root),
      exercise_proxy(port, http09_port, &host)
    )
  }))
  .await;
  let cleanup = timeout(Duration::from_secs(2), async {
    tokio::join!(proxy.kill(), &mut reader)
  })
  .await;

  if cleanup.is_err() {
    reader.abort();
  }

  match requests {
    Ok(result) => result??,
    Err(error) => std::panic::resume_unwind(error.try_into_panic()?),
  };

  let (killed, drained) = cleanup?;

  killed?;

  drained?
}

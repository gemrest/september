use {
  crate::{environment::ENVIRONMENT, proxy, route::Route},
  log::{error, info, warn},
  std::time::Duration,
  tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
  },
};

const MAXIMUM_REQUEST_LINE_BYTES: usize = 1024;
const REQUEST_LINE_TIMEOUT: Duration = Duration::from_secs(10);

pub async fn serve() {
  let address = format!("0.0.0.0:{}", ENVIRONMENT.http09_port);
  let listener = match TcpListener::bind(&address).await {
    Ok(listener) => listener,
    Err(error) => {
      error!("failed to bind HTTP/0.9 server to {address}: {error}");

      return;
    }
  };

  match listener.local_addr() {
    Ok(address) => info!("HTTP/0.9 server listening on {address}"),
    Err(error) => warn!("could not read HTTP/0.9 server address: {error}"),
  }

  loop {
    let (stream, peer) = match listener.accept().await {
      Ok(connection) => connection,
      Err(error) => {
        warn!("HTTP/0.9 accept error: {error}");

        continue;
      }
    };

    tokio::spawn(async move {
      match tokio::time::timeout(proxy::MAXIMUM_DURATION, handle(stream)).await
      {
        Ok(Ok(())) => {}
        Ok(Err(error)) => warn!("HTTP/0.9 error from {peer}: {error}"),
        Err(_) => warn!("HTTP/0.9 request from {peer} timed out"),
      }
    });
  }
}

async fn handle(mut stream: tokio::net::TcpStream) -> anyhow::Result<()> {
  let mut reader =
    BufReader::new(&mut stream).take(MAXIMUM_REQUEST_LINE_BYTES as u64 + 1);
  let mut request_line = String::new();

  tokio::time::timeout(
    REQUEST_LINE_TIMEOUT,
    reader.read_line(&mut request_line),
  )
  .await??;

  anyhow::ensure!(
    request_line.len() <= MAXIMUM_REQUEST_LINE_BYTES
      && request_line.ends_with('\n'),
    "HTTP/0.9 request line exceeds the size limit or has no terminator"
  );

  let (url, _) = Route::from_path(parse_request(&request_line)?)?;
  let fetched = proxy::fetch(&url).await?;

  if let Some(content) = fetched.response.content_bytes() {
    stream.write_all(content).await?;
  }

  stream.shutdown().await?;

  Ok(())
}

fn parse_request(line: &str) -> anyhow::Result<&str> {
  let line = line.trim();
  let target = line
    .strip_prefix("GET ")
    .and_then(|request| request.split_whitespace().next())
    .unwrap_or(line);

  anyhow::ensure!(target.starts_with('/'), "invalid HTTP/0.9 request");

  Ok(target)
}

#[cfg(test)]
mod tests {
  use super::parse_request;

  #[test]
  fn accepts_bare_paths_and_get_request_lines() {
    assert_eq!(parse_request("/page\r\n").unwrap(), "/page");
    assert_eq!(parse_request("GET /page\r\n").unwrap(), "/page");
    assert_eq!(parse_request("GET /page HTTP/1.0\r\n").unwrap(), "/page");
    assert!(parse_request("GET\r\n").is_err());
    assert!(parse_request("GET page\r\n").is_err());
    assert!(parse_request("page\r\n").is_err());
  }
}

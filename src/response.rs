use {
  crate::{
    environment::ENVIRONMENT,
    html::html_escape,
    proxy::{self, FetchError, Fetched},
    route::{self, Route},
  },
  actix_web::{
    Error, HttpRequest, HttpResponse, HttpResponseBuilder,
    error::{ErrorBadGateway, ErrorBadRequest, ErrorGatewayTimeout},
    http::{Method, StatusCode, header},
    web::Form,
  },
  germ::request::{Status, StatusCategory},
  percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode},
  std::{
    fmt::Write,
    time::{Duration, Instant},
  },
  url::Url,
};

const CSS: &str = include_str!("../default.css");
const UNRESERVED_QUERY_CHARACTERS: &AsciiSet =
  &NON_ALPHANUMERIC.remove(b'-').remove(b'.').remove(b'_').remove(b'~');
const BARE_PROXY_ROUTE_PAGE: &str = r#"<h1>September</h1>
<p>To open a Gemini page, put its address after <code>/proxy/</code> and leave out <code>gemini://</code>.</p>
<p>Try <a href="/proxy/fuwn.net/uptime">/proxy/fuwn.net/uptime</a>.</p>
<p><a href="/nocss/fuwn.net/uptime">Without CSS</a> · <a href="/raw/fuwn.net/uptime">Raw Gemini</a></p>
</body></html>"#;

impl actix_web::ResponseError for FetchError {
  fn status_code(&self) -> StatusCode {
    match self {
      Self::Denied => StatusCode::FORBIDDEN,
      Self::RobotsUnavailable => StatusCode::SERVICE_UNAVAILABLE,
      Self::Upstream(_) => StatusCode::BAD_GATEWAY,
    }
  }
}

fn sandboxed_upstream_response(
  response: &mut HttpResponseBuilder,
  content_type: &str,
  body: &[u8],
) -> HttpResponse {
  response.insert_header((header::CONTENT_SECURITY_POLICY, "sandbox"));
  response.insert_header((header::X_CONTENT_TYPE_OPTIONS, "nosniff"));

  response.content_type(content_type).body(body.to_vec())
}

fn http_status(status: Status) -> StatusCode {
  match i32::from(status) {
    10..=29 => StatusCode::OK,
    51 => StatusCode::NOT_FOUND,
    52 => StatusCode::GONE,
    _ => StatusCode::BAD_GATEWAY,
  }
}

fn failure_body(status: StatusCode, meta: &str) -> String {
  let message =
    if meta.trim().is_empty() { status.to_string() } else { html_escape(meta) };

  format!("<p>{message}</p>")
}

fn document_head(language: &str, title: &str, include_css: bool) -> String {
  let mut head = format!(
    r#"<!DOCTYPE html><html{}><head><meta name="viewport" content="width=device-width, initial-scale=1.0">"#,
    if language.is_empty() {
      String::new()
    } else {
      format!(" lang=\"{}\"", html_escape(language))
    }
  );

  if include_css {
    if let Some(css) = &ENVIRONMENT.css_external {
      for stylesheet in
        css.split(',').filter(|stylesheet| !stylesheet.is_empty())
      {
        let _ = write!(
          &mut head,
          "<link rel=\"stylesheet\" type=\"text/css\" href=\"{stylesheet}\">",
        );
      }
    } else {
      let _ = write!(&mut head, "<style>{CSS}</style>");

      if let Some(color) = &ENVIRONMENT.primary_color {
        let _ =
          write!(&mut head, "<style>:root {{ --primary: {color} }}</style>");
      }
    }

    if ENVIRONMENT.mathjax {
      head.push_str(
        r#"<script type="text/javascript" id="MathJax-script" async
        src="https://cdn.jsdelivr.net/npm/mathjax@3.2.2/es5/tex-mml-chtml.js"
        integrity="sha384-Wuix6BuhrWbjDBs24bXrjf4ZQ5aFeFWBuKkFekO2t8xFU0iNaLQfp2K6/1Nxveei"
        crossorigin="anonymous">
    </script>"#,
      );
    }
  }

  if let Some(favicon) = &ENVIRONMENT.favicon_external {
    let _ = write!(
      &mut head,
      "<link rel=\"icon\" type=\"image/x-icon\" href=\"{favicon}\">",
    );
  }

  if let Some(head_content) = &ENVIRONMENT.head {
    head.push_str(head_content);
  }

  let _ = write!(&mut head, "<title>{title}</title></head><body>");

  head
}

fn page_start(
  route: Route,
  fetched: &Fetched,
  language: &str,
  title: &str,
) -> String {
  let mut page = document_head(language, title, route != Route::NoCss);

  if route == Route::Root {
    if let Some(header) = &ENVIRONMENT.header {
      let _ = write!(&mut page, "<big><blockquote>{header}</blockquote></big>");
    }
  }

  if let Some(status) = fetched.first_redirect_status {
    let _ = write!(
      &mut page,
      "<blockquote>This page {} redirects to <a \
       href=\"{1}\">{1}</a>.</blockquote>",
      if status == Status::PermanentRedirect {
        "permanently"
      } else {
        "temporarily"
      },
      html_escape(fetched.url.as_str()),
    );
  }

  page
}

fn input_response(
  builder: &mut HttpResponseBuilder,
  route: Route,
  fetched: &Fetched,
  plain: bool,
) -> HttpResponse {
  if route == Route::Raw || plain {
    return builder
      .content_type("text/plain; charset=utf-8")
      .body(fetched.response.meta().to_owned());
  }

  let prompt = html_escape(fetched.response.meta());
  let mut page = page_start(route, fetched, "", &prompt);
  let input_field = if fetched.response.status() == Status::SensitiveInput {
    "<input id=\"answer\" name=\"input\" type=\"password\" autofocus>"
  } else {
    "<textarea id=\"answer\" name=\"input\" rows=\"8\" autofocus></textarea>"
  };
  let _ = write!(
    &mut page,
    "<p><label for=\"answer\">{}</label></p><form method=\"post\"><input \
     type=\"hidden\" name=\"target\" value=\"{}\">{}<button \
     type=\"submit\">Submit</button></form></body></html>",
    prompt,
    html_escape(fetched.url.as_ref()),
    input_field,
  );

  builder.content_type("text/html; charset=utf-8").body(page)
}

fn proxy_information(
  original_url: &Url,
  fetched: &Fetched,
  conversion_duration: Duration,
) -> String {
  let status = fetched.response.status();

  format!(
    r#"<details>
<summary>Proxy Information</summary>
<dl>
<dt>Original URL</dt><dd><a href="{}">{0}</a></dd>
<dt>Status Code</dt><dd>{} ({})</dd>
<dt>Meta</dt><dd><code>{}</code></dd>
<dt>Capsule Response Time</dt><dd>{:.3} milliseconds</dd>
<dt>Gemini-to-HTML Time</dt><dd>{:.3} milliseconds</dd>
</dl>
<p>Proxied by <a href="https://github.com/gemrest/september/tree/{}">September ({})</a>.</p>
</details></body></html>"#,
    html_escape(original_url.as_str()),
    status,
    i32::from(status),
    html_escape(fetched.response.meta()),
    fetched.request_duration.as_secs_f64() * 1000.0,
    conversion_duration.as_secs_f64() * 1000.0,
    env!("SOURCE_REVISION"),
    env!("SOURCE_LABEL"),
  )
}

#[derive(serde::Deserialize)]
pub struct InputSubmission {
  input:  String,
  target: Option<String>,
}

fn destination(
  http_request: &HttpRequest,
  input_submission: Option<&InputSubmission>,
) -> Result<(Url, Route), url::ParseError> {
  let (mut url, route) = Route::from_path(http_request.path())?;

  url.set_query(http_request.uri().query());

  if let Some(submission) = input_submission {
    let target = submission
      .target
      .as_deref()
      .and_then(|target| Url::parse(target).ok())
      .filter(|target| target.scheme() == "gemini");
    let input = submission.input.replace("\r\n", "\n").replace('\r', "\n");

    if let Some(target) = target {
      url = target;
    }

    url.set_query(Some(
      &utf8_percent_encode(&input, UNRESERVED_QUERY_CHARACTERS).to_string(),
    ));
  }

  Ok((url, route))
}

fn redact_submitted_queries(original: &mut Url, destination: &mut Url) {
  original.set_query(None);
  destination.set_query(None);
}

#[allow(clippy::future_not_send)]
pub async fn respond(
  http_request: HttpRequest,
  input_submission: Result<Form<InputSubmission>, Error>,
) -> Result<HttpResponse, Error> {
  let path = http_request.path();

  if let Some(route) = route::bare_proxy_route(path) {
    let head = document_head("en", "September", route != Route::NoCss);

    return Ok(
      HttpResponse::Ok()
        .content_type("text/html; charset=utf-8")
        .body(head + BARE_PROXY_ROUTE_PAGE),
    );
  }

  let submitted = http_request.method() == Method::POST;
  let submission = match (submitted, input_submission) {
    (false, _) => None,
    (true, Ok(form)) => Some(form),
    (true, Err(error)) => {
      let status = error.as_response_error().status_code();

      return Ok(
        HttpResponse::build(status)
          .insert_header((header::CACHE_CONTROL, "no-store"))
          .content_type("text/plain; charset=utf-8")
          .body(status.to_string()),
      );
    }
  };
  let (mut url, route) = destination(&http_request, submission.as_deref())
    .map_err(ErrorBadRequest)?;
  let mut fetched =
    tokio::time::timeout(proxy::MAXIMUM_DURATION, proxy::fetch(&url))
      .await
      .map_err(|_| ErrorGatewayTimeout("The Gemini request timed out."))??;
  let response = &fetched.response;
  let status = response.status();
  let plain = ENVIRONMENT.plain_text_route.iter().any(|pattern| {
    route::matches_pattern(pattern, path)
      || route::matches_pattern(pattern, path.trim_end_matches('/'))
  });
  let status_code = http_status(status);
  let mut builder = HttpResponse::build(status_code);

  if submitted {
    redact_submitted_queries(&mut url, &mut fetched.url);
  }

  if submitted || status == Status::SensitiveInput {
    builder.insert_header((header::CACHE_CONTROL, "no-store"));
  }

  if status.category() == Some(StatusCategory::Input) {
    return Ok(input_response(&mut builder, route, &fetched, plain));
  }

  let successful = status.category() == Some(StatusCategory::Success);
  let content_type = if successful && !response.meta().is_empty() {
    response.meta()
  } else {
    "text/gemini; charset=utf-8"
  };
  let meta = germ::meta::Meta::from_string(content_type);
  let language = meta.parameters().get("lang").map_or("", String::as_str);
  let image = meta
    .mime()
    .split_once('/')
    .is_some_and(|(kind, _)| kind.eq_ignore_ascii_case("image"));

  if image || route == Route::Raw || plain {
    let plain_type = (plain && !image).then(|| {
      let charset = meta
        .parameters()
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("charset"))
        .map_or("utf-8", |(_, value)| value.as_str());

      format!("text/plain; charset={charset}")
    });

    return Ok(sandboxed_upstream_response(
      &mut builder,
      plain_type.as_deref().unwrap_or(content_type),
      response.content_bytes().unwrap_or_default(),
    ));
  }

  builder.content_type("text/html; charset=utf-8");

  let use_default_css =
    route != Route::NoCss && ENVIRONMENT.css_external.is_none();
  let conversion_started_at = Instant::now();
  let (title, body) = if successful {
    let content = response.content().unwrap_or_default();

    crate::html::from_gemini(&content, &fetched.url, route, use_default_css)
      .ok_or_else(|| {
        ErrorBadGateway("could not convert Gemini content to HTML")
      })?
  } else {
    (String::new(), failure_body(status_code, response.meta()))
  };
  let conversion_duration = conversion_started_at.elapsed();

  if route == Route::NoCss {
    return Ok(builder.body(body));
  }

  let mut page = page_start(route, &fetched, language, &title);

  if successful && use_default_css {
    let _ = write!(&mut page, "<main>{body}</main>");
  } else {
    page.push_str(&body);
  }

  page.push_str(&proxy_information(&url, &fetched, conversion_duration));

  Ok(builder.body(page))
}

#[cfg(test)]
mod tests {
  use {
    super::{FetchError, document_head, sandboxed_upstream_response},
    actix_web::{
      HttpResponse, ResponseError,
      http::{StatusCode, header},
      test::TestRequest,
    },
  };

  #[test]
  fn shows_the_status_when_the_capsule_omits_the_failure_message() {
    let status = StatusCode::NOT_FOUND;

    assert_eq!(super::failure_body(status, ""), "<p>404 Not Found</p>");
    assert_eq!(super::failure_body(status, "A & B"), "<p>A &amp; B</p>");
  }

  #[test]
  fn replaces_the_redirect_query_with_multiline_input() {
    let request =
      TestRequest::post().uri("/proxy/example.org/start").to_http_request();
    let submission = super::InputSubmission {
      target: Some("gemini://example.org/search?action=go".into()),
      input:  "a+b&c%\r\nsecond\tline".into(),
    };
    let (target, _) = super::destination(&request, Some(&submission)).unwrap();

    assert_eq!(
      target.as_str(),
      "gemini://example.org/search?a%2Bb%26c%25%0Asecond%09line"
    );
  }

  #[test]
  fn escapes_gemini_language_in_html_attribute() {
    let meta =
      germ::meta::Meta::from_string("text/gemini; lang=en\" onload=\"alert(1)");
    let language = meta.parameters().get("lang").unwrap();
    let head = document_head(language, "Title", false);

    assert!(head.starts_with(
      "<!DOCTYPE html><html lang=\"en&quot; onload=&quot;alert(1)\">"
    ));
    assert!(
      document_head("en&quot; onload=alert(1)", "Title", false).starts_with(
        "<!DOCTYPE html><html lang=\"en&amp;quot; onload=alert(1)\""
      )
    );
    assert!(
      document_head("en-GB", "Title", false)
        .starts_with("<!DOCTYPE html><html lang=\"en-GB\"")
    );
  }

  #[actix_web::test]
  async fn sandboxes_direct_upstream_content() {
    for content_type in ["text/html", "image/svg+xml", "image/png"] {
      let bytes = [0, 128, 255];
      let response = sandboxed_upstream_response(
        &mut HttpResponse::Ok(),
        content_type,
        &bytes,
      );

      assert_eq!(
        response.headers().get(header::CONTENT_SECURITY_POLICY).unwrap(),
        "sandbox"
      );
      assert_eq!(
        response.headers().get(header::X_CONTENT_TYPE_OPTIONS).unwrap(),
        "nosniff"
      );
      assert_eq!(
        response.headers().get(header::CONTENT_TYPE).unwrap(),
        content_type
      );
      assert_eq!(
        actix_web::body::to_bytes(response.into_body()).await.unwrap(),
        &bytes[..]
      );
    }
  }

  #[test]
  fn reports_fetch_errors_as_plain_text_with_matching_statuses() {
    let upstream = FetchError::Upstream(anyhow::anyhow!("capsule unavailable"));
    let response = upstream.error_response();

    assert_eq!(FetchError::Denied.status_code(), StatusCode::FORBIDDEN);
    assert_eq!(
      FetchError::RobotsUnavailable.status_code(),
      StatusCode::SERVICE_UNAVAILABLE
    );
    assert_eq!(response.status(), StatusCode::BAD_GATEWAY);
    assert_eq!(
      response.headers().get(header::CONTENT_TYPE).unwrap(),
      "text/plain; charset=utf-8"
    );
  }
}

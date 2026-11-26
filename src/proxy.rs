use {
  crate::{
    gemini,
    robots::{self, Access},
  },
  germ::request::{Response, Status},
  std::time::{Duration, Instant},
  url::Url,
};

pub const MAXIMUM_DURATION: Duration = Duration::from_secs(90);

pub struct Fetched {
  pub response:              Response,
  pub url:                   Url,
  pub first_redirect_status: Option<Status>,
  pub request_duration:      Duration,
}

#[derive(Debug)]
pub enum FetchError {
  Denied,
  RobotsUnavailable,
  Upstream(anyhow::Error),
}

impl std::fmt::Display for FetchError {
  fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    match self {
      Self::Denied => formatter.write_str(
        "The destination capsule prohibits access through web proxies.",
      ),
      Self::RobotsUnavailable => formatter.write_str(
        "The destination capsule's robots.txt could not be checked.",
      ),
      Self::Upstream(error) => error.fmt(formatter),
    }
  }
}

impl std::error::Error for FetchError {}

/// Fetches `url`, following redirects and checking robots.txt at every hop.
pub async fn fetch(url: &Url) -> Result<Fetched, FetchError> {
  let mut url = url.clone();
  let mut first_redirect_status = None;
  let mut request_duration = Duration::ZERO;

  for _ in 0..=gemini::REDIRECT_LIMIT {
    match robots::check_access(&url).await {
      Access::Allowed => {}
      Access::Denied => return Err(FetchError::Denied),
      Access::Unavailable => return Err(FetchError::RobotsUnavailable),
    }

    let request_started_at = Instant::now();
    let response = gemini::request(&url).await.map_err(FetchError::Upstream)?;

    request_duration += request_started_at.elapsed();

    if !gemini::is_redirect(*response.status()) {
      return Ok(Fetched {
        response,
        url,
        first_redirect_status,
        request_duration,
      });
    }

    first_redirect_status.get_or_insert_with(|| *response.status());

    url = url.join(&response.meta()).map_err(|error| {
      FetchError::Upstream(anyhow::anyhow!("invalid redirect target: {error}"))
    })?;
  }

  Err(FetchError::Upstream(anyhow::anyhow!("too many redirects")))
}

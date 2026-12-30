use {
  crate::gemini,
  germ::request::{Status, StatusCategory},
  std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
  },
  url::Url,
};

const CACHE_LIFETIME: Duration = Duration::from_secs(60 * 60);
const UNAVAILABLE_CACHE_LIFETIME: Duration = Duration::from_secs(60);
const MAXIMUM_POLICY_LENGTH: usize = 512 * 1024;
const VIRTUAL_USER_AGENT: &str = "webproxy";

static POLICIES: LazyLock<Mutex<HashMap<String, CachedPolicy>>> =
  LazyLock::new(|| Mutex::new(HashMap::new()));

#[derive(Clone)]
struct CachedPolicy {
  rules:      Rules,
  fetched_at: Instant,
}

#[derive(Clone)]
enum Rules {
  Fetched(Vec<String>),
  Unavailable,
}

pub enum Access {
  Allowed,
  Denied,
  Unavailable,
}

pub async fn check_access(url: &Url) -> Access {
  if url.path() == "/robots.txt" {
    return Access::Allowed;
  }

  let origin = origin(url);

  if let Some(policy) = cached_policy(&origin) {
    return policy.access(url.path());
  }

  let policy = CachedPolicy {
    rules:      fetch_policy(url)
      .await
      .map_or(Rules::Unavailable, Rules::Fetched),
    fetched_at: Instant::now(),
  };
  let access = policy.access(url.path());
  let mut policies =
    POLICIES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);

  policies.retain(|_, policy| policy.is_fresh());
  policies.insert(origin, policy);

  drop(policies);

  access
}

fn cached_policy(origin: &str) -> Option<CachedPolicy> {
  let policy = POLICIES
    .lock()
    .unwrap_or_else(std::sync::PoisonError::into_inner)
    .get(origin)
    .cloned()?;

  policy.is_fresh().then_some(policy)
}

fn origin(url: &Url) -> String { url[..url::Position::BeforePath].to_string() }

fn is_disallowed(paths: &[String], path: &str) -> bool {
  // Gemini treats an empty path as the root, so rules for "/" must cover it.
  let path = if path.is_empty() { "/" } else { path };
  let decoded_path =
    percent_encoding::percent_decode_str(path).decode_utf8_lossy();

  paths.iter().any(|prefix| {
    path.starts_with(prefix) || decoded_path.starts_with(prefix.as_str())
  })
}

async fn fetch_policy(url: &Url) -> Option<Vec<String>> {
  let mut robots_url = url.clone();

  robots_url.set_path("/robots.txt");
  robots_url.set_query(None);
  robots_url.set_fragment(None);

  for _ in 0..=gemini::REDIRECT_LIMIT {
    let response = gemini::request(&robots_url).await.ok()?;

    if gemini::is_redirect(response.status()) {
      robots_url = robots_url.join(response.meta()).ok()?;

      continue;
    }

    let content = response.content();

    return policy_from_response(
      response.status(),
      response.meta(),
      content.as_deref(),
    );
  }

  None
}

fn policy_from_response(
  status: Status,
  meta: &str,
  content: Option<&str>,
) -> Option<Vec<String>> {
  if status == Status::NotFound || status == Status::Gone {
    return Some(Vec::new());
  }

  if status.category() != Some(StatusCategory::Success)
    || !meta
      .split_once(';')
      .map_or(meta, |(media_type, _)| media_type)
      .trim()
      .eq_ignore_ascii_case("text/plain")
  {
    return None;
  }

  let content = content.unwrap_or("");

  (content.len() <= MAXIMUM_POLICY_LENGTH)
    .then(|| disallowed_paths(content, VIRTUAL_USER_AGENT))
}

fn disallowed_paths(policy: &str, user_agent: &str) -> Vec<String> {
  let mut paths = Vec::new();
  let mut group_applies = false;
  let mut group_has_directive = false;

  for line in policy.lines() {
    let line = line.split_once('#').map_or(line, |(directive, _)| directive);
    let Some((field, value)) = line.split_once(':') else {
      continue;
    };
    let field = field.trim();
    let value = value.trim();
    let is_disallow = field.eq_ignore_ascii_case("disallow");

    if field.eq_ignore_ascii_case("user-agent") {
      // A user-agent line after a directive starts a new group.
      if group_has_directive {
        group_applies = false;
        group_has_directive = false;
      }

      group_applies |= value == "*" || value.eq_ignore_ascii_case(user_agent);
    } else if is_disallow || field.eq_ignore_ascii_case("allow") {
      group_has_directive = true;

      if group_applies && is_disallow && !value.is_empty() {
        paths.push(value.to_string());
      }
    }
  }

  paths
}

impl CachedPolicy {
  fn access(&self, path: &str) -> Access {
    match &self.rules {
      Rules::Unavailable => Access::Unavailable,
      Rules::Fetched(paths) if is_disallowed(paths, path) => Access::Denied,
      Rules::Fetched(_) => Access::Allowed,
    }
  }

  fn is_fresh(&self) -> bool {
    let lifetime = match self.rules {
      Rules::Fetched(_) => CACHE_LIFETIME,
      Rules::Unavailable => UNAVAILABLE_CACHE_LIFETIME,
    };

    self.fetched_at.elapsed() < lifetime
  }
}

#[cfg(test)]
mod tests {
  use {
    super::{
      Access, CachedPolicy, Rules, UNAVAILABLE_CACHE_LIFETIME,
      disallowed_paths, is_disallowed, origin, policy_from_response,
    },
    germ::request::Status,
    std::time::{Duration, Instant},
    url::Url,
  };

  #[test]
  fn distinguishes_missing_policy_from_unavailable_policy() {
    assert_eq!(policy_from_response(Status::NotFound, "", None), Some(vec![]));
    assert_eq!(policy_from_response(Status::Gone, "", None), Some(vec![]));
    assert_eq!(
      policy_from_response(Status::TemporaryFailure, "text/plain", None),
      None
    );
    assert_eq!(
      policy_from_response(Status::Success, "text/gemini", None),
      None
    );
    assert_eq!(
      policy_from_response(Status::Success, "text/plain", None),
      Some(vec![])
    );
    assert_eq!(
      policy_from_response(
        Status::Success,
        "text/plain",
        Some(&"x".repeat(super::MAXIMUM_POLICY_LENGTH + 1))
      ),
      None
    );

    for status in [Status::Success, Status::from(22)] {
      assert_eq!(
        policy_from_response(
          status,
          "TEXT/PLAIN; charset=utf-8",
          Some("User-agent: webproxy\nDisallow: /private\n")
        ),
        Some(vec!["/private".to_string()]),
        "{status}"
      );
    }
  }

  #[test]
  fn separates_capsule_origins() {
    let first = Url::parse("gemini://first.example/page").unwrap();
    let second = Url::parse("gemini://second.example/page").unwrap();

    assert_eq!(origin(&first), "gemini://first.example");
    assert_ne!(origin(&first), origin(&second));
  }

  #[test]
  fn detects_encoded_disallowed_paths() {
    let paths = vec!["/private".to_string()];
    let url = Url::parse("gemini://example.org/pr%69vate/page").unwrap();

    assert!(is_disallowed(&paths, url.path()));
    assert!(!is_disallowed(&paths, "/public"));
    assert!(is_disallowed(&["/".to_string()], ""));
  }

  #[test]
  fn combines_webproxy_and_wildcard_groups() {
    let policy = "\
User-agent: indexer
Disallow: /search-only

User-agent: webproxy
Disallow: /private

User-agent: *
Disallow: /shared
";

    assert_eq!(disallowed_paths(policy, "webproxy"), vec![
      "/private", "/shared"
    ]);
  }

  #[test]
  fn supports_multiple_agents_in_one_group() {
    let policy = "\
User-agent: archiver
User-agent: webproxy
Disallow: /
";

    assert_eq!(disallowed_paths(policy, "webproxy"), vec!["/"]);
    assert_eq!(disallowed_paths(policy, "archiver"), vec!["/"]);
  }

  #[test]
  fn ignores_empty_disallow_and_comments() {
    let policy = "\
USER-AGENT: webproxy
DISALLOW:
Disallow: /draft # This is private.
";

    assert_eq!(disallowed_paths(policy, "webproxy"), vec!["/draft"]);
  }

  #[test]
  fn empty_disallow_and_allow_end_a_group() {
    for directive in ["Disallow:", "Allow: /"] {
      let policy = format!(
        "User-agent: webproxy\n{directive}\n\nUser-agent: indexer\nDisallow: \
         /\n"
      );

      assert!(disallowed_paths(&policy, "webproxy").is_empty(), "{directive}");
    }
  }

  #[test]
  fn expires_unavailable_policies_sooner_than_fetched_ones() {
    let age = UNAVAILABLE_CACHE_LIFETIME + Duration::from_secs(1);
    let fetched_at = Instant::now().checked_sub(age).unwrap();
    let unavailable = CachedPolicy { rules: Rules::Unavailable, fetched_at };
    let fetched = CachedPolicy { rules: Rules::Fetched(vec![]), fetched_at };

    assert!(matches!(unavailable.access("/"), Access::Unavailable));
    assert!(!unavailable.is_fresh());
    assert!(fetched.is_fresh());
    assert!(
      CachedPolicy {
        rules:      Rules::Unavailable,
        fetched_at: Instant::now(),
      }
      .is_fresh()
    );
  }
}

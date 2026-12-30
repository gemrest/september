use {
  crate::environment::ENVIRONMENT,
  url::{Position, Url},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Route {
  Root,
  Proxy,
  Raw,
  NoCss,
}

impl Route {
  pub fn from_path(path: &str) -> Result<(Url, Self), url::ParseError> {
    let (destination, route) = match proxy_path(path) {
      Some((remainder, route)) => (format!("gemini://{remainder}"), route),
      None => (format!("{}{path}", ENVIRONMENT.root), Self::Root),
    };

    Ok((Url::parse(&destination)?, route))
  }

  pub fn href(self, destination: &Url, root: &str) -> String {
    if self == Self::Root {
      if let Some(path) = destination.as_str().strip_prefix(root) {
        let request_path =
          path.split_once(['?', '#']).map_or(path, |(prefix, _)| prefix);

        if request_path.is_empty() && destination.path().is_empty() {
          return format!("/{path}");
        }

        if path.starts_with('/')
          && !path.starts_with("//")
          && !path.starts_with("/\\")
          && proxy_path(request_path).is_none()
        {
          return path.to_string();
        }
      }
    }

    let prefix = if self == Self::NoCss { "nocss" } else { "proxy" };

    format!("/{prefix}/{}", &destination[Position::BeforeUsername..])
  }
}

pub fn bare_proxy_route(path: &str) -> Option<Route> {
  let (destination, route) = proxy_path(path)?;

  destination.is_empty().then_some(route)
}

fn proxy_path(path: &str) -> Option<(&str, Route)> {
  let path = path.strip_prefix('/')?;
  let (segment, remainder) = path.split_once('/').unwrap_or((path, ""));
  let route = match segment {
    "proxy" | "x" => Route::Proxy,
    "raw" => Route::Raw,
    "nocss" => Route::NoCss,
    _ => return None,
  };

  Some((remainder, route))
}

pub fn matches_pattern(pattern: &str, candidate: &str) -> bool {
  let mut parts = pattern.split('*');
  let (Some(first), Some(last)) = (parts.next(), parts.next_back()) else {
    return candidate == pattern;
  };
  let Some(mut remainder) = candidate.strip_prefix(first) else {
    return false;
  };

  for part in parts {
    let Some(position) = remainder.find(part) else {
      return false;
    };

    remainder = &remainder[position + part.len()..];
  }

  remainder.ends_with(last)
}

#[cfg(test)]
mod tests {
  use {
    super::{Route, bare_proxy_route, matches_pattern},
    url::Url,
  };

  #[test]
  fn only_shortens_links_that_return_to_the_root_capsule() {
    let root = "gemini://example.org:1966";

    for (target, expected) in [
      ("example.org:1966/page?q#top", "/page?q#top"),
      ("example.org:1966", "/"),
      ("example.org:1966/raw/notes", "/proxy/example.org:1966/raw/notes"),
      ("example.org:1966/x?q", "/proxy/example.org:1966/x?q"),
      ("example.org/next", "/proxy/example.org/next"),
      ("other.org:1966/next", "/proxy/other.org:1966/next"),
    ] {
      let url = Url::parse(&format!("gemini://{target}")).unwrap();

      assert_eq!(Route::Root.href(&url, root), expected);
      assert_eq!(Route::NoCss.href(&url, root), format!("/nocss/{target}"));
    }
  }

  #[test]
  fn preserves_the_trailing_slash_distinction_for_a_root_subdirectory() {
    let root = "gemini://example.org:1966/site";
    let page = Url::parse(&format!("{root}?q")).unwrap();
    let directory = Url::parse(&format!("{root}/?q")).unwrap();

    assert_eq!(Route::Root.href(&page, root), "/proxy/example.org:1966/site?q");
    assert_eq!(Route::Root.href(&directory, root), "/?q");
  }

  #[test]
  fn keeps_slashes_in_the_query_out_of_route_matching() {
    let (url, route) = Route::from_path("/x?next=/example.org/page").unwrap();

    assert!(route == Route::Root);
    assert_eq!(url.query(), Some("next=/example.org/page"));
  }

  #[test]
  fn matches_wildcards_anywhere_in_a_pattern() {
    assert!(matches_pattern("*", ""));
    assert!(matches_pattern("/robots.txt", "/robots.txt"));
    assert!(!matches_pattern("/robots.txt", "/robots.txt/"));
    assert!(matches_pattern("*.xml", "/feed/atom.xml"));
    assert!(!matches_pattern("*.xml", "/feed/atom.xml.txt"));
    assert!(matches_pattern("gemini://*", "gemini://example.org/"));
    assert!(matches_pattern("*fuwn.net/*", "gemini://fuwn.net/uptime"));
    assert!(matches_pattern("/a*b*c", "/a-b-b-c"));
    assert!(!matches_pattern("/a*b*c", "/a-c-b"));
    assert!(!matches_pattern("/ab*b", "/ab"));
  }

  #[test]
  fn recognises_proxy_routes_without_a_destination() {
    assert!(bare_proxy_route("/proxy") == Some(Route::Proxy));
    assert!(bare_proxy_route("/nocss/") == Some(Route::NoCss));
    assert!(bare_proxy_route("/proxy/example.org").is_none());
    assert!(bare_proxy_route("/proxying").is_none());
  }
}

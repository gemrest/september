use {crate::environment::ENVIRONMENT, url::Url};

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
  use super::{Route, bare_proxy_route, matches_pattern};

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

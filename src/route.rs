use url::Url;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Route {
  Root,
  Proxy,
  Raw,
  NoCss,
}

const ROUTE_PREFIXES: [(&str, Route); 4] = [
  ("/proxy", Route::Proxy),
  ("/x", Route::Proxy),
  ("/raw", Route::Raw),
  ("/nocss", Route::NoCss),
];

impl Route {
  pub fn from_path(path: &str) -> Result<(Url, Self), url::ParseError> {
    let proxied = ROUTE_PREFIXES.iter().find_map(|(prefix, route)| {
      Some((remainder_after_route_segment(path, prefix)?, *route))
    });
    let (destination, route) = match proxied {
      Some((remainder, route)) => (format!("gemini://{remainder}"), route),
      None =>
        (format!("{}{path}", crate::environment::ENVIRONMENT.root), Self::Root),
    };

    Ok((Url::parse(&destination)?, route))
  }
}

pub fn is_bare_proxy_route(path: &str) -> bool {
  ROUTE_PREFIXES
    .iter()
    .any(|(prefix, _)| remainder_after_route_segment(path, prefix) == Some(""))
}

fn remainder_after_route_segment<'a>(
  path: &'a str,
  prefix: &str,
) -> Option<&'a str> {
  match path.strip_prefix(prefix)? {
    "" => Some(""),
    remainder => remainder.strip_prefix('/'),
  }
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
  use super::{is_bare_proxy_route, matches_pattern};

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
    assert!(is_bare_proxy_route("/proxy"));
    assert!(is_bare_proxy_route("/nocss/"));
    assert!(!is_bare_proxy_route("/proxy/example.org"));
    assert!(!is_bare_proxy_route("/proxying"));
  }
}

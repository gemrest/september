use url::Url;

pub fn from_path(
  path: &str,
  configuration: &mut crate::response::configuration::Configuration,
) -> Result<Url, url::ParseError> {
  Url::try_from(&*if let Some(remainder) =
    remainder_after_route_segment(path, "/proxy")
      .or_else(|| remainder_after_route_segment(path, "/x"))
  {
    configuration.proxy = true;

    format!("gemini://{remainder}")
  } else if let Some(remainder) = remainder_after_route_segment(path, "/raw") {
    configuration.proxy = true;
    configuration.raw = true;

    format!("gemini://{remainder}")
  } else if let Some(remainder) = remainder_after_route_segment(path, "/nocss")
  {
    configuration.proxy = true;
    configuration.no_css = true;

    format!("gemini://{remainder}")
  } else {
    format!("{}{}", crate::environment::ENVIRONMENT.root, path)
  })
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
  use super::matches_pattern;

  #[test]
  fn matches_wildcards_anywhere_in_a_pattern() {
    assert!(matches_pattern("*", ""));
    assert!(matches_pattern("/robots.txt", "/robots.txt"));
    assert!(!matches_pattern("/robots.txt", "/robots.txt/"));
    assert!(matches_pattern("*.xml", "/feed/atom.xml"));
    assert!(!matches_pattern("*.xml", "/feed/atom.xml.txt"));
    assert!(matches_pattern("gemini://*", "gemini://example.org/"));
    assert!(matches_pattern("*fuwn.me/*", "gemini://fuwn.me/uptime"));
    assert!(matches_pattern("/a*b*c", "/a-b-b-c"));
    assert!(!matches_pattern("/a*b*c", "/a-c-b"));
    assert!(!matches_pattern("/ab*b", "/ab"));
  }
}

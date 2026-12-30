use {
  crate::{
    environment::ENVIRONMENT,
    route::{Route, matches_pattern},
  },
  germ::{
    ast::{HeadingLevel, Node},
    convert::html::Renderer,
  },
  std::fmt::Write,
  url::Url,
};

const GEMINI_FRAGMENT: &str = r#"<span class="gemini-fragment">=&#62; </span>"#;

pub fn html_escape(input: &str) -> String {
  input
    .replace('&', "&amp;")
    .replace('"', "&quot;")
    .replace('<', "&lt;")
    .replace('>', "&gt;")
}

// Browsers strip control characters when parsing URLs, so remove them before
// checking the scheme to prevent smuggling (e.g. "java\tscript:").
fn sanitize_href(href: &str) -> String {
  let cleaned =
    href.chars().filter(|c| !c.is_ascii_control()).collect::<String>();
  let scheme = cleaned
    .split_once(':')
    .map_or(cleaned.as_str(), |(prefix, _)| prefix)
    .to_ascii_lowercase();

  if matches!(scheme.as_str(), "javascript" | "data" | "vbscript") {
    return "#".to_string();
  }

  html_escape(&cleaned)
}

fn resolve_link(url: &Url, href: &str) -> Option<Url> {
  if let Some(destination) = href.strip_prefix("/proxy/") {
    return Url::parse(&format!("gemini://{destination}")).ok();
  }

  url.join(href).ok()
}

fn keep_gemini(url: &Url, patterns: &[String]) -> bool {
  let mut keep = false;

  for pattern in patterns {
    if let Some(exception) = pattern.strip_prefix('!') {
      if matches_pattern(exception, url.as_str()) {
        return false;
      }
    } else {
      keep |= matches_pattern(pattern, url.as_str());
    }
  }

  keep
}

fn link_href(base: &Url, href: &str, route: Route) -> Option<String> {
  let Some(destination) = resolve_link(base, href) else {
    return (href.starts_with("/proxy/") || href.contains(':'))
      .then(|| href.to_string());
  };

  if destination.scheme() != "gemini" {
    return Some(href.to_string());
  }

  if !ENVIRONMENT.proxy_by_default
    || keep_gemini(&destination, &ENVIRONMENT.keep_gemini)
  {
    return Some(destination.to_string());
  }

  Some(route.href(&destination, &ENVIRONMENT.root))
}

fn is_numbered_text(text: &str) -> bool {
  text.starts_with(|c: char| c.is_ascii_digit()) && text.get(1..3) == Some(". ")
}

fn render_title(text: &str) -> String {
  if is_numbered_text(text) {
    return html_escape(text.trim());
  }

  let arena = comrak::Arena::new();
  let document =
    comrak::parse_document(&arena, text, &comrak::Options::default());
  let mut first = document;

  while let Some(child) = first.first_child() {
    first = child;
  }

  let leaf = first.data();

  match &leaf.value {
    comrak::nodes::NodeValue::CodeBlock(code)
      if !code.literal.trim().is_empty() =>
      html_escape(code.literal.trim()),
    _ => html_escape(document.collect_text().trim()),
  }
}

fn render_text(text: &str) -> String {
  if is_numbered_text(text) {
    html_escape(text)
  } else {
    comrak::markdown_to_html(text, &comrak::Options::default())
      .replace("<p>", "")
      .replace("</p>", "")
  }
}

fn embedded_image(href: &str, label: &str, mode: &str) -> Option<String> {
  if href.starts_with("gemini:") {
    return None;
  }

  let href_path = href.split_once(['?', '#']).map_or(href, |(path, _)| path);
  let extension = std::path::Path::new(href_path).extension()?.to_str()?;

  if !["png", "jpg", "jpeg", "gif", "webp", "svg"].contains(&extension) {
    return None;
  }

  let href = sanitize_href(href);
  let mut html = String::new();

  if mode == "1" {
    let _ = write!(
      &mut html,
      "<p><a href=\"{href}\">{}</a> <i>Embedded below</i></p>",
      render_text(label).trim(),
    );
  }

  let _ = write!(
    &mut html,
    "<p><img src=\"{href}\" alt=\"{}\" /></p>",
    html_escape(label),
  );

  Some(html)
}

fn condense_path(url: &Url) -> bool {
  ENVIRONMENT
    .condense_links
    .iter()
    .any(|path| path == "*" || path == url.path())
}

struct ProxyRenderer<'a> {
  url:            &'a Url,
  route:          Route,
  title:          String,
  links_open:     bool,
  condense_links: bool,
  blank_line:     &'static str,
  link_failed:    bool,
}

impl ProxyRenderer<'_> {
  fn close_links(&mut self, html: &mut String) {
    if self.links_open {
      html.push_str("</p>");

      self.links_open = false;
    }
  }

  fn render_link(
    &mut self,
    destination: &str,
    label: Option<&str>,
    html: &mut String,
  ) -> Option<()> {
    let label = label.unwrap_or(destination);
    let href = link_href(self.url, destination, self.route)?;

    if let Some(image) = ENVIRONMENT
      .embed_images
      .as_deref()
      .and_then(|mode| embedded_image(&href, label, mode))
    {
      self.close_links(html);
      html.push_str(&image);

      return Some(());
    }

    if self.links_open && self.condense_links {
      html.push_str(r#" <span class="gemini-fragment">|</span> "#);
    } else {
      html.push_str(if self.links_open { "<br />" } else { "<p>" });
      html.push_str(GEMINI_FRAGMENT);

      self.links_open = true;
    }

    let _ = write!(
      html,
      r#"<a href="{}">{}</a>"#,
      sanitize_href(&href),
      render_text(label).trim(),
    );

    Some(())
  }
}

impl Renderer for ProxyRenderer<'_> {
  fn format_text(&mut self, text: &str, html: &mut String) {
    html.push_str(&render_text(text));
  }

  fn format_preformatted(&mut self, text: &str, html: &mut String) {
    let trimmed_text = text.strip_suffix('\n').unwrap_or(text);

    html.push_str(&html_escape(trimmed_text));
  }

  fn list_item_separator(&self) -> &'static str { "\n" }

  fn render_node(&mut self, node: &Node, html: &mut String) -> bool {
    if self.link_failed {
      return true;
    }

    if !matches!(node, Node::Link { .. }) {
      self.close_links(html);
    }

    if matches!(node, Node::Whitespace)
      || (!self.blank_line.is_empty()
        && matches!(node, Node::Text(text) if text.trim().is_empty()))
    {
      html.push_str(self.blank_line);

      return true;
    }

    match node {
      Node::Link { to, text } => {
        self.link_failed =
          self.render_link(to, text.as_deref(), html).is_none();

        true
      }

      Node::Heading { level, text } => {
        self.condense_links = condense_path(self.url)
          || ENVIRONMENT
            .condense_links_at_headings
            .contains(&node.to_gemtext());

        if self.title.is_empty() && *level == HeadingLevel::One {
          self.title = render_title(text);
        }

        false
      }

      _ => false,
    }
  }

  fn finish(&mut self, html: &mut String) { self.close_links(html); }
}

pub fn from_gemini(
  content: &str,
  url: &Url,
  route: Route,
  preserve_blank_lines: bool,
) -> Option<(String, String)> {
  let mut renderer = ProxyRenderer {
    url,
    route,
    blank_line: if preserve_blank_lines { "<br>" } else { "" },
    title: String::new(),
    links_open: false,
    condense_links: condense_path(url),
    link_failed: false,
  };
  let html = germ::convert::html::from_string(content, &mut renderer);

  if renderer.link_failed {
    return None;
  }

  Some((renderer.title, html))
}

#[cfg(test)]
mod tests {
  use {
    super::{
      embedded_image, from_gemini, keep_gemini, render_text, resolve_link,
    },
    crate::route::Route,
    url::Url,
  };

  #[test]
  fn resolves_links_relative_to_the_current_document() {
    let url = Url::parse("gemini://example.org:1966/dir/page").unwrap();

    for (href, expected) in [
      ("next", "gemini://example.org:1966/dir/next"),
      ("../next", "gemini://example.org:1966/next"),
      ("?q=one:two", "gemini://example.org:1966/dir/page?q=one:two"),
      ("/next", "gemini://example.org:1966/next"),
      ("/proxy/other.org/proxy/next", "gemini://other.org/proxy/next"),
      ("mailto:user@example.org", "mailto:user@example.org"),
    ] {
      assert_eq!(resolve_link(&url, href).unwrap().as_str(), expected);
    }
  }

  #[test]
  fn exceptions_override_matching_capsules_in_either_order() {
    let url = Url::parse("gemini://example.org:1966/a").unwrap();
    let mut patterns = vec!["gemini://*".into(), "!*example.org:1966/*".into()];

    assert!(!keep_gemini(&url, &patterns));
    patterns.reverse();
    assert!(!keep_gemini(&url, &patterns));
    assert!(keep_gemini(&url, &patterns[1..]));
  }

  #[test]
  fn embeds_images_as_separate_paragraphs() {
    assert_eq!(
      embedded_image("https://example.org/a.png?x&y", "A", "1").as_deref(),
      Some(
        "<p><a href=\"https://example.org/a.png?x&amp;y\">A</a> <i>Embedded \
         below</i></p><p><img src=\"https://example.org/a.png?x&amp;y\" \
         alt=\"A\" /></p>"
      )
    );
    assert_eq!(embedded_image("/proxy/example.org/a.txt", "A", "1"), None);
    assert_eq!(embedded_image("gemini://example.org/a.png", "A", "2"), None);
  }

  #[test]
  fn keeps_the_page_readable_when_a_link_has_an_invalid_port() {
    let url = Url::parse("gemini://example.org/current").unwrap();

    for prefix in ["https://", "gemini://", "/proxy/", "//"] {
      let content =
        format!("=> {prefix}example.org:abc/ Broken\n=> /next Next");
      let (_, html) = from_gemini(&content, &url, Route::Root, true).unwrap();

      assert!(html.contains("Broken</a>"));
      assert!(html.ends_with("Next</a></p>"));
    }
  }

  #[test]
  fn uses_the_first_heading_as_the_title_despite_extra_spaces() {
    let url = Url::parse("gemini://example.org/current").unwrap();

    for (heading, expected) in [
      ("#     Report", "Report"),
      ("#     1. Introduction", "1. Introduction"),
      ("#     *A* & <B>", "*A* &amp; &lt;B&gt;"),
      ("# -     Report", "Report"),
      ("# >     Report", "Report"),
      ("# - >     *A* & <B>", "*A* &amp; &lt;B&gt;"),
      ("# Report\r\r    Example", "Report"),
      ("# > ~~~\rReport", "Report"),
    ] {
      let content = format!("{heading}\n# Other");
      let (title, html) =
        from_gemini(&content, &url, Route::Root, true).unwrap();

      assert!(html.contains(expected), "{html}");
      assert_eq!(title, expected);
    }
  }

  #[test]
  fn preserves_formatting_in_standard_elements() {
    let url = Url::parse("gemini://example.org/current").unwrap();
    let (title, html) = from_gemini(
      "# *A* & B\nText **bold**\n* One\n* Two\n> Quote\n```alt\n<&>\"'\n\n```",
      &url,
      Route::Root,
      true,
    )
    .unwrap();

    assert_eq!(title, "A &amp; B");
    assert_eq!(
      html,
      concat!(
        "<h1><em>A</em> &amp; B\n</h1><p>Text <strong>bold</strong>\n</p>",
        "<ul><li>One\n</li>\n<li>Two\n</li></ul>",
        "<blockquote>Quote\n</blockquote><pre>&lt;&amp;&gt;&quot;'\n</pre>",
      ),
    );
  }

  #[test]
  fn preserves_blank_lines_between_headings_text_and_link_groups() {
    let url = Url::parse("gemini://example.org/current").unwrap();
    let content =
      "=> /one One\n\n=> /two Two\n# Heading\n\nText\n  \n\t\n=> /three Three";
    let (_, html) = from_gemini(content, &url, Route::Root, true).unwrap();
    let (_, unstyled) = from_gemini(content, &url, Route::Root, false).unwrap();

    assert!(html.contains("One</a></p><br><p>"));
    assert!(
      html
        .contains("Two</a></p><h1>Heading\n</h1><br><p>Text\n</p><br><br><p>")
    );
    assert!(html.ends_with("Three</a></p>"));
    assert!(unstyled.contains("Text\n</p><p></p><p></p><p>"));
    assert!(!unstyled.contains("<br>"));
  }

  #[test]
  fn rejects_unresolvable_links_without_returning_partial_html() {
    let url = Url::parse("gemini://example.org/current").unwrap();

    assert!(
      from_gemini(
        "Text\n=> //[invalid Broken\n# Heading\n=> /next Next",
        &url,
        Route::Root,
        true
      )
      .is_none()
    );
  }

  #[test]
  fn escapes_numbered_html_across_gemtext_nodes() {
    let gemtext = "1. <img src=x onerror=alert(1)>\n# 1. <img src=x \
                   onerror=alert(1)>\n=> /next 1. <img src=x \
                   onerror=alert(1)>\n* 1. <img src=x onerror=alert(1)>\n> 1. \
                   <img src=x onerror=alert(1)>\n";
    let url = Url::parse("gemini://example.org/current").unwrap();
    let (title, html) = from_gemini(gemtext, &url, Route::Root, true).unwrap();

    assert_eq!(title, "1. &lt;img src=x onerror=alert(1)&gt;");
    assert!(!html.contains("<img"));
    assert!(html.contains("&lt;img"));
  }

  #[test]
  fn escapes_numbered_text_without_changing_its_label() {
    assert_eq!(
      render_text("1. <script>alert(1)</script>"),
      "1. &lt;script&gt;alert(1)&lt;/script&gt;"
    );
    assert_eq!(
      render_text("1. <img src=x onerror=alert(1)>"),
      "1. &lt;img src=x onerror=alert(1)&gt;"
    );
    assert_eq!(render_text("1. First item"), "1. First item");
  }

  #[test]
  fn omits_raw_html_in_other_numbered_forms() {
    assert!(!render_text("10. <script>alert(1)</script>").contains("<script>"));
    assert!(!render_text("1) <script>alert(1)</script>").contains("<script>"));
  }
}

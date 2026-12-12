use std::sync::LazyLock;

pub static ENVIRONMENT: LazyLock<Environment> =
  LazyLock::new(Environment::from_environment);

pub struct Environment {
  pub port:                       u16,
  pub root:                       String,
  pub css_external:               Option<String>,
  pub primary_color:              Option<String>,
  pub favicon_external:           Option<String>,
  pub mathjax:                    bool,
  pub head:                       Option<String>,
  pub header:                     Option<String>,
  pub plain_text_route:           Vec<String>,
  pub condense_links:             Vec<String>,
  pub condense_links_at_headings: Vec<String>,
  pub proxy_by_default:           bool,
  pub keep_gemini:                Vec<String>,
  pub embed_images:               Option<String>,
  pub http09:                     bool,
  pub http09_port:                u16,
}

impl Environment {
  fn from_environment() -> Self {
    let root = variable("ROOT").unwrap_or_else(|| "gemini://fuwn.net".into());

    Self {
      port:                       port("PORT", 80),
      root:                       root.trim_end_matches('/').to_owned(),
      css_external:               variable("CSS_EXTERNAL"),
      primary_color:              variable("PRIMARY_COLOR")
        .or_else(|| variable("PRIMARY_COLOUR")),
      favicon_external:           variable("FAVICON_EXTERNAL"),
      mathjax:                    flag("MATHJAX", false),
      head:                       variable("HEAD"),
      header:                     variable("HEADER"),
      plain_text_route:           list("PLAIN_TEXT_ROUTE", "/robots.txt"),
      condense_links:             list("CONDENSE_LINKS", ""),
      condense_links_at_headings: list("CONDENSE_LINKS_AT_HEADINGS", ""),
      proxy_by_default:           flag("PROXY_BY_DEFAULT", true),
      keep_gemini:                list("KEEP_GEMINI", ""),
      embed_images:               variable("EMBED_IMAGES")
        .filter(|mode| !mode.is_empty()),
      http09:                     flag("HTTP09", false),
      http09_port:                port("HTTP09_PORT", 90),
    }
  }
}

fn variable(name: &str) -> Option<String> { std::env::var(name).ok() }

fn flag(name: &str, default: bool) -> bool {
  variable(name).map_or(default, |value| value.eq_ignore_ascii_case("true"))
}

fn list(name: &str, default: &str) -> Vec<String> {
  variable(name)
    .as_deref()
    .unwrap_or(default)
    .split(',')
    .filter(|value| !value.is_empty())
    .map(String::from)
    .collect()
}

fn port(name: &str, default: u16) -> u16 {
  let Some(value) = variable(name) else {
    return default;
  };

  value.parse().unwrap_or_else(|error| {
    log::warn!(
      "could not use {name} from environment variables, proceeding with \
       default port {default}: {error}"
    );

    default
  })
}

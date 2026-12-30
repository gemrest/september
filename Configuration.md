# Configuration

September reads environment variables at startup. Set them under `environment`
in [docker-compose.yaml](./docker-compose.yaml) or pass them to the executable.

The executable also reads `.env`. Process variables take precedence.
Quote values containing spaces or `#`.

```dotenv
ROOT=gemini://fuwn.net
PORT=8080
PRIMARY_COLOR="#24677d"
PLAIN_TEXT_ROUTE=/robots.txt,*.xml
CONDENSE_LINKS_AT_HEADINGS="## Quick Links"
```

## Server

| Variable | Default | Description |
| --- | --- | --- |
| `ROOT` | `gemini://fuwn.net` | Base Gemini URL for [requests without a proxy prefix](./README.md#routes). |
| `PORT` | `80` | HTTP listening port. Docker's `-p 8080:80` maps host port 8080 to container port 80. |
| `HTTP09` | `false` | Enable a separate HTTP/0.9 listener that returns raw bytes without headers or forms. |
| `HTTP09_PORT` | `90` | HTTP/0.9 listening port. |
| `RUST_LOG` | `september=warn,actix_web=info` | Log filter. |

With `HTTP09=true`, test the listener on its default port with
`printf 'GET /\r\n' | nc localhost 90`.

## Routes and Links

Separate list entries with commas. Spaces after commas become part of the next entry.

| Variable | Default | Description |
| --- | --- | --- |
| `PLAIN_TEXT_ROUTE` | `/robots.txt` | HTTP paths to serve as plain text. `*` matches any text. A custom list replaces the default. An empty value disables plain text routes. |
| `PROXY_BY_DEFAULT` | `true` | Rewrite Gemini links as HTTP paths. Set to `false` to preserve all `gemini://` links. |
| `KEEP_GEMINI` | Unset | Gemini URL patterns to exclude from link rewriting. |
| `CONDENSE_LINKS` | Unset | Capsule paths where adjacent links share a line. Use `/,/about` for two paths or `*` for all paths. |
| `CONDENSE_LINKS_AT_HEADINGS` | Unset | Exact Gemtext headings under which adjacent links share a line. Each match applies until the next heading. |
| `EMBED_IMAGES` | Unset | Unset or empty keeps the link. `1` displays the link and image. Any other non-empty value displays only the image. Unproxied Gemini URLs always remain links. |

### Link Exceptions

`KEEP_GEMINI` matches the full Gemini URL. `*` matches any text.
Patterns prefixed with `!` take precedence regardless of order.

With `PROXY_BY_DEFAULT=true`, this example rewrites links to `fuwn.net`
and preserves other Gemini URLs.

```dotenv
KEEP_GEMINI=!gemini://fuwn.net,!gemini://fuwn.net/*,gemini://*
```

## Appearance

The [built-in stylesheet](./default.css) follows the browser's light or dark theme.

| Variable | Default | Description |
| --- | --- | --- |
| `PRIMARY_COLOR` | `var(--base0D)` | Accent colour in the built-in stylesheet. September accepts `PRIMARY_COLOUR` if `PRIMARY_COLOR` is unset. |
| `CSS_EXTERNAL` | Unset | Comma-separated stylesheet URLs that replace the built-in stylesheet. Serve each as `text/css`. An empty value disables styles. |
| `FAVICON_EXTERNAL` | Unset | URL of the site's icon. |
| `HEADER` | Unset | Trusted HTML above the content on pages served through `ROOT`. |
| `HEAD` | Unset | Trusted HTML inside the document's `<head>` element. |
| `MATHJAX` | `false` | Load MathJax from jsDelivr on styled pages. |

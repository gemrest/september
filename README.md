# September

[![Check](https://github.com/gemrest/september/actions/workflows/check.yaml/badge.svg?branch=main)](https://github.com/gemrest/september/actions/workflows/check.yaml)

September is a Gemini-to-HTTP proxy written in Rust. It converts Gemtext to
HTML and renders Gemini prompts as forms that work without JavaScript.

## Quick Start

```sh
docker run --rm -p 8080:80 -e ROOT=gemini://fuwn.net fuwn/september:latest
```

Open [http://localhost:8080/](http://localhost:8080/) to view `gemini://fuwn.net`.
Change `ROOT` to serve a different capsule.

From the repository root, run `docker compose up -d` to use the published
image or `PORT=8080 cargo run --locked` to build and run from source.

See [Configuration](./Configuration.md) for environment variables and defaults.

## Routes

September appends the request path to `ROOT` unless a route specifies another
destination. Setting `ROOT` does not restrict which capsules clients can access.

| HTTP path | Response |
| --- | --- |
| `/` | HTML for the capsule at `ROOT`. |
| `/robots.txt` | The capsule's `robots.txt` as plain text by default. |
| `/proxy/geminiprotocol.net/` | HTML for `gemini://geminiprotocol.net/`. `/x/` is an alias for `/proxy/`. |
| `/nocss/geminiprotocol.net/` | HTML body without the stylesheet. Input prompts still use forms. |
| `/raw/geminiprotocol.net/` | Original response bytes or a plain text input prompt. |

## Proxy Behaviour

September checks the capsule's [robots.txt](gemini://geminiprotocol.net/docs/companion/robots.gmi)
before fetching a page and at each redirect. A missing file allows access.
A matching `Disallow` rule for `webproxy` or `*` returns HTTP 403. If the
check fails, September returns HTTP 503 and caches the failure for one minute.

Each Gemini request has a 30-second timeout and a 32 MiB response limit.
The full fetch, including policy checks and up to five redirects, has a
90-second timeout.

September accepts self-signed certificates. It stores the first certificate
for each host and port pair in memory and rejects changes until it expires.
The cache holds up to 4,096 pairs. Restarting September clears it.

## Origins

The story of September starts with a simple request to add environment variable-configurable options to a pre-existing Gemini proxy.

The proxy in question already had options, just that they were command-line flag configurable options. Apparently, containerising a networked application is not a "valid use-case", and everyone should prefer running raw binaries on their systems and servers. Also, finicky command-line arguments reign superior to the industry standard environment variable, or at least that's what I gather from this author's response to adding a few extra lines of code that I already wrote out for environment variable support.

Anyway, I forked the proxy. Somewhere down the line, I realised that this proxy just isn't cutting it and was poorly designed to begin with, so I threw it in the figurative trash, and wrote September from scratch.

In the end, it all worked out, since September has become the easiest to configure, most feature-packed, quickest to understand (and quickest in general) Gemini-to-HTTP proxy of the bunch.

## License

This project is licensed with the [GNU General Public License v3.0](./LICENSE).

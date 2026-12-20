# homedeck-linker

Reads the pages that messages link to (spec 6.6, F-LN-1..5) and publishes what it found as
`enrich.done.link`. The indexer stores it in `links`: the linker has **no database** and sits on
the `sandbox` and `egress` networks, so a page that fools it can reach nothing but NATS, and
NATS only lets the `linker` user consume `LINK/linker` and publish `enrich.done.link`,
`enrich.done.failed`, `evt.heartbeat.linker` and `evt.alert.>`.

Run: `python -m homedeck_linker`.

## Pipeline (`service.py`)

1. `link.found` is re-normalised (`homedeck_common.urls`). `t.me` links are never fetched
   (status `skipped`; internal message links are the indexer's job).
2. YouTube and similar video hosts go to yt-dlp (`video.py`): metadata and subtitles only, never
   the media itself.
3. Everything else is fetched by `fetcher.py` behind the SSRF guard (`guard.py`), after
   `robots.txt` (`robots.py`), at most one request per `linker.per_domain_interval_s` per host
   (`limiter.py`). HTML goes through trafilatura, PDF through pypdf (first 30 pages, text layer
   only). A page with less than `linker.js_fallback_below_chars` of text that looks script
   rendered is retried in headless Chromium (`browser.py`).
4. The result is a `LinkResult` with status `ok`, `skipped`, `blocked`, `too_large`,
   `unsupported`, `http_<code>` or `error`.

Transient failures (timeouts, DNS trouble, 429/5xx) are retried by the consumer's backoff; on
the last delivery the failure is published as a result instead. A job that raises is reported by
`FailedSink` as `enrich.done.failed`; the consumer loop itself raises the `job_failed` alert.

## SSRF defence (F-LN-5)

- Only `http` and `https`, no credentials in the URL, ports 80, 443, 8080 and 8443 only.
  (Public hosts on odd ports are mostly other people's databases and mail servers; the web
  does not need them.)
- Before the first request and before every redirect hop the host is resolved here, and the
  target is refused if **any** address is not public: private, loopback, link-local, CGNAT
  (100.64/10, Tailscale), unique-local, multicast, reserved, unspecified, and IPv6 forms that
  carry an IPv4 address (mapped, 6to4, Teredo, NAT64) are judged by the IPv4 inside.
- The request is then sent to the vetted IP itself (`Host` and TLS SNI keep the name), so a DNS
  answer that changes between the check and the connection cannot be used.
- Redirects are followed by hand, at most `linker.max_redirects`.
- The browser never opens a connection itself: every request of a page is intercepted and
  served by the same guarded fetcher; WebSockets are refused; a dead proxy and an empty
  resolver are configured as a second wall.
- yt-dlp is limited to a short list of video hosts and extractors; subtitle files are fetched
  by the guarded fetcher.

Page text is data: it is never logged, and neither are URLs (only `url_hash` and the domain).

# Screenshot gallery

These screenshots are copied from the actual Stage 8 Chromium smoke test
against the Rust release process and deterministic loopback DNS fixtures.
They illustrate the application, not public Internet performance.

| Screenshot | View |
|---|---|
| [01 — Configuration](01-configuration.png) | Desktop plan and validation |
| [02 — Results](02-results-desktop.png) | Mixed full/silent fixture, desktop |
| [03 — Mobile results](03-results-mobile.png) | 390 CSS-pixel results viewport |
| [04 — Timeout](04-timeout.png) | Zero valid replies, unavailable latency |

The [browser evidence](browser-evidence.json) and
[gallery manifest](gallery-manifest.json) identify the QA session and
record image checksums. The release preparation command copies actual
generated images; it never creates substitute dashboard images.

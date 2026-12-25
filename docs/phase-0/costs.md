# Infrastructure and running costs

Prices looked up on 2026-12-25; server and CI prices come from third-party summaries, so check them with the provider before buying.

**Today: nothing.** Phase 0 has no hosted server, and OpenFreeMap is free.

## A first public release

| | Choice | A month |
|---|---|---|
| Server and PostgreSQL | One small Hetzner machine (CX23 at €5.49, CX33 at €8.49) plus €0.50 for IPv4 | €6 to €9 |
| Map files, regions only | Cloudflare R2, 100 GB at $0.015 a GB after 10 free | $1.35 |
| Map files, the planet | R2, 120 GB | $1.65 |
| Map requests | R2 has no traffic fee; reads are $0.36 a million after 10 million free | $0 at first |
| Backups | R2, a few GB | under $0.20 |
| CI | Free for a public repository | $0 |

About **€10 a month**. Hetzner's small plans were reported out of stock in November 2026, so have a second provider ready.

## What grows

- **Photos** are the real cost. 1,000 travellers with 1 GB each are 1 TB, or about $15 a month on R2. They stay on the device unless the user shares them.
- **Map downloads** don't grow the bill much: a thousand areas of 300 requests are 300,000 reads.

## Fixed costs

- Google Play: $25 once. Apple Developer Program: $99 a year, needed for any iPhone installation outside a simulator. (From memory, not looked up.)
- **CI in a private repository:** a macOS minute costs about $0.062, ten times a Linux minute. A free account's allowance is about 190 macOS minutes a month, or a handful of iOS builds. The iOS workflow runs only when the app changes.

An app that is free forever needs costs that stay near zero for each user, which is why everything works on the device first.

Sources: [Hetzner prices](https://costgoat.com/pricing/hetzner), [Hetzner availability](https://ployz.dev/blog/hetzner-pricing), [Cloudflare R2](https://developers.cloudflare.com/r2/pricing/), [GitHub Actions](https://cicdcost.com/github-actions-pricing), [macOS runners](https://macswarm.com/blog/github-actions-macos-runner-cost-2026/).

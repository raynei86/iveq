# iveq

A desktop app that translates Japanese, Chinese and Korean novels into English EPUBs with an LLM, for readers rather than programmers. In development: the Reader view works (milestone M2); the latest Windows test build is on the [nightly release](https://github.com/raynei86/iveq/releases/tag/nightly).

- Design: [docs/design.md](docs/design.md)
- Test results: [docs/spikes](docs/spikes)

## Develop

Needs Rust 1.95+, Node 22+, pnpm, and [Tauri's system packages](https://v2.tauri.app/start/prerequisites/).

```
pnpm install
pnpm build            # needed once before building the Rust app
cargo test --workspace
pnpm test
pnpm tauri dev        # opens the app
pnpm types            # regenerate TypeScript types after changing crates/types
```

MIT licensed.

## Commits

[Conventional Commits](https://www.conventionalcommits.org) with a scope: `feat(ingest): split line-break paragraphs`. Scopes match the code: `types`, `ingest`, `store`, `llm`, `pipeline`, `app` (crates/app and src-tauri), `ui`, `ci`, `docs`, `repo`. One logical change per commit, with tests in the same commit.

## Checking the UI

- `pnpm test:e2e` drives the real UI and app core in Chromium with a stand-in provider, from an empty shelf to an EPUB.
- `IVEQ_SELFTEST=1` makes the desktop app check its own window, print the result and exit. `IVEQ_DATA` chooses another data folder.

## Translating without the app

`iveq-headless` runs the whole pipeline from a terminal, for testing:

```sh
cargo run -p iveq-pipeline -- book.epub out.epub ja --mock 0   # no provider, fake text
set -a; . ./.env; set +a                                       # IVEQ_BASE_URL, IVEQ_API_KEY
cargo run -p iveq-pipeline -- book.epub out.epub ja --limit 0.50
```

Progress is saved in `out.iveq`. Run the same command again to continue.

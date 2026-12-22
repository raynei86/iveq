# iveq

A desktop app that translates Japanese, Chinese and Korean novels into English EPUBs with an LLM, for readers rather than programmers. Early development: milestone M0 (contracts and spikes).

- Design: [docs/design.md](docs/design.md)
- M0 results: [docs/spikes/m0-results.md](docs/spikes/m0-results.md)

## Develop

Needs Rust 1.95+, Node 22+, pnpm, and [Tauri's system packages](https://v2.tauri.app/start/prerequisites/).

```
pnpm install
pnpm build            # needed once before building the Rust app
cargo test --workspace
pnpm test
pnpm tauri dev        # opens the token editor check
pnpm types            # regenerate TypeScript types after changing crates/types
```

MIT licensed.

## Commits

[Conventional Commits](https://www.conventionalcommits.org) with a scope: `feat(ingest): split line-break paragraphs`. Scopes match the code: `types`, `ingest`, `store`, `llm`, `pipeline`, `app` (src-tauri), `ui`, `ci`, `docs`, `repo`. One logical change per commit, with tests in the same commit.

## Translating without the app

`iveq-headless` runs the whole pipeline from a terminal, for testing:

```sh
cargo run -p iveq-pipeline -- book.epub out.epub ja --mock 0   # no provider, fake text
set -a; . ./.env; set +a                                       # IVEQ_BASE_URL, IVEQ_API_KEY
cargo run -p iveq-pipeline -- book.epub out.epub ja --limit 0.50
```

Progress is saved in `out.iveq`. Run the same command again to continue.

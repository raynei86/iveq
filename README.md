# iveq

A desktop app that translates Japanese, Chinese and Korean novels into EPUBs in English or Simplified Chinese (the latter from Japanese and Korean) with the help of an LLM.

In development: the Reader view (M2) and the Editor view (M3) work; the latest Windows test build is on the [nightly release](https://github.com/raynei86/iveq/releases/tag/nightly).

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

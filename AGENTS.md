# Notes for agents

Setup and everyday commands are in [README.md](README.md). [README.zh-CN.md](README.zh-CN.md) is its Chinese version; keep the two saying the same.

## Commits

[Conventional Commits](https://www.conventionalcommits.org) with a scope: `feat(ingest): split line-break paragraphs`. Scopes match the code: `types`, `ingest`, `store`, `llm`, `pipeline`, `local`, `app` (crates/app and src-tauri), `ui`, `site`, `ci`, `docs`, `repo`. One logical change per commit, with tests in the same commit.

## Checking the UI

- `pnpm test:e2e` runs the journeys in `e2e`, a few at once (`IVEQ_JOBS=1` for one at a time). They drive the real UI and app core in Chromium with a stand-in provider, from an empty shelf to an EPUB, in both views and for a book that continues a series. A new journey needs a port of its own.
- `IVEQ_SELFTEST=1` makes the desktop app check its own window, print the result and exit. `IVEQ_DATA` chooses another data folder.

## Releasing

Push a `v1.2.3` tag and wait for CI, which signs the packages with the key in the repository's secrets. Then:

```sh
rm -rf target/publish && mkdir -p target/publish && cd target/publish
gh run download RUN_ID                      # iveq-windows, iveq-linux, iveq-mac
cat iveq-*/SHA256SUMS.txt > SHA256SUMS.txt
rm iveq-*/SHA256SUMS.txt
mv iveq-windows/* iveq-linux/* iveq-mac/* .
rmdir iveq-windows iveq-linux iveq-mac
node ../../scripts/latest-json.mjs . 1.2.3
gh release create v1.2.3 --draft --verify-tag *
```

Publish the draft only when every file is there: installed copies read `latest.json` from the latest release. Never replace the signing key, or they can no longer update.

## The website

`site` is the landing page at https://www.raynei.dev/iveq/, in English and Chinese; keep the two pages saying the same, except for readings above words, which only Chinese translations have. `node site/build.mjs` puts it together in `target/site`. The workflow in `.github/workflows/pages.yml` publishes it when `site` or the pictures change on `master`, and after each release to update the download links.

## Checking exported books

`scripts/epubcheck.sh` exports a small book of every kind and checks them with EPUBCheck. Needs Java. Give it files to check those instead.

## Translating without the app

`iveq-headless` runs the whole pipeline from a terminal, for testing:

```sh
cargo run -p iveq-pipeline -- book.epub out.epub ja --mock 0   # no provider, fake text
set -a; . ./.env; set +a                                       # IVEQ_BASE_URL, IVEQ_API_KEY
cargo run -p iveq-pipeline -- book.epub out.epub ja --limit 0.50
```

`--earlier volume1.txt,volume2.txt` adds earlier volumes in the language of the translation, and `--approve-names` accepts every name they match.

Progress is saved in `out.iveq`. Run the same command again to continue.

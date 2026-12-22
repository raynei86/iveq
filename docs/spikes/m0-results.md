# M0 results

Run on 2026-12-22, Fedora Linux, Rust 1.95, WebKitGTK 2.54.

## Spike 1: byte-span EPUB round trip. Passed

26 books from the IDPF EPUB 3 sample set, including vertical Japanese, ruby, Arabic, footnotes, tables, maths, obfuscated fonts and a 2,014-document Mahabharata.

- Exporting without translations leaves every ZIP entry byte-identical, in all 26.
- Replacing every block with its own source text preserves document structure and text in all 26. Documents containing ruby are excluded from this comparison, because ruby is removed on purpose; EPUBCheck covers them instead.
- EPUBCheck 5.4 reports no new problems in the 25 books compared. The Mahabharata was left out of that comparison because of its size.
- Property tests cover 2,000 random documents per run. Zip bombs, path traversal and DRM are refused.
- Token load is light in prose: most novels need 0 to 8 tokens in their heaviest paragraph.

Limits: these are well-made samples. Real store-bought and fan-made books are messier, and none of the 26 needed the malformed-XHTML repair path, which is not built yet. Text drawn inside SVG is not translated (one French comic had no translatable text).

Repeat: `cargo run --release -p iveq-ingest --example roundtrip -- FOLDER`

## Spike 2: token survival. Harness ready, not yet measured

No API key or local model was available. The harness was checked against a scripted local server and correctly reported intact, damaged, blank, schema-less and rejected-key replies.

```
IVEQ_API_KEY=... cargo run --release -p iveq-llm --example token_survival -- deepseek-v4.1-flash glm-5.3 qwen3.8-max
```

It sends 57 short paragraphs (19, three times) per model to OpenCode. Model names come from OpenCode's list on this date.

Proposed bar: at least 95% of paragraphs intact on the first try. Below that, change the token format before M1 builds on it.

## Spike 3: token editor and WebView. Passed on Linux only

Automated checks inside the real WebKitGTK WebView pass: badges draw, the cursor steps over them, native typing and deleting work beside them, undo restores them, 20,000 channel messages arrive in order, remote requests are blocked, and ungranted window commands are denied.

Not tested: Windows WebView2, macOS WKWebView, and real input-method typing on any system. Automated tests cannot stand in for an input method, so this needs a person: run the app and follow the three steps on screen.

Repeat: `IVEQ_SELFTEST=1 ./target/debug/iveq` after `cargo build -p iveq --features tauri/custom-protocol`.

## Changes to the design

1. `rusqlite_migration` 2.9 does not support `rusqlite` 0.44. Replaced by a small built-in migration runner.
2. `paragraph_versions` gained `batch_id`, needed to undo "rename everywhere" as one step.
3. `token_map` gained a `ruby` entry kind. It never appears as a token in the text.
4. Blocks with three or more line breaks are split into one paragraph per line, as web novels often use `<br>` instead of `<p>`.
5. OpenCode added as the main provider, with a `provider_models` command for its live model and price list.

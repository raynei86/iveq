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

## Spike 2: token survival. Passed

Measured on DeepSeek's own API. Share of paragraphs whose markers came back intact on the first try, thinking off, 266 deliberately marker-heavy paragraphs each:

- `deepseek-flash`, `[[TAG_01]]` markers: 97.7%
- `deepseek-flash`, `<t1>` markers: 99.2%
- `deepseek-flash`, either format plus a worked example: 99.2%
- `deepseek-v4-pro`, `<t1>` markers plus the example: 100%

An earlier run of only 57 paragraphs gave 93% for the first row, which shows how noisy small samples are. The differences between formats are small enough to be chance. The saving is not: `<t1>` markers used about 23% fewer output tokens.

**Decision:** requests use `<t1>` markers and the worked example. Books still store `[[TAG_01]]`, and validation runs on the stored form. If a book's own text contains something like `<t1>`, that request falls back to the stored form.

Most failures were in paragraphs with nested markers. No paragraph was ever missing or duplicated. Thinking mode kept all 57 intact but used about 7 times the output tokens, so it stays off by default.

Not measured: OpenCode, other model families and local models.

Repeat: `cargo run --release -p iveq-llm --example token_survival -- deepseek-flash`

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

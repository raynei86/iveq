# Changelog

## 0.3.0 - 2026-12-22

The Editor view.

- **Check a translation closely.** The Editor view shows the original beside the English. Switch between Reader and Editor at any time.
- Correct the text directly, use or dismiss suggested fixes, or comment and have just that passage translated again.
- Approve parts one by one, or all clean parts at once. Your own text is never overwritten, and nothing is approved without you.
- Keep a glossary: review the terms iveq finds, add your own, and import or export them.
- Correct the summaries the model reads before later chapters.
- Everything works from the keyboard. Press ? on a passage to see how.

### Known limits

- The Editor view has not been tried with a Japanese, Chinese or Korean keyboard.
- The Windows installer is not signed, so Windows may warn about an unknown publisher.

## 0.2.0 - 2026-12-22

Local models.

- **Models on your own computer, without Ollama.** iveq checks your graphics card and memory, recommends a model, downloads it and runs it. Nothing else needs to be installed.
- Choose any model from the list, or use a `.gguf` model file you already have.
- Downloads can be stopped and continued, and are checked before use.
- After setup, iveq estimates how long a novel will take on your computer.

### Known limits

- Local models are much slower than an online service, and small ones make more mistakes.
- Translating with a graphics card on Windows has not been tried yet.
- The Windows installer is not signed, so Windows may warn about an unknown publisher.

## 0.1.0 - 2026-12-22

The first release: an early test version with the Reader view.

### What it does

- Imports Japanese, Chinese and Korean novels from EPUB, TXT and HTML files.
- Translates them into English with your own account at OpenCode, DeepSeek or another OpenAI-compatible service, or with Ollama on your computer.
- Pauses after the first chapter to ask about names, then carries on by itself. Progress is saved, so a stopped translation can continue.
- Checks its own work, fixes what it can and lists the passages it is unsure of.
- Lets you see the original text, have a passage translated again, and rename something everywhere.
- Saves the result as an EPUB.

### Known limits

- The Windows installer is not signed, so Windows may warn about an unknown publisher.
- Real translations have only been tested with DeepSeek, on short stories.
- The Editor view and automatic updates are not built yet.

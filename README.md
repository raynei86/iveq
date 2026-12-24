<div align="center">

<img src="src-tauri/icons/128x128@2x.png" width="112" alt="">

# iveq

**Read Japanese, Chinese and Korean novels in your own language.**

English · [简体中文](README.zh-CN.md)

[Website](https://www.raynei.dev/iveq/) · [Download](#install) · [How it works](#how-it-works) · [Changelog](CHANGELOG.md)

</div>

`iveq` is a desktop app that translates whole novels with an AI model and saves them as EPUBs. It keeps names consistent from chapter to chapter, checks its own work, and shows you the passages it is unsure of. You can simply read the result, or edit it line by line.

![The Reader view: an English translation, with the Japanese original shown under one passage](docs/images/reader.png)

| From                      | Into               |
|---------------------------|--------------------|
| Japanese, Korean, Chinese | English            |
| Japanese, Korean          | Simplified Chinese |

It opens EPUB, TXT and HTML files; you can also drop them on the window. DRM-protected books are not supported.

## Features

**For reading**

- Starts with the story: title pages, copyright notices and credits are left out unless you want them.
- Translates two chapters ahead of you as you read, or the whole book at once.
- Asks a few questions about names after the first chapter, then carries on by itself.
- Shows the original of any passage, and translates it again if something seems off.
- Search, bookmarks, full screen, and a choice of size, font and colours.
- Continues a series: add the earlier volumes in the language you translate into, and `iveq` picks up their names, voice and story.
- Adds new chapters to a book you have already started.
- Keeps your books on a shelf with their covers. You can read one while another is translated.

**For editing**

- Original and translation side by side, with suggested fixes, comments and earlier versions.
- A glossary that you can review, import and export.
- Search across the book, questions to the AI about a passage, and translator's notes.

**For keeping**

- Saves EPUB 3 files with the original's pictures and links, a complete table of contents, and the typography of the new language.

| Checking a translation in the Editor view | Answering questions about names |
|---|---|
| ![The Editor view: original and translation side by side, with a mistake explained and a correction suggested](docs/images/editor.png) | ![A list of questions about how names and terms should be written in English](docs/images/questions.png) |

<sub>Screenshots: the first three of Natsume Sōseki's <i>Ten Nights of Dreams</i> (public domain, text from <a href="https://www.aozora.gr.jp/cards/000148/card799.html">Aozora Bunko</a>), translated by iveq with DeepSeek and not edited.</sub>

## Install

**Windows:** download the installer from the [latest release](https://github.com/raynei86/iveq/releases/latest) and open it. It is not signed, so Windows may warn about an unknown publisher: choose "More info", then "Run anyway".

**Linux (x86-64):** there are three downloads in the [latest release](https://github.com/raynei86/iveq/releases/latest):

- `.rpm` for Fedora and openSUSE, `.deb` for Debian and Ubuntu. Both add `iveq` to your apps and to "Open with".
- `.AppImage` for everything else. Allow it to run in the file's properties (or with `chmod +x`), then open it.

**Mac (Apple silicon, macOS 13 or later), experimental:** the Mac version is **much less tested** than the ones for Windows and Linux. Before each release, only an automatic check starts it; nobody has used it for a whole book yet. Please [report](https://github.com/raynei86/iveq/issues) what does not work.

1. Open the `.dmg` from the [latest release](https://github.com/raynei86/iveq/releases/latest) and drag `iveq` to Applications.
2. Open `iveq`. It is not signed by a developer that Apple knows, so macOS refuses.
3. Go to System Settings → Privacy & Security, scroll down to the message about `iveq`, and choose "Open Anyway".

After an update, you may have to do this again, and macOS may ask whether `iveq` can use your saved API key.

For Macs with an Intel processor, you can [build iveq from source](#build-from-source).

## Choose a model

`iveq` asks for one of these when you translate your first book:

| Local vs. Online                                                                    | Cost                | Good to know                                                                                                                     |
|-------------------------------------------------------------------------------------|---------------------|----------------------------------------------------------------------------------------------------------------------------------|
| **Online service:** OpenCode, DeepSeek, or any other that works like the OpenAI API | You pay the service | Needs your own API key. Better and faster than most computers can manage.                                                        |
| **On your computer**                                                                | Free                | `iveq` recommends a Gemma 4 model for your hardware, then downloads and runs it. You can also use your own `.gguf` file or Ollama. |

As a guide to cost, a 293,000-character Japanese text took one to two hours with DeepSeek and cost $1.22 off-peak and $2.79 at peak prices ([details](docs/spikes/full-novel.md)).

### Privacy

Your books stay on your computer. With an online service, the text being translated is sent to that service and nowhere else. `iveq` also asks GitHub once a day whether there is a newer version, which sends nothing about you or your books. It downloads one only when you press "Update and restart". API keys are kept in your system's password store, or only until you close `iveq` if you prefer.

## How it works

1. **Prepare.** The book is split into chapters and parts, and its formatting is protected so that it survives translation.
2. **Translate.** Each part is translated in order, together with the glossary, summaries of the story so far and the text just before it.
3. **Check.** Code looks for missing text, broken formatting and wrong names, and a second AI pass, which you can turn off, compares the translation with the original. `iveq` fixes what it can and shows you the rest.
4. **Save.** The translation goes back into the original book, so pictures and links stay in place.

Progress is saved throughout, so you can stop and continue at any time.

Translations still contain mistakes, and not all of them are caught. Most testing so far was on Japanese novels with DeepSeek. Known limits are listed with each version in the [changelog](CHANGELOG.md).

## Build from source

You need Rust 1.95+, Node 22+, [pnpm](https://pnpm.io/installation) and [Tauri's system packages](https://v2.tauri.app/start/prerequisites/).

```sh
git clone https://github.com/raynei86/iveq.git
cd iveq
pnpm install
pnpm tauri dev      # run the app
pnpm tauri build    # make an installer for your system
```

### Tests

```sh
pnpm build                # needed once before the Rust tests
cargo test --workspace
pnpm test
pnpm test:e2e             # the whole app in Chromium, with a stand-in for the AI
```

After changing `crates/types`, run `pnpm types` to update the TypeScript types.

### Finding your way around

`iveq` is a Rust core with a React interface, in a [Tauri](https://tauri.app) window.

| Folder                         | What it holds                                            |
|--------------------------------|----------------------------------------------------------|
| `crates/ingest`                | Reading books and writing EPUBs                          |
| `crates/pipeline`              | Translation, checks, glossary and summaries              |
| `crates/llm`, `crates/local`   | Online services, and models on your computer             |
| `crates/store`, `crates/types` | Database, and types shared with the interface            |
| `crates/app`, `src-tauri`      | Everything the window can ask for, and the window itself |
| `ui`                           | The interface                                            |

[docs/design.md](docs/design.md) explains the design and the reasons behind it, [docs/spikes](docs/spikes) has the test results, and [AGENTS.md](AGENTS.md) covers commit style and further checks.

## Contributing

Bug reports and ideas are welcome in the [issues](https://github.com/raynei86/iveq/issues). For a translation problem, please include the language, the model and a short passage.

## License

[MIT](LICENSE). Please respect the copyright of the books you translate.

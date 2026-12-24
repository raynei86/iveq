<div align="center">

<img src="src-tauri/icons/128x128@2x.png" width="112" alt="">

# iveq

**用中文读日文、韩文小说。**

[English](README.md) · 简体中文

[网站](https://www.raynei.dev/iveq/zh/) · [下载](#安装) · [工作原理](#工作原理) · [更新日志](CHANGELOG.md)（英文）

</div>

`iveq` 是一款桌面软件，用 AI 模型翻译整本小说，并保存为 EPUB。它让人名在各章之间保持一致，会检查自己的译文，把拿不准的段落指给你看。译文可以直接读，也可以逐句修改。

![阅读模式：一段中文译文下方显示着日文原文](docs/images/zh-reader.png)

| 原文             | 译文     |
|------------------|----------|
| 日文、韩文、中文 | 英文     |
| 日文、韩文       | 简体中文 |

支持打开 EPUB、TXT 和 HTML 文件，也可以直接把文件拖到窗口里。不支持带 DRM 保护的书。

## 功能

**阅读**

- 直接从正文开始：扉页、版权信息和制作信息默认不翻译，需要时可以再译。
- 边读边译，始终领先你两章；也可以一次译完整本书。
- 第一章译完后问几个关于人名的问题，之后自行继续。
- 任何段落都能查看原文；觉得不对劲，可以让它重新翻译。
- 支持搜索、书签和全屏，字号、字体和颜色都可以选。
- 支持系列作品：添加前几卷的译本（须与本次的译文语言相同），`iveq` 会沿用其中的译名、文风和剧情。
- 已经开始翻译的书，可以继续添加新章节。
- 书籍连同封面摆在书架上。翻译一本的同时，可以读另一本。

**编辑**

- 原文与译文左右对照，附修改建议、批注和历史版本。
- 术语表可以审阅、导入和导出。
- 全书搜索，就某个段落向 AI 提问，添加译注。

**保存**

- 保存为 EPUB 3 文件，保留原书的图片和链接，目录完整，并按译文语言排版。

| 在编辑模式中检查译文 | 回答关于人名的问题 |
|---|---|
| ![编辑模式：原文和译文左右对照，一处错误附有说明和修改建议](docs/images/zh-editor.png) | ![关于人名和术语译法的问题列表](docs/images/zh-questions.png) |

<sub>截图内容为夏目漱石《梦十夜》的前三夜（已进入公版领域，原文来自<a href="https://www.aozora.gr.jp/cards/000148/card799.html">青空文库</a>），由 iveq 使用 DeepSeek 翻译，未经人工修改。</sub>

## 安装

**Windows：** 从[最新版本](https://github.com/raynei86/iveq/releases/latest)下载安装程序并打开。安装程序没有签名，Windows 可能会提示发布者未知：点“更多信息”，再点“仍要运行”。

**Linux（x86-64）：** [最新版本](https://github.com/raynei86/iveq/releases/latest)提供三种下载：

- `.rpm` 用于 Fedora 和 openSUSE，`.deb` 用于 Debian 和 Ubuntu。两者都会把 `iveq` 添加到应用列表和“打开方式”中。
- `.AppImage` 用于其他发行版。在文件属性中允许执行（或运行 `chmod +x`），然后打开。

**Mac（Apple 芯片，macOS 13 或更高版本），试验版：** Mac 版的测试**远不如** Windows 版和 Linux 版充分。每次发布前只做过一项自动启动检查，还没有人用它读完或译完一整本书。遇到问题请[反馈](https://github.com/raynei86/iveq/issues)。

1. 打开从[最新版本](https://github.com/raynei86/iveq/releases/latest)下载的 `.dmg`，把 `iveq` 拖到“应用程序”中。
2. 打开 `iveq`。它没有 Apple 认可的开发者签名，所以 macOS 会拒绝打开。
3. 打开“系统设置”→“隐私与安全性”，向下找到关于 `iveq` 的提示，点“仍要打开”。

更新后可能需要再操作一次，macOS 也可能询问是否允许 `iveq` 使用你保存的 API 密钥。

Intel 芯片的 Mac 可以[从源码构建](#从源码构建)。

## 选择模型

翻译第一本书时，`iveq` 会让你从以下两种方式中选一种：

| 在线还是本地 | 费用 | 说明 |
|---|---|---|
| **在线服务：** OpenCode、DeepSeek，或其他兼容 OpenAI API 的服务 | 向服务商付费 | 需要你自己的 API 密钥。比大多数电脑本地运行更好、更快。 |
| **本地模型** | 免费 | `iveq` 根据你的硬件推荐一个 Gemma 4 模型，并负责下载和运行。也可以使用自己的 `.gguf` 文件或 Ollama。 |

费用参考：用 DeepSeek 翻译一部 293,000 字的日文文本，耗时一到两小时，非高峰时段花费 1.22 美元，高峰时段 2.79 美元（[详情](docs/spikes/full-novel.md)，英文）。

### 隐私

你的书留在你的电脑上。使用在线服务时，待翻译的文字只会发给该服务。此外，`iveq` 每天向 GitHub 查询一次是否有新版本，查询时不发送任何关于你或你的书的信息。只有当你点击“更新并重启”时，它才会下载新版本。API 密钥保存在系统的密码库中；你也可以选择只保留到关闭 `iveq` 为止。

## 工作原理

1. **准备。** 把书分成章节和部分，并保护原有格式，使其在翻译后完好无损。
2. **翻译。** 按顺序翻译每个部分，同时参考术语表、前情摘要和紧接着的上文。
3. **检查。** 程序查找漏译、损坏的格式和写错的名字；AI 再对照原文检查一遍（这一步可以关闭）。能修的 `iveq` 会修好，其余的指给你看。
4. **保存。** 译文写回原书，图片和链接都留在原处。

进度会随时保存，可以随时停下，之后接着译。

译文仍会有错，也不是每处错误都能查出来。目前的测试主要是用 DeepSeek 翻译日文小说。每个版本的已知问题见[更新日志](CHANGELOG.md)（英文）。

## 从源码构建

需要 Rust 1.95+、Node 22+、[pnpm](https://pnpm.io/installation) 和 [Tauri 所需的系统依赖](https://v2.tauri.app/start/prerequisites/)。

```sh
git clone https://github.com/raynei86/iveq.git
cd iveq
pnpm install
pnpm tauri dev      # 运行应用
pnpm tauri build    # 为当前系统生成安装包
```

### 测试

```sh
pnpm build                # 运行 Rust 测试前需要执行一次
cargo test --workspace
pnpm test
pnpm test:e2e             # 在 Chromium 中测试整个应用，用替身代替 AI
```

修改 `crates/types` 后，运行 `pnpm types` 更新 TypeScript 类型。

### 代码结构

`iveq` 由 Rust 核心和 React 界面组成，运行在 [Tauri](https://tauri.app) 窗口中。

| 目录                           | 内容                               |
|--------------------------------|------------------------------------|
| `crates/ingest`                | 读取书籍、生成 EPUB                |
| `crates/pipeline`              | 翻译、检查、术语表和摘要           |
| `crates/llm`、`crates/local`   | 在线服务与本地模型                 |
| `crates/store`、`crates/types` | 数据库，以及与界面共用的类型       |
| `crates/app`、`src-tauri`      | 窗口可以调用的全部功能，和窗口本身 |
| `ui`                           | 界面                               |

[docs/design.md](docs/design.md) 说明设计及其理由，[docs/spikes](docs/spikes) 是测试结果，[AGENTS.md](AGENTS.md) 介绍提交格式和其他检查（均为英文）。

## 参与贡献

欢迎在 [issues](https://github.com/raynei86/iveq/issues) 中反馈问题、提出想法。反馈翻译问题时，请注明语言、使用的模型，并附一小段原文。

## 许可证

[MIT](LICENSE)。请尊重所译书籍的版权。

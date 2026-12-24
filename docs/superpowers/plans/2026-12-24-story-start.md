# Starting Where the Story Starts: Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** iveq leaves out title pages, copyright notices, credits, contents pages and author bios by itself, and a page that was left out can be read and translated later.

**Architecture:** `crates/ingest` marks each chapter of an imported file with a reason to leave it out, or none. The import list starts with those unticked. The store keeps the text of a left-out chapter with its reason, and every query that feeds translation, cost, progress or export passes over it. One new command translates a single left-out page outside the normal run.

**Tech Stack:** Rust (`regex`, `rusqlite`), `ts-rs` bindings, React 19, Playwright journeys. No new dependencies.

**Spec:** `docs/superpowers/specs/2026-12-24-story-start-design.md`

## Global Constraints

- A page over 1,500 characters, or with a line of dialogue, is never left out.
- If every page of a file matches, none is left out.
- Blurbs, afterwords and chapter title pages are translated.
- Books already on the shelf do not change.
- `crates/*` must not depend on Tauri.
- English text is the key: every new text needs natural Chinese in `ui/src/lib/zh.ts`, and Rust sentences in `zh-app.ts`.
- Commits: `type(scope): summary` with a body saying why, tests in the same commit, ending with the `Co-Authored-By` line. Work on the branch `story-start`; do not push.
- After changing `crates/types`, run `pnpm types` and commit the bindings.

## Review Focus

1. A prologue of 200 characters among the front pages: it must stay ticked (Task 1).
2. Colour illustrations between left-out pages: they must appear in the first story chapter, not on a page nobody opens (Task 2).
3. Opening the publication details at the back while the book is half translated: this must not translate everything up to there (Task 2).
4. A new file with the next chapters, for a book whose last page was left out: the new chapters must count as new, not as "between known ones" (Task 2).
5. "Translate this page" without a working service, or stopped early: the page stays left out and the book can still be saved (Task 4).

---

### Task 1: Recognising pages that are not story

**Files:**
- Create: `crates/ingest/src/pages.rs`, `crates/ingest/examples/pages.rs`
- Modify: `crates/types/src/enums.rs`, `crates/ingest/src/lib.rs`, `crates/ingest/src/book.rs`
- Test: `crates/ingest/tests/books.rs`

**Interfaces:**
- Produces: `iveq_types::LeftOut { TitlePage = "title_page", Contents = "contents", Copyright = "copyright", Credits = "credits", Author = "author", Chosen = "chosen" }` (`text_enum!`; `Chosen` means a person unticked it, and the rules never return it); `Chapter.left_out: Option<LeftOut>`; `pages::mark(chapters: &mut [Chapter], title: &str, creators: &[String], labels: &BTreeMap<String, String>)`, where `labels` maps a page's path to its first line in the contents and `chapters[0]` is ignored.

- [ ] **Step 1: Write failing tests** in `books.rs`. `kinds(pages)` builds an EPUB with the title 雨の本 and the creator 橘 公司 (extend the `epub` helper with a creator) and returns `left_out` for each chapter after ch00. A story page of 40 sentences is appended unless stated.

| Test | Page (paragraphs separated by `/`) | Expected |
|---|---|---|
| `front_pages_are_recognised` | `雨の本 / 橘 公司 / 富士見ファンタジア文庫` | `TitlePage` |
| | `本作品の全部または一部を無断で複製、転載、配信することを禁止します。` | `Copyright` |
| | `口絵・本文イラスト つなこ` | `Credits` |
| | `ＣＯＮＴＥＮＴＳ / 序章 / 第一章` | `Contents` |
| | `Guide / 表紙 / 目次 / 扉 / 本文` | `Contents` |
| | `制作信息 / 作者：伏见つかさ / 译者：周庭旭 / 仅供学习交流。` | `Credits` |
| | `作者：伏见つかさ / 插画：かんざきひろ` | `Credits` |
| | `발행 2015년 / 무단 전재와 무단 복제를 금합니다.` | `Copyright` |
| `back_pages_are_recognised` | `電撃文庫 / 発行 2015年12月1日`, listed in the contents as 奥付 | `Copyright` |
| | `橘 公 司 / 先日ついにソロ居酒屋を強行しました。` | `Author` |
| | `作者介绍 / 1981年出生。` | `Author` |
| `story_is_never_left_out` | `無限の蒼穹に浮かぶ巨大な石と鉄の城。それがこの世界の全てだ。` | `None` |
| | `「無断転載は著作権法で禁止です」 / と彼は言った。` | `None` |
| | `第一話 / ひたぎクラブ` | `None` |
| | `あとがき / 橘 公司です。著作権法の話を少し。` | `None` |
| | `简介 / 我的女王妹妹居然是妹控？` | `None` |
| | the copyright sentence above, then 1,500 characters of story | `None` |
| `a_file_of_nothing_but_such_pages_is_kept` | only the title and copyright pages, no story | all `None` |

Also `text_files_are_marked_too`: `import_html` with the headings 制作信息, 第1章 and 奥付 gives `Credits`, `None`, `Copyright`.

- [ ] **Step 2:** `cargo test -p iveq-ingest --test books` fails to compile: no `left_out`.

- [ ] **Step 3: Implement `pages::mark`.** Compare squeezed text: no white space, lower case, full-width ASCII made half-width. A page's names are its first line and its label. In this order, the first match decides:
  1. Over 1,500 characters, or a line starting with `「`, `『` or `“`: `None`.
  2. A name equal to one of あとがき 後書き まえがき 後記 后记 前言 序 序言 序章 プロローグ 楔子 解説 あらすじ 简介 簡介 内容简介 內容簡介 후기 작가의말 줄거리 프롤로그: `None`.
  3. A name equal to one of these. `Contents`: 目次 目录 目錄 contents tableofcontents 차례 목차. `Copyright`: 奥付 初出 初出一覧 版权信息 版權信息 版权页 版權頁 版权声明 版權聲明 copyright colophon 판권. `Credits`: 制作信息 製作信息 转载信息 轉載信息 录入信息 錄入信息. `Author`: 作者介绍 作者介紹 作者简介 作者簡介 著者紹介 著者略歴 著者プロフィール 저자소개 작가소개.
  4. Containing 無断複製, 無断複写, 無断転載, 無断で複製, 無断で複写, 著作権法, サムネイルなどのイメージ画像, `isbn` followed by a digit, allrightsreserved, 版权所有, 版權所有, 未经许可, 未經許可, 未经授权, 未經授權, 저작권법, 무단전재 or 무단복제: `Copyright`.
  5. If no line ends in `。！？!?…`: a line equal to a contents name gives `Contents`; up to 120 characters with a creator's name, or the whole book title of 4 or more characters, `TitlePage`; two or more lines that start with a role (作者 原作 著者 插画 插畫 插图 插圖 译者 譯者 翻译 翻譯 图源 圖源 扫图 掃圖 录入 錄入 校对 校對 修图 制作 製作 イラスト 装丁 装幀 編集 지은이 옮긴이 일러스트) and a colon, `Credits`; up to 60 characters, no label, and イラスト, デザイン, 装丁, 装幀, illustration or design in it, `Credits`.
  6. Up to 400 characters with a first line equal to a creator's name: `Author`.

  `import_epub` calls it with `dc:creator` from the package file (`find_labels(&epub.opf, "creator", ..)`) and labels from `contents::nav_lines` or `ncx_lines`. `import_built` calls it again after it removes its own title page, so `mark` first clears earlier marks.

- [ ] **Step 4:** the same command passes, and so does `cargo test -p iveq-ingest`.

- [ ] **Step 5: Check real books.** `examples/pages.rs` takes folders and prints, for each EPUB: every page left out (reason, length, first 60 characters), then the pages under 400 characters that were kept. Run it on the Japanese and Chinese books in `~/Downloads` and `~/Documents/Books/LN`:

  `cargo run --release -p iveq-ingest --example pages -- FOLDER...`

  Read every line. No story, blurb, afterword or chapter title page may be left out. Fix the rule and add a test row for each mistake. Pages that are missed are acceptable; note how many.

- [ ] **Step 6: Commit** `feat(ingest): recognise pages that are not part of the story`.

### Task 2: Keeping left-out pages without translating them

**Files:**
- Create: `crates/store/migrations/project/0008_left_out.sql`
- Modify: `crates/store/src/lib.rs`, `crates/store/src/repo.rs`, `crates/pipeline/src/book.rs`, `crates/pipeline/src/bin/iveq-headless.rs`, `crates/app/src/reader.rs`, `crates/app/src/reading.rs`, `crates/app/src/adding.rs`, `crates/types/src/dto.rs`
- Test: `crates/store/tests/schema.rs`, `crates/pipeline/tests/engine.rs`, `crates/app/tests/app.rs`

**Interfaces:**
- Consumes: `LeftOut`, `Chapter.left_out` (Task 1).
- Produces: column `chapters.left_out TEXT` (NULL, or a `LeftOut` value, with a CHECK); `repo::NewChapter.left_out: Option<LeftOut>`; `ChapterNode.left_out: Option<LeftOut>`; `ReaderChapter.left_out: Option<LeftOut>`; `repo::every_paragraph(db) -> Result<Vec<ParagraphRow>>`, which includes left-out pages; `ParagraphPlace.left_out: bool`. `save_new` keeps its signature: an `excluded` chapter is stored with `chapter.left_out.unwrap_or(LeftOut::Chosen)`, any other with `None`.

- [ ] **Step 1: Write failing tests.**
  - `schema.rs`: `schema_accepts_every_enum_value` also covers `chapters.left_out`.
  - `engine.rs`, `left_out_pages_are_never_sent`: a book of four chapters, saved with `excluded` 1 and 4 and `pause_after_first_chapter = true`. The run pauses with `QuestionsAfterChapterOne` after ch02 and then finishes. No request to the mock contains text of ch01 or ch04, `progress` counts only ch02 and ch03, `blockers(AcceptAsReader)` is empty, and the pages of ch01 and ch04 in a book exported without layout changes equal the originals, byte for byte.
  - `engine.rs`, `reading_a_left_out_page_translates_nothing_more`: with 8 chapters, 1 and 8 left out, `translate_through` is 4 at the start (ch02 and two more). `read_to(tx, "ch08", false)` and `read_to(tx, "ch08", true)` return `false` and do not change it.
  - `app.rs`: change `excluded_chapters_stay_in_the_original_language` to expect 4 chapters with `leftOut` `"chosen"`, null, `"chosen"`, null; `reader_chapter` for ch01 gives its source text; `cost_estimate` is lower than for the same book with nothing excluded.
  - `app.rs`, `new_chapters_follow_a_left_out_last_page`: a book from an HTML file with chapters 1, 2 and 奥付, the last left out. Picking a file with chapters 1, 2, 3 and 奥付 gives the states `same, same, new, new`, and `lastChapter` is chapter 2.
  - `app.rs`, `pictures_between_front_pages_open_the_story`: an EPUB with the pages title (left out), picture only, copyright (left out), picture only, story. `chapter_pictures` for the story gives both pictures with `after` null, in order, and for the left-out pages none.

- [ ] **Step 2:** `cargo test --workspace --no-run`, then at the same time `cargo test -p iveq-store --test schema`, `cargo test -p iveq-pipeline --test engine left_out` and `cargo test -p iveq-app --test app`. The new tests fail (at first to compile).

- [ ] **Step 3: Implement.**
  - `chapters_to_translate` and `all_paragraphs` pass over left-out chapters. This covers dividing, translating, blockers, titles, cost and export.
  - `translate_through`: the place is at least the first chapter that is not left out, and only such chapters count as ahead or last. `read_to` returns `false` for a left-out chapter.
  - `chapter_tree` and `reader_chapter` include left-out chapters with their reason.
  - `adding.rs` compares with `every_paragraph`, without the left-out chapters after the last translated one; that one is also `last_chapter`.
  - `reading.rs`, `place`: pages with only a picture ignore left-out chapters. `first` is the first chapter that is not left out, and `last` is only set by such chapters. Pictures on a page with text stay there.
  - `iveq-headless` passes the marked chapters as `excluded` and prints how many it left out.

- [ ] **Step 4:** `pnpm types`, then `cargo test --workspace`, `pnpm build` and `pnpm test` pass.

- [ ] **Step 5: Commit** `feat(store): keep the text of pages that are left out`.

### Task 3: Ticks and reasons when adding

**Files:**
- Create: `ui/src/parts/ChapterTicks.tsx`, `ui/src/lib/leftOut.ts`
- Modify: `crates/types/src/dto.rs`, `crates/app/src/books.rs`, `crates/app/src/adding.rs`, `ui/src/screens/Import.tsx`, `ui/src/parts/AddChapters.tsx`, `ui/src/lib/zh.ts`, `ui/src/style.css`
- Test: `crates/app/tests/app.rs`

**Interfaces:**
- Consumes: `Chapter.left_out` (Task 1).
- Produces: `DetectedChapter { title, opening: String, paragraphs, characters, left_out: Option<LeftOut> }` (the unused `include` goes); `AddedChapter` with the same `opening` and `left_out`; `LEFT_OUT: Record<LeftOut, Key>` in `leftOut.ts`; `<ChapterTicks items skip toggle />`, where an item is `{ key: number, title: string | null, opening: string, characters: number, leftOut: LeftOut | null }`.

- [ ] **Step 1: Write failing tests** in `app.rs`: `the_import_list_says_what_is_not_story`. An HTML file with 制作信息, 第1章 and 奥付 gives `leftOut` `"credits"`, null, `"copyright"`. A page without a heading has a null `title` and an `opening` of at most 60 characters, cut from its first lines joined by spaces. `chapters_pick` gives the same fields.
- [ ] **Step 2:** `cargo test -p iveq-app --test app import_list` fails.
- [ ] **Step 3: Implement the Rust side**, then `pnpm types`. The test passes.
- [ ] **Step 4: Implement the lists.** Both screens use `ChapterTicks` and start with `skip` holding the items that have a reason. A row shows `title || opening || tr("Untitled section")`, and the reason before the character count. Texts:

| English | Chinese |
|---|---|
| `Title page` / `Contents` / `Copyright` / `Credits` / `About the author` | 扉页 / 目录 / 版权信息 / 制作信息 / 作者介绍 |
| `Left out` (for `chosen`) | 保留原文 |
| `Untick anything you don't need, such as adverts. It stays in the original language, and you can still translate it later.` (replaces today's hint in Import) | 不需要翻译的部分（例如广告）可以取消勾选，这些部分会保留原文，之后仍可翻译。 |
| `iveq has unticked pages that are not part of the story.` (only if there are any) | 不属于正文的页面已自动取消勾选。 |

- [ ] **Step 5:** `pnpm build` and `pnpm test` pass.
- [ ] **Step 6: Commit** `feat(ui): untick pages that are not part of the story`.

### Task 4: Reading and translating a left-out page

**Files:**
- Create: `ui/src/parts/LeftOutPage.tsx`
- Modify: `crates/store/src/repo.rs`, `crates/pipeline/src/engine.rs`, `crates/app/src/editor.rs`, `crates/app/src/lib.rs`, `ui/src/ipc/commands.ts`, `ui/src/screens/Book.tsx`, `ui/src/editor/Workspace.tsx`, `ui/src/editor/logic.ts`, `ui/src/lib/zh.ts`
- Test: `crates/pipeline/tests/engine.rs`, `crates/app/tests/app.rs`, `ui/src/editor/logic.test.ts`

**Interfaces:**
- Consumes: `left_out` on `ChapterNode` and `ReaderChapter` (Task 2), `LEFT_OUT` (Task 3).
- Produces: `repo::take_in(tx, chapter: &str) -> Result<Option<LeftOut>>` (clears the reason and returns it; sets `extract_state` to `'skipped'` unless it was `Chosen`); `repo::leave_out(tx, chapter: &str, why: LeftOut) -> Result<()>` (deletes the chapter's chunks and restores the reason and `extract_state = 'pending'`); `Engine::translate_page(&self, chapter: &str) -> Result<Result<(), Outcome>, StoreError>`; command `page_translate { chapterId }`.

- [ ] **Step 1: Write failing tests.**
  - `engine.rs`, `a_left_out_page_is_translated_on_request`: afterwards all its paragraphs have a translation, `left_out` is null, no extractor request was sent, and a later run still pauses for names after the first story chapter.
  - `engine.rs`, `a_page_that_cannot_be_translated_stays_left_out`: with a mock that answers `KeyInvalid`, and with a cancelled token, the reason is back, the chapter has no chunks, and `blockers` is empty.
  - `app.rs`, `translating_a_page_needs_a_service`: `page_translate` without a service fails and the page stays left out. For a chapter that is not left out it fails with `InvalidInput`.
  - `logic.test.ts`: `summary` of a left-out chapter is `left out`, and the filter `unapproved` does not match it.
- [ ] **Step 2:** run them; they fail.
- [ ] **Step 3: Implement the Rust side.** `translate_page` takes the page in, divides it like `divide`, then for each chunk calls `translate::chunk` and, if there is a critic and the text passed, `review::chunk`. If it stops before any paragraph has a translation, it calls `leave_out`. `page_translate` gets its engine from `retry_engine`, so it works during a run, one at a time.
- [ ] **Step 4: Implement the page.** `LeftOutPage` loads `reader_chapter` and `chapter_pictures` and shows a note, the button, the source text with its language, and the buttons for the previous and next chapter. Book and Workspace show it instead of the chapter when `leftOut` is set. The list of chapters says "left out", and names an untitled page by its reason, except for `chosen`. After translating, invalidate all queries. Texts:

| English | Chinese |
|---|---|
| `This page was left in the original language.` | 这一页保留了原文，没有翻译。 |
| `Translate this page` | 翻译这一页 |
| `left out` | 保留原文 |

- [ ] **Step 5:** `cargo test --workspace`, `pnpm build` and `pnpm test` pass.
- [ ] **Step 6: Commit** `feat(app): translate a page that was left out`.

### Task 5: The whole way, and the documents

**Files:**
- Create: `e2e/pages.mjs` (port `+ 130`)
- Modify: `docs/design.md`, `CHANGELOG.md`, `README.md`, `README.zh-CN.md`

- [ ] **Step 1: Write the journey.** `novel.html` with 制作信息, 第1章, 第2章 and 奥付. Add the book: two boxes are unticked with their reasons (screenshot `import`). Start: the first chapter that appears is 第1章. Finish, open 奥付 in Reader view: the original is shown (screenshot `left-out`). Press "Translate this page": the translation appears. Open 制作信息 in Editor view: the button is there. Save as EPUB without a warning about missing parts.
- [ ] **Step 2:** `pnpm test:e2e` passes, including `interface` (no English left in the Chinese interface). Look at both screenshots.
- [ ] **Step 3: Documents.**
  - `design.md`: a section 3.22 "Pages that are not part of the story" with the rules, the measurements from the spec and the result of Task 1, Step 5; `left_out` in 2.2; one line each in 3.15 and in "Import preview" of 4.1.
  - `CHANGELOG.md`: an "Unreleased" entry saying what is left out, how to get it back, that books on the shelf do not change, and that older versions of iveq cannot open a book once this version has.
  - Both READMEs, under reading: `Starts with the story: title pages, copyright notices and credits are left out unless you want them.` / `直接从正文开始：扉页、版权信息和制作信息默认不翻译，需要时可以再译。`
- [ ] **Step 4: Run what CI runs**, independent parts at the same time: `cargo fmt --check`; `cargo clippy --workspace --all-targets -- -D warnings` and then `cargo test --workspace`; `pnpm build && pnpm test`; `scripts/epubcheck.sh`; `pnpm types && git diff --exit-code -- ui/src/bindings`.
- [ ] **Step 5: Commit** the journey as `test(ui): follow a book from its front pages to the story`, and the documents as `docs(docs): describe pages that are left out`.

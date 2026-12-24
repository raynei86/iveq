# Starting where the story starts

Status: approach and design approved on 2026-12-24.

## Why

Novels open with a title page, a copyright notice, credits and a contents page. iveq translates and checks each as a chapter of its own. In one real book, four such pages with about 440 characters took 4 minutes and 35,000 output tokens before the prologue began, because the model thinks about each request. The copyright page also counted as the first chapter, so iveq would not have stopped to ask about names after the real one.

Over a whole novel these pages are a small part of the tokens. The gain is mostly a faster start.

## Goals

- Translation begins with the story, without the person having to do anything.
- No story is lost: when in doubt, a page is translated.
- A page that was left out can still be read, and translated later.

Not included: changing books already on the shelf, asking a model to sort pages, translating title and contents pages last.

## Approaches

1. **Rules about a page's name and wording, when the book is added (chosen).** Instant, free, and works before a service is set up. Unusual pages are missed, which costs a minute each.
2. Asking the model to sort the pages. Handles unusual pages, but adds a request to a model that may be slow, and there may be no service yet when a book is added.
3. The start marker in the file. Of 28 real books, 10 have one, and it always points to a page without text, usually before the copyright notice.
4. The first long page. Drops short prologues: some have only 200 to 450 characters.

## What people see

- **Adding a book:** pages that are not part of the story are unticked, with the reason beside them: title page, contents, copyright, credits, about the author. A page without a title shows its first words. The person can tick or untick anything.
- **What counts:** the same pages at the end of a book, such as 奥付 and author bios, are unticked too. Blurbs, afterwords and chapter title pages stay ticked.
- **In the book:** a page that was left out stays in the list of chapters, marked "left out", and opens in the original language with a "Translate this page" button. Reader and Editor view both have it.
- **In the saved book** it stays in the original language, as unticked chapters do today. The e-reader's own contents menu is still translated.
- **Names** are asked about after the first chapter that is translated.
- **Adding chapters** to a book unticks such pages in the new file. There, unticked means not added, as today.

## Rules that matter

- A page over 1,500 characters, with a chapter heading, or with a line of dialogue, is never unticked. The exception is a page that opens with a name such as 目次 or 初出一覧, where quotation marks hold titles.
- If every page of a file matches, none is unticked.
- Opening a page that was left out never makes iveq translate up to it, also not after it has been translated.
- If "Translate this page" fails or is stopped before the whole page is translated, the page stays left out, and trying again goes on from there. It never stops the book from being saved.
- The button appears once the translation of the book has begun.
- Translating a page that iveq recognised does not count as the first chapter and adds nothing to the story so far.
- Colour illustrations between these pages appear at the start of the first story chapter, so that nobody misses them.

## How

- The rules live in `crates/ingest`, next to the import, and run once per file.
- A book's file keeps the text of a page that was left out and the reason (new column, so older versions of iveq cannot open the book). Today that text is dropped. Books added earlier do not change.

## Testing

- Automatic: each rule and each exception, with pages modelled on real ones; a journey from adding a book to translating a page that was left out.
- By hand: a list of what the rules untick in the real Japanese and Chinese books on the maintainer's computer. No page of story may be on it.

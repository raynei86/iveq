# Changelog

## Unreleased

iveq now starts with the story.

- **Title pages, contents, copyright notices, credits and author bios are no longer translated** unless you want them. When you add a book they are unticked, with the reason beside them, and you can change that. If iveq is not sure, it translates the page.
- A page that was left out stays in the list of chapters and opens in the original language. **Translate this page** translates it after all.
- iveq asks about names after the first chapter of the story, not after a copyright page.
- Chapters without a title show their first words when you add a book.
- Books that are already on your shelf do not change. After this version has opened a book, older versions of iveq can no longer open it.

## 0.9.3 - 2026-12-24

iveq can now update itself. People on 0.9.2 or older download this version by hand, once.

- **Update and restart.** When there is a newer version, one button downloads it, checks that it is signed by iveq, installs it and starts it. It does not start while a book is being translated. On Linux, `.deb` and `.rpm` ask for your password.
- iveq no longer asks which pronoun to use for “I”. In a first-person story, the narrator's word for themselves could end up in the glossary as a character. A glossary that already has such an entry keeps it until you remove it.

## 0.9.2 - 2026-12-24

Use your OpenCode Go subscription, and clearer messages about OpenCode.

- **OpenCode Go** is a service of its own in the settings, for people who have this subscription. OpenCode made it for coding agents, so ask them first if you are not sure that translating books is fine.
- When OpenCode refuses because your balance is empty, iveq says so, and that this balance is separate from a Go subscription. The settings say it before you enter a key.

## 0.9.1 - 2026-12-24

iveq for Linux, and an experimental version for Mac.

- **Linux:** an `.rpm` for Fedora and openSUSE, a `.deb` for Debian and Ubuntu, and an `.AppImage` for other systems, all for x86-64.
- **Mac, experimental:** a `.dmg` for Macs with Apple silicon and macOS 13 or later. **It is much less tested than the Windows and Linux versions**: an automatic check starts it, but nobody has used it for a whole book yet. It is not signed, so macOS blocks the first start; the [README](README.md#install) says how to open it.

### Known limits

- On a Mac, dropping files, "Open with", full screen, saved API keys and models on your computer are untested.
- There is no download for Macs with an Intel processor.

## 0.9.0 - 2026-12-23

A better shelf and a better Reader.

**Your books**

- **Covers.** Books that have a cover show it on the shelf.
- **Rename, search and sort.** Each book has a menu to rename or delete it. With more books there is a search field, and you can choose the order.
- **Progress on the shelf.** A book says how far its translation is, or why it stopped.
- **Read one book while another is translated.** iveq still translates one book at a time, but you can now read and edit the others meanwhile.
- **Drop a file on the window** to add it, or choose "Open with" and iveq in your file manager. iveq does not become the default app for your books.

**Reader**

- **Search, bookmarks, full screen and keys.** You can search the book, bookmark passages, hide the chapters, fill the screen and turn pages with the keyboard.

**Everywhere**

- **The whole book now means the whole book.** "Translate the whole book without waiting for me" no longer stops after the first chapter to ask about names. Some names may then be wrong, and correcting them later can cost extra. iveq says so before you start, and the finished book points to the questions that are still open.
- **Help,** with answers to common questions, the keys, and a way to report a problem. An error log on your computer notes what failed, without titles, text or keys. iveq sends nothing by itself.
- **The Chinese interface was rewritten** where it sounded translated.
- The Editor's buttons fit on one line; the rest is under "More".
- iveq says where it saved a copy of a book.
- You can remove a saved API key.
- The window opens where you left it, in the same size.
- Fixed: a damaged EPUB showed a technical message.

### Known limits

- Full screen, dropping files, "Open with" and the window's place were tested on Linux, not yet on Windows.
- Names that a whole-book translation did not ask about are only as good as the model's guess.

## 0.8.3 - 2026-12-23

Easier long translations, and footnotes where you read.

- **Approve a part where you finish reading it.** In the Editor view, the "Approve" button is now also at the end of each part.
- **Footnotes in the Reader view.** Press a number to read the note below the passage. Readings above words in Chinese translations are shown too. Before, both appeared only in the saved book.
- **Wait for cheaper hours.** DeepSeek charges double during working hours in China. iveq can now wait until they are over, which can halve what a book costs. You can choose this when you start a book, or while it is being translated in those hours.
- **Long translations look after themselves.** While it translates, iveq keeps your computer from falling asleep; the screen can still turn off. If you are doing something else, a notification says when the translation is finished or needs you. Closing the window in the middle of a run asks first.
- **iveq tells you about new versions.** "Your books" shows when there is one, with a link to it. For this, iveq asks GitHub for the latest version when it starts and once a day. Nothing about you or your books is sent.

### Known limits

- Staying awake, notifications and the question before closing were tested on Linux, not yet on Windows. Some Linux desktops may fall asleep anyway.
- iveq does not know Chinese public holidays, when DeepSeek is cheaper all day. It waits on those days too.

## 0.8.2 - 2026-12-23

Safer books, and a few words translated again.

- **Translate just a few words again.** In the Editor view, mark the words you don't like and choose "Translate again" (or press T). Only those words change. Without a marking it is the whole passage, and marking across several passages does them all. You can say what should change, and you see the new text next to the old one before you use it.
- **Missing and damaged books say so.** They used to look like books you had just added. You can now bring one back from a copy you saved, or from the backup iveq makes before an update, if there is one.
- **iveq opens only once.** Starting it again brings its window to the front. Before, a second copy could translate the same book at the same time, and you could pay twice.
- **Footnotes are easier to add.** The button in the Editor view is now called "Add footnote", and it is also there while you edit the text. You can mark the words before or after you press it. In the saved book they are EPUB 3 footnotes, as before.
- Fixed: marking words with the mouse could mark the wrong ones, because the page moved. Double-clicking a word for a footnote opened the text field instead.
- Fixed: deleting a book could leave a backup of it on your computer. Backups left over from books you deleted earlier are removed the first time you start this version.
- Fixed: Page Down, Space and the arrow keys did nothing in the Reader view until you clicked into the text.
- After several "It sounds stiff" notes, iveq no longer offers to make the remaining chapters more relaxed. In our test, such an instruction hardly changed the text. The passage itself is still translated again.

### Known limits

- Translating a few words again was tested with a stand-in for the AI service, not yet with a real model.
- A backup is as old as the last update that changed how books are stored. To be safe, use "Save a copy" in the Reader view now and then.
- Opening only once was tested on Linux, not yet on Windows.
- Chinese novels cannot be translated into Chinese.
- The Windows installer is not signed, so Windows may warn about an unknown publisher.

## 0.8.1 - 2026-12-23

Continue a series in Chinese.

- **Continue a series in Chinese.** For a book translated into Simplified Chinese, you can now add the earlier volumes in Simplified Chinese. iveq uses their names, voice and story, as it already did in English.
- Fixed: when continuing a series, a surname or given name alone was matched to the full name, which could then appear everywhere. Names you have already approved stay as they are: check them in the glossary.

### Known limits

- With Chinese volumes, iveq can still miss forms of address and invented words, or match one to the wrong word. This was tried on one novel. You see every name before it is used.
- If only a surname appears in the new book and its reading is not known, the full name may still be suggested.
- Earlier volumes must be in the language you translate into. Traditional Chinese is not accepted.
- Chinese novels cannot be translated into Chinese.
- The Windows installer is not signed, so Windows may warn about an unknown publisher.

## 0.8.0 - 2026-12-23

Books that look made in their new language.

- **Saved books are set properly.** Paragraphs are indented as in English or Chinese books, section numbers and chapter titles are real headings, stressed words are in italics in English, and scene breaks are clean.
- **Complete contents.** Chapters and sections that the original contents left out are added.
- **Consistent punctuation.** English books get curly quotes, one kind of ellipsis and unspaced dashes. For Chinese books you choose 「」 or “” when you save.
- **Second readings in Chinese books.** Where a Japanese novel prints another meaning above a word, such as a game term, the Chinese book does too. You can change or remove them in the Editor view.
- **Translator's notes.** In the Editor view, mark words and add a note for readers. The AI can draft one, but only when you ask, and only you save it. The book shows a number that opens the note, and lists all notes at the end.
- **Always EPUB 3,** also for older books, with cleaner information about the book and a label on every picture.
- Books that you have already translated benefit too: just save them again.
- The choice of tone is gone. Models take the tone from the text, whatever they are told.
- Fixed: after you corrected a line in "Find in the book", the keyboard sometimes jumped back to the search field.
- Fixed: some books made with older tools could not be saved, or had text in the wrong place, because of an invisible mark at the start of their files. Add such a book again.

### Known limits

- Second readings are chosen by the model. In a test on two Japanese novels a few were wrong or not needed. They need a reading in katakana, Latin letters or kanji; other readings are taken for plain pronunciation.
- iveq's own Reader view does not show readings and translator's notes, only the saved book does.
- Pop-up notes depend on the reading app. Elsewhere the number leads to the page of notes and back.
- Files that are missing from the original book stay missing.
- Chinese novels cannot be translated into Chinese, and earlier volumes of a series can only be added in English.
- The Windows installer is not signed, so Windows may warn about an unknown publisher.

## 0.7.0 - 2026-12-23

Steadier names, and quicker editing.

- **The parts of a chapter beside the text.** The Editor view now lists the parts of the open chapter with their status, and a click takes you there. Chapters are in a menu above the list.
- **Wrong and misspelled names are noticed,** also for characters who have only just appeared and are not in the glossary yet.
- **One title, one translation.** A chapter title now reads the same on cover pages, in the contents and above the chapter. iveq asks you about titles that appear on several pages.
- **Quotation marks and indents stay consistent,** also for silent lines such as 「………」.
- Parts whose check gave no usable answer are checked again the next time the translation runs.
- Fixed: "Next problem" said there were no others while some remained further up in the chapter, and passed over parts with an outdated glossary term.
- Fixed: a few remarks appeared beside the wrong passage, or ended by saying that nothing was wrong.

### Known limits

- Text that is already translated stays as it is. To use the new checks there, have the part translated again.
- The new checks were tested with DeepSeek, on a Japanese novel translated into English and Chinese. They miss some mistakes, for example when a name also appears correctly in the same paragraph.
- Chinese novels cannot be translated into Chinese, and earlier volumes of a series can only be added in English.
- The Windows installer is not signed, so Windows may warn about an unknown publisher.

## 0.6.0 - 2026-12-23

Chinese, and answers about the text.

- **Translate into Simplified Chinese**, from Japanese and Korean. You choose the language when you add a book.
- **iveq itself in Simplified Chinese.** It follows your computer's language, and the shelf has a link to change it. Summaries and remarks are shown in that language too.
- **Fewer wrong "you"s.** Japanese often does not say who a sentence is about, and the translation then said "you" about someone who was not there. iveq now looks further back in the scene, and its check catches most of these mistakes.
- **Ask AI about a passage** in the Editor view: why a word was chosen, what the original says, or for other wordings. Answers are kept with the book.
- **Find a line everywhere in the book,** compare its translations side by side and correct them there. Passages point out lines that appear elsewhere.
- **Bookmark passages** to come back to.
- Mark words in the text to add them to the glossary.
- Suggestions and earlier versions show which words would change.
- Fixed: about one check in ten was thrown away and paid for twice with DeepSeek.

### Known limits

- Text that is already translated stays as it is. To correct a wrong "you" there, have the passage translated again.
- The better handling of "you" was measured with DeepSeek, from Japanese into English. In the Editor view, iveq points out such mistakes but does not fix them by itself.
- Chinese novels cannot be translated into Chinese, and earlier volumes of a series can only be added in English.
- The Windows installer is not signed, so Windows may warn about an unknown publisher.

## 0.5.0 - 2026-12-23

Reading along, and books that grow.

- **Translate as you read.** iveq now stays two chapters ahead of you instead of translating the whole novel at once. You can still choose the whole book.
- **Add new chapters to a book you already have.** Your translations, corrections, glossary and place stay. If the file has the whole novel again, only the new chapters at the end are added, and changed chapters are shown side by side.
- **Pick up where you stopped.** Books open at the passage you were reading, and the shelf has a "Continue reading" button.
- **Illustrations** appear in the Reader view, also in books you imported before.
- **Make the text comfortable.** Choose size, font, width, and light, dark or sepia colours.
- The toolbar, with the Glossary button, stays in sight while you scroll.
- Fixed: in the Editor view, text could disappear after clicking another part.
- Fixed: a book opened again from the shelf showed errors.

### Known limits

- Adding chapters and staying ahead of the reader were tested with a stand-in for the AI service and small sample books, not yet with a real model.
- Chapters can only be added at the end of a book.
- Small images and SVG drawings are not shown in the Reader view. They stay in the saved EPUB.
- The Windows installer is not signed, so Windows may warn about an unknown publisher.

## 0.4.0 - 2026-12-22

Continue a series.

- **Pick up where an official or fan translation stopped.** Add the earlier volumes in English, and iveq uses the same names and a similar voice, and knows the story so far. The originals of those volumes are not needed.
- Check the names before anything is translated. Doubtful ones come first, and if a name was translated in several ways, you choose.
- Read and correct the story so far.

### Known limits

- Matching names was tested on two Japanese novels, both also used to improve it. Chinese, Korean and local models have not been tried, so please check the list of names.
- The Windows installer is not signed, so Windows may warn about an unknown publisher.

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

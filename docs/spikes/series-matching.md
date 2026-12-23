# Matching names to earlier volumes (2026-12-22)

**Question:** can a new volume use the names of a published or fan translation when only its English is at hand?

**Setup:** DeepSeek (`deepseek-flash`). The first half of a novel in English stood in for the earlier volume, the second half in Japanese for the new one. The answer key was written before the first run. In the "invented" version most English names were replaced, because the model may know these books. That version counts. Limits set beforehand: at least 90% right, at most 2% wrong. Each figure covers three matching runs.

| Book and version | Right | Wrong | Missed or not listed |
|---|---|---|---|
| *Sword Art Online* 1 (fan translation), invented, first try | 71 of 87 | 4 | 12 |
| the same, final method | 87 of 87 | 0 | 0 |
| *Botchan*, real names, final method | 43 of 45 | 2 | 0 |
| *Botchan*, invented, final method | 41 of 45 | 1 | 3 |

The last row is just over the limit for wrong names (2.2%). It was accepted: all three wrong answers for *Botchan* are "Tokyo kid" for 江戸っ子, where the key only allowed "Yedo kid" and the translator uses both.

## What made the difference

- **Thinking on** for the comparison. Without it, nicknames were often given for real names.
- **One entry for every name,** with real names, nicknames and abbreviations apart.
- **Searching both ways.** A scan of the original skips short words such as 軍 and コル. The model also guesses how each English name was written, and code keeps the guesses that are in the text.
- **Code for what code can do:** misspellings in the English (1 "Aincard" against 20 "Aincrad"), and names in Latin letters.
- **Asking for forms of address.** Without that, "Master Darling" and "Yedo kid" were not collected.

## Limits

- Both books shaped the instructions, so these figures are optimistic. A pair of books not used for tuning has to confirm them before release.
- "Sure" was sometimes wrong, so it only sorts the list and approves nothing.
- Series patterns can still be confused: "Month of the Ash Tree" was offered for a cypress month in one of three runs.
- Not tested: Chinese and Korean, local models, volumes that disagree with each other, and three additions made when this was built (the recap in the same request as the names, the list of alternative translations, and the voice sample).

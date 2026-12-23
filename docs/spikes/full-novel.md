# A full novel, into English and into Chinese

December 23, 2026. The first half of a Japanese novel with much wordplay: 293,000 characters, 7,382 paragraphs, 252 chunks, all stages on `deepseek-flash`, critic with thinking. A published Chinese translation was used for comparison only.

| | Into English | Into Simplified Chinese |
|---|---|---|
| Time | 1 h 51 min | 1 h 4 min |
| Cost | $2.79 (peak hours) | $1.22 (off-peak) |
| Chunks that failed | 1 (author page, passed on the next try) | 0 |
| Reviews lost to replies naming a field twice | 25 (before the fix) | 0 |
| Major remarks left at the end | 11 | 14 |

In the passages compared side by side (34 and 26), the meaning nearly always matched.

## What the critic did not notice

| | English | Chinese |
|---|---|---|
| A character under a wrong name | 4 paragraphs ("Onizuka" for Hachikuji) | 0 |
| Misspelled names | 3 | 6 |
| Speech without quotation marks | 20 (18 in one scene) | 1 |
| Lines such as 「………」 left as they were | 179 | 179 |
| Indents kept only in part | 311 of 3,981 | 2,428 of 3,981 |
| One title in several translations | yes | yes |

The wrong name came from a chapter in which the character first appears, so the glossary did not have it yet.

## Checks tried on the finished texts

The checks in `names.rs` were run over both texts and over one other novel, chunk by chunk as in a real run.

- English: all 7 paragraphs above were found. There were 2 false alarms, "Japanese" and "Hokkaido", which are now excluded.
- Chinese: 5 found, no false alarms. In the sixth paragraph the name also appears correctly.
- The other novel: no false alarms.
- Learning the names takes at most 0.05 s per chunk.

## The same scenes again

The parts with those mistakes and the title pages were translated again with the checks in place, without the critic (25 and 24 chunks, $0.011 together). No wrong or misspelled name was left in them, all speech had its marks, every indent was kept in Chinese (67 of 67), and each title read the same everywhere. The wording a title gets first is not always the best one ("黑仪俱乐部" for "Hitagi Crab"), which is why the reader is asked.

## Remarks on the wrong paragraph

In 529 remarks from four books, 2 were attached to the wrong paragraph, both from one reply, and 2 to 4 ended by saying that nothing was wrong. The critic is now told to keep to one paragraph per remark, to leave out ids, and to drop what turns out to be acceptable. Code moves or drops what still slips through.

The old and new instructions were compared on 24 parts whose serious mistakes were known, and with `evals/dropped_objects.py`:

| | Old | New |
|---|---|---|
| Known serious mistakes found, English and Chinese | 22 of 25 | 23 of 25 |
| Wrong person found (64 lines) | 61 | 62 |
| Good text flagged (64 lines) | 0 | 0 |

The misplaced remarks did not come back with either wording in 3 tries, so only the code is known to help there.

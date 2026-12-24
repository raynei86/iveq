# Does the choice of tone matter?

December 23, 2026. The start screen offered three tones: Natural, Light and casual, Literary. Each only changed one line of the translator's instructions. Four Japanese passages (dry banter, a thriller scene, light fantasy, Akutagawa's "Mikan"; 4 to 27 paragraphs each) were translated into English with `deepseek-flash` and the app's real prompt. Five versions of the line were compared, four runs each: the three tones, no line, and "match the original". Cost: $0.41.

- **Wording:** another tone changed the text about as much as running the same tone again. Similarity by word was 0.59 to 0.70 between tones and 0.59 to 0.71 between runs of one tone.
- **The original decides:** Akutagawa came out at about 24 words per sentence and the others at about 14, whatever the tone.

A blind judge (`deepseek-flash` with thinking) saw 16 pairs per comparison, each in both orders. A pair counts only if both answers agree.

| Against no line | Recognized | Preferred | No line preferred |
|---|---|---|---|
| Light and casual | 14 of 16 | 2 | 7 |
| Literary | 2 of 16 | 6 | 5 |
| Natural | not asked | 3 | 8 |
| Match the original | not asked | 7 | 4 |

"Light and casual" showed only in a few more contractions and phrases such as "pull a stunt".

**Change:** the choice is gone. New books are told to match the original's own tone, which fits every book; "modern fiction" did not fit Akutagawa. Readers can still say that a passage is too stiff, and it is translated again. (Until 0.8.2, several such notes also led to an offer to relax the tone. It added one more line of the kind tested here, so it went too.)

## Limits

The new default was also run once on a few paragraphs each from Chinese and Korean, without problems ($0.004). It has not been tried into Chinese.

The preferences are weak evidence: samples are small, and the judge chose the text shown first in 82 of 128 cases. One model, short passages, English only. Stronger instructions or sample sentences were not tried.

# Testing the original outline

The first brief was a tentative outline, so doubtful choices are measured before the engine relies on them. Run on 2026-12-22 against DeepSeek, with public-domain fiction: Akutagawa's "Rashomon", Lu Xun's "Kong Yiji" and Hyun Jin-geon's "A Lucky Day". 78 paragraphs.

## Reply format: JSON kept

JSON and an XML-like form both returned all 78 paragraphs at every chunk size. A blind comparison by `deepseek-v4-pro`, in both orders, preferred JSON 17 times and XML 13 times, with 4 ties: no meaningful difference. JSON stays because providers can enforce it.

## Chunk size: kept

500, 1,500 and 5,000 characters per request scored about the same (14 to 16, and 18 to 14). Large requests are slightly cheaper but lose more when one fails, so the planned size stays.

## Critic: kept, with thinking on by default

28 errors were planted in 15 chunks: reversed meaning, dropped sentences, swapped speakers, changed facts.

- Planned prompt, `deepseek-flash`: 21 of 28 found, 1 flag on 56 other paragraphs, 1.7 s
- Planned prompt, `deepseek-v4-pro`: 19 of 28, 9 flags, 3.6 s
- Meaning-only prompt, `deepseek-flash`: 21 of 28, 3 flags, 1.2 s
- Meaning-only prompt, `deepseek-flash` with thinking: 26 of 28, 7 flags, 13.6 s

At least two of the three "false" flags on the meaning-only prompt were real errors in the test translation, so extra flags are not all noise. **Change:** the critic uses the meaning-only prompt with thinking on. It runs behind the translator, so the extra seconds matter little. The added cost was first estimated at $0.30 per novel; real runs showed about $0.80 (see `m2-live.md`).

## Also learned

- Fragments break alignment. When fixed-width text was wrongly split mid-sentence, models moved text between paragraph IDs. Correct paragraph detection in TXT files matters more than prompt wording.
- `deepseek-flash` sometimes answered in Chinese instead of English. The script check catches this.
- Markers are lost more often in long literary passages than in spike 2's short ones, so targeted retries are essential.

## Limits

Samples are small; differences of a few points mean nothing. These stories are famous, and models partly recite published translations of them, which inflates quality and explains some invented details. One provider and one judge model were used. The value of overlap and rolling summaries is not measured yet.

Repeat: `python3 evals/reply_format.py` and `python3 evals/critic.py`

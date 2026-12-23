# Who is meant when Japanese does not say (2026-12-23)

**Question:** Japanese leaves out objects, and translations then say "you" about people who are not there. What helps?

**Setup:** `deepseek-flash`, Japanese to English. 16 lines, each in two scenes: about somebody else, and said to that person. A prompt cannot win by always or never writing "you". Each figure is out of 32. Besides these, one real passage of about 25 paragraphs, in which a character alone in a room threatens someone absent.

## Translator

| Scene | Prompt | "you" by mistake | "you" missing |
|---|---|---|---|
| just before the line | old | 6 and 4 (two runs) | 1 and 1 |
| just before the line | with a rule | 5 | 2 |
| four lines further back, 2 paragraphs seen | old | 21 and 20 | 14 and 13 |
| four lines further back, 8 paragraphs seen | old | 7 | 4 |
| four lines further back, 8 paragraphs seen | with a rule | 4 | 4 |

- **Seeing more of the scene helps most.** The overlap is now 8 paragraphs instead of 2.
- **The rule alone does little.** The real passage stayed wrong 6 times out of 6. The rule stayed because it did no harm.
- **An example close to the real line** made it right 6 times out of 6, but "you" then went missing 13 times instead of 4. An example that shows both readings, and a field in which the model notes who is meant, did not help enough. None of these was kept.

## Critic

| | Wrong person found | Good text flagged |
|---|---|---|
| Old, scene in the same part | 22 | 0 |
| Old, scene in the part before | 4 | 4 |
| Final, scene in the same part | 30 | 1 |
| Final, scene in the part before | 31 | 0 |

The critic saw only its own part, without the story or the text before it. Now it gets both, and settles for each spoken line who is there to hear it. An automatic fix gets the same context.

In the real passage an earlier wording found the mistake in 2 of 12 tries, the final one in 15 of 15. A wording in between also rejected good fixes, because a threat sounds like direct speech even when nobody is there.

## Whole pipeline, real passage

Right in 0 of 5 runs before, and in 12 of 12 after; the critic and the automatic fix did it in 11 of those. The passage cost about $0.0077 instead of $0.0066, partly for the fix itself.

## Limits

- The real passage shaped the critic's wording, so 12 of 12 is optimistic.
- The other lines were written for this test and are short and clear.
- Not measured: Korean, Chinese output (its critic has the same instructions), and other models. Small local models are poor critics, so they gain less.
- With the critic off, or in the Editor view, nothing is fixed automatically.

Repeat: see `evals/dropped_objects.py`.

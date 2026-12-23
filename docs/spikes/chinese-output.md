# Simplified Chinese output, 2026-12-23

Two public-domain stories on `deepseek-flash`, off-peak, through `iveq-headless --into zh-Hans`.

- Japanese (羅生門), about 6,000 tokens: $0.021, 128 s, careful checking on
- Korean (운수 좋은 날), about 8,000 tokens: $0.068. It was stopped twice and finished with careful checking off for the last part.

Both finished with no failed passages, and EPUBCheck found nothing wrong.

## Measurements

- **Length**, in Chinese characters per source character, for paragraphs of 40 or more: Japanese 0.60 to 0.90 (median 0.68), Korean 0.63 to 1.07 (median 0.83). The limits are 0.4 and 1.5.
- **Translator output:** 0.59 and 0.71 tokens per estimated source token. The app assumes 0.75, measured on English, so the estimate stays as it is.
- **Critic output varies a lot:** 4.0 and 11.6, with an assumption of 6. A Korean book may cost more than the estimate. Two books are too few to change it.

## What this showed

- Names in kanji came out simplified, Korean names got their usual characters (金佥知), and the notes were in Chinese.
- **Names drift inside the first chapter,** because the glossary only exists after it. 개똥이 was written in more than one way. The same can happen in English.
- **One heading was "第一章" instead of "第1章".** The style rule is now stricter, which has not been tried on a real model yet.
- The critic found real but small mistakes, such as silver coins that became copper ones.

## Limits

One model, two short and well-known stories, which the model may have seen in Chinese. No native reader has judged them yet.

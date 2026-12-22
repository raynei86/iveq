# Real runs, 2026-12-22

Three public-domain stories on `deepseek-flash`, off-peak, with careful checking on.

- Japanese, 5,684 characters: $0.028, 98 s
- Chinese, about 2,600 characters: $0.011, 65 s
- Korean, about 5,000 characters: $0.025, 88 s

All finished with no failed passages, and EPUBCheck found nothing wrong.

## What this changed

- **Cost was underestimated.** Checking with thinking on uses far more output than planned: 5,700 tokens per request, not 2,000. A 225,000-character novel costs about $1.10 off-peak and twice that at peak, not $0.45. Of that, about $0.80 is the critic. The app's estimate now uses these measurements.
- **Names were romanized inconsistently** ("chŏn" and "jeon" in one story). The style rules now name one system per language.
- **Headings varied** ("Chapter 1." and "Chapter 2:"). The style rules now fix the form.
- **The glossary collected ordinary words** (pimple, station, rickshaw). The extractor prompt now excludes them.

A second Korean run through the app after these changes cost $0.031, inside the shown estimate of $0.017 to $0.066. It had no mixed romanization, consistent headings, and five questions, all about real names.

## Limits

Short, well-known stories, one provider and one model. OpenCode has not been tried with a real key.

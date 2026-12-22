# Models on this computer, 2026-12-22

The real llama.cpp engine (b13633, Vulkan) and Gemma 4 E2B ("Gemma 4 Mini"), run through iveq's own setup. The computer has 13 GB of memory and AMD built-in graphics (Renoir), no separate card. About 450 to 520 characters each from the public-domain stories in `m2-live.md`.

| | Time | Failed | Flagged as uncertain |
|---|---|---|---|
| Japanese, 479 characters | 56 s | 0 | 0 |
| Chinese, 494 characters | 64 s | 0 | 0 |
| Korean, 519 characters | 39 s | 0 | 0 |

- **Setup works.** Engine download and hardware check took 4 s, starting and trying the model 20 s. The model that iveq recommended is the one that was run.
- **Reply format:** every request was answered correctly.
- **Speed:** about 25 tokens per second. These runs scale to about 7 hours for a 225,000-character novel; iveq's estimate was 7.5. Real chapters carry longer prompts, so expect more.
- **Memory:** 3.6 GB was free before, at least 1.3 GB during the run.
- **Quality is only good enough to follow the story.** Two Korean sentences at the end of a passage were left out (what the money would buy). An old Seoul gate, Dongsomun, became "word-of-mouth". A tavern became a "hotel", and four coins paid became four coins earned.
- **The automatic check found none of this.** A model this small is not a useful critic of its own work, so "nothing uncertain" means little here.

## What this changed

The app now says plainly that the smallest model leaves things out and that not every mistake is caught. The warning for computers without a graphics card says "many hours" instead of "days".

## Not measured

The Small, Medium and Large models, their memory limits, separate graphics cards, and Windows and macOS.

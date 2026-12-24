# Self-updating Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** One button, "Update and restart", that downloads, checks and installs a new version on Windows, Linux (AppImage, `.deb`, `.rpm`) and Mac.

**Architecture:** `crates/app` owns the rules (refuse while busy, download, save and close, install, restart) and reaches the updater through two `Host` methods. `src-tauri` implements them with `tauri-plugin-updater`. CI signs packages on version tags, and a script writes `latest.json`.

**Tech Stack:** Rust, Tauri 2.13, `tauri-plugin-updater` 2.10, React, vitest, Playwright, GitHub Actions.

**Spec:** `docs/superpowers/specs/2026-12-24-self-updating-design.md`

## Global Constraints

- Nothing is downloaded until the button is pressed. The daily check against the GitHub API stays as it is.
- The page gets no new permissions: the updater is called from Rust only. `crates/*` do not depend on Tauri.
- Button text: "Update and restart", "What's new", "Skip this version". Every new text has a natural Chinese version (本地, not 本机).
- Pull requests and builds from source need no signing key.
- Conventional Commits with a scope (`app`, `ui`, `ci`, `docs`), tests in the same commit, the repo's attribution line. No push, tag or release.
- The private key is never created by, shown to, or read by an agent.

## Review Focus

1. A translation started, or the button pressed again, while the download runs: nothing is cut off, one install at most (Task 1).
2. Download, signature or install fails, also because the release has no `latest.json` yet: message and link, and the open book still works (Tasks 1, 2).
3. On `.deb`/`.rpm` the password prompt is cancelled: the plugin then tries `zenity`/`kdialog` and terminal `sudo`. It must end in the failure message, not hang (Task 5).
4. After restarting, a new window must appear: the data folder lock and single-instance guard must not make the new copy quit (Task 5).
5. On `.deb`/`.rpm` the running program's file is replaced under it: restart must still find the new one (Task 5).

---

### Task 1: The rules, in the app core

**Files:**
- Modify: `crates/app/src/lib.rs` (Host, dispatch, state), `crates/app/src/updates.rs`, `crates/types/src/dto.rs` (`UpdateInfo`, `AppEvent`), `ui/src/bindings/` (by `pnpm types`)
- Test: `crates/app/tests/app.rs`

**Interfaces (produces):**
```rust
pub type Install = Box<dyn FnOnce() -> Result<(), String> + Send>;
pub type Progress = Box<dyn Fn(u64, Option<u64>) + Send + Sync>; // bytes so far, total
pub trait Host {
    fn can_update(&self) -> bool { false }
    fn download_update(&self, progress: Progress) -> Asked<Result<Install, String>> { /* Err */ }
    fn restart(&self) {}
}
pub struct UpdateInfo { pub version: String, pub can_install: bool }
AppEvent::UpdateProgress { done: f64, total: Option<f64> } // serde name "update.progress"
```
Command `update_install` (already in `COMMANDS` and `commands.ts`), in `App::update_install(&self) -> Result<(), Fail>`.

Order inside `update_install`: refuse a second call → refuse if busy → `download_update` → refuse if busy → remember the open book's id → `shutdown()` → `Install` → `restart()`. If `Install` fails, reopen that book with `project_open` before returning the error. (On Windows `Install` never returns.)

Busy means any of `running`, `retrying`, `asking`, `noting`, `setup.stop` (a model download) is set.

Errors, message exactly, detail from the host goes to the log only:
- second call: `JobActive`, "The update is already under way."
- busy: `JobActive`, "Stop the translation or wait until it is finished, then update."
- download: `ProviderUnreachable`, "The new version could not be downloaded."
- install: `Internal`, "The new version could not be installed."

- [ ] **Step 1: Write failing tests** with a test host that records `download`, `install`, `restart`, and can fail or wait at each:
  - `an_update_downloads_installs_and_restarts`: records are exactly `["download", "install", "restart"]`; an `update.progress` event arrived.
  - `no_update_while_a_book_is_translated`: with a run going, `update_install` gives `JobActive`, nothing recorded, the run goes on.
  - `a_translation_started_during_the_download_is_not_cut_off`: start a run while `download` waits; `JobActive`, no `install`.
  - `a_second_press_does_nothing`: `JobActive`, one `download`.
  - `a_failed_update_leaves_the_book_usable`: once failing download, once failing install; `reader_chapter` still answers afterwards, no `restart`.
  - `update_check` with the stand-in release returns `can_install` equal to the host's `can_update()`.
- [ ] **Step 2:** `cargo test -p iveq-app update` — expected: fails to compile.
- [ ] **Step 3: Implement** as above, then `pnpm types`.
- [ ] **Step 4:** `cargo test -p iveq-app && cargo test -p iveq-types` — expected: PASS.
- [ ] **Step 5: Commit** `feat(app): install a new version when asked`

### Task 2: The button

**Files:**
- Modify: `ui/src/parts/Update.tsx`, `ui/src/parts/Help.tsx`, `ui/src/lib/state.ts` (live `update` progress), `ui/src/lib/zh.ts`, `ui/src/lib/zh-app.ts`, `crates/app/examples/dev-bridge.rs`
- Create: `e2e/update.mjs`

**Interfaces:**
- Consumes: `UpdateInfo.canInstall`, `update_install`, `update.progress`.
- Produces: `UpdateButton` exported from `Update.tsx`, used by both places. Dev bridge: `IVEQ_INSTALL=ok|fail` makes `can_update()` true, sends progress, prints `install` and `restart`, or fails the download.

With `canInstall`: "Update and restart", "What's new" (link `latest_release`), "Skip this version". Without: today's notice unchanged. While working: "Downloading… {percent}%" ("Downloading…" without a total), and no second button. On error: the app's message and a "Download it yourself" link.

- [ ] **Step 1: Write `e2e/update.mjs`** (port base `+ 210`): with `IVEQ_UPDATE=1 IVEQ_INSTALL=ok`, the notice offers "Update and restart"; pressing it shows "Downloading" and the bridge prints `restart`. With `IVEQ_INSTALL=fail`, shows "The new version could not be downloaded." and "Download it yourself", and the button works again; the same button is in Help after "Check for updates"; with `locale: "zh-CN"` no English is left in the notice. `e2e/long.mjs` keeps covering the link-only notice.
- [ ] **Step 2:** `pnpm test:e2e` — expected: `FAIL update`.
- [ ] **Step 3: Implement.**
- [ ] **Step 4:** `pnpm test && pnpm test:e2e` — expected: all pass.
- [ ] **Step 5: Commit** `feat(ui): update and restart with one button`

### Task 3: The desktop side

**Needs first:** the maintainer's public key (the content of `iveq.key.pub`).

**Files:**
- Modify: `src-tauri/Cargo.toml`, `src-tauri/src/main.rs`, `src-tauri/tauri.conf.json`
- Create: `src-tauri/tauri.release.conf.json`

`tauri.conf.json` gets `plugins.updater`: `pubkey`, `endpoints: ["https://github.com/raynei86/iveq/releases/latest/download/latest.json"]`, `windows.installMode: "passive"`. The release config holds only `bundle.createUpdaterArtifacts: true`.

`Desk`:
- `can_update`: `tauri::utils::platform::bundle_type()` is `AppImage`, `Deb`, `Rpm`, `Nsis` or `App`.
- `download_update`: `check()`, then `Update::download`; the `Install` calls `place::save` and `Update::install`. `Ok(None)` from `check` is an error.
- `restart`: `AppHandle::request_restart` (it runs the exit events, which release the single-instance guard).

- [ ] **Step 1:** `cargo tree -p iveq-pipeline -i tauri` must still find nothing. Implement.
- [ ] **Step 2:** `cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace && cargo deny check` — expected: clean.
- [ ] **Step 3:** `env -u TAURI_SIGNING_PRIVATE_KEY pnpm tauri build --bundles deb` — expected: succeeds without a key.
- [ ] **Step 4:** With a throwaway key in the scratchpad, `pnpm tauri build --bundles appimage,deb,rpm --config src-tauri/tauri.release.conf.json` — expected: a `.sig` beside each of the three.
- [ ] **Step 5: Commit** `feat(app): update from the desktop window`

### Task 4: Releasing

**Files:**
- Create: `scripts/latest-json.mjs`, `scripts/latest-json.test.mjs`
- Modify: `.github/workflows/ci.yml`, `package.json` (`test` also runs `node --test scripts/`), `AGENTS.md`, `README.md`, `CHANGELOG.md`, `docs/design.md` (section 5: updates are built; `.deb`/`.rpm` can update themselves)

`node scripts/latest-json.mjs FOLDER VERSION` writes `FOLDER/latest.json`: `version`, `pub_date`, and `platforms.<key>.{url,signature}`, with `url` = `https://github.com/raynei86/iveq/releases/download/v<VERSION>/<file>` and `signature` = the `.sig` file's content.

| key | file ending |
|---|---|
| `windows-x86_64-nsis` | `_x64-setup.exe` |
| `linux-x86_64-appimage` | `_amd64.AppImage` |
| `linux-x86_64-deb` | `_amd64.deb` |
| `linux-x86_64-rpm` | `.x86_64.rpm` |
| `darwin-aarch64-app` | `_aarch64.app.tar.gz` |

No key without the package type, so no install is ever offered the wrong package. A missing package or signature, or a file of another version, exits non-zero and writes nothing.

CI `packages` job: on `refs/tags/v*` only, add the release config and the secrets `TAURI_SIGNING_PRIVATE_KEY`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`; collect `*.sig` and the Mac `.app.tar.gz` (renamed `iveq_<version>_aarch64.app.tar.gz`, `.sig` likewise); make the file count check match both cases.

`AGENTS.md` gets "Releasing": tag, download the three artifacts into one folder, join the checksums, run the script, create a **draft** release with everything, then publish. The website still finds its downloads, as no added file ends like a package.

- [ ] **Step 1: Failing tests:** `writes an entry for every package` (five keys, urls, signatures), `refuses when a signature is missing`, `refuses a package of another version`.
- [ ] **Step 2:** `node --test scripts/` — expected: fails, module not found.
- [ ] **Step 3: Implement** script, CI and documents. README keeps "asks GitHub once a day" and says downloads happen only on the button. Changelog: under Unreleased, with "0.9.2 and older: download this one by hand".
- [ ] **Step 4:** `pnpm test` — expected: PASS.
- [ ] **Step 5: Commit** `ci(ci): sign packages and describe them for the updater`

### Task 5: A real update on Linux

Two builds with a throwaway key and a local `latest.json` (endpoint and public key overridden with `--config`, never committed): 0.9.2 installed, 0.9.3 offered. A throwaway `IVEQ_DATA` folder.

- [ ] **AppImage:** press the button; the new version's window opens and Help shows 0.9.3 (Review Focus 4).
- [ ] **rpm** (this machine; needs the maintainer's password, so ask them to run it): same, plus cancelling the password prompt once (Focus 3, 5).
- [ ] **deb:** in a virtual machine if one is at hand; otherwise report it as untested.
- [ ] **A damaged signature:** failure message, old version still runs.
- [ ] Report what was and was not tried. Windows is for the maintainer, before release; Mac stays untried.

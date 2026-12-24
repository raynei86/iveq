# Self-updating

Status: approach approved on 2026-12-24, this document awaits approval.

## Why

iveq only says that a newer version exists and links to it. Versions come often, and people who do not download them keep old bugs. An install can update itself only if it already has the updater, so this should be out before people are invited to try iveq.

## Goals

- One button, "Update and restart", for Windows, the AppImage, `.deb`, `.rpm` and Mac.
- Nothing is downloaded until the button is pressed.
- No book is harmed, and no translation is cut off.

Not included: silent or background updates, a beta channel, operating system code signing.

## Approaches

1. **One button on every package (chosen).**
2. Silent download, installed on closing. Uses the connection unasked, and on `.deb` and `.rpm` a password prompt would come out of nowhere.
3. One button on Windows and AppImage only. Less to test, but `.deb` and `.rpm` users go on downloading by hand.

## What people see

- The notice on "Your books" has "Update and restart", "What's new" (the release page) and "Skip this version". Help offers the same button after "Check for updates".
- While downloading, the button gives way to progress.
- While iveq is translating or doing other paid work, the button does not start, and says to stop it or wait.
- On `.deb` and `.rpm` the system asks for a password.
- If anything fails, iveq says so and offers today's download link. The installed version stays usable.
- A copy that cannot update itself, such as one built from source, shows the link as today.

## How

- `tauri-plugin-updater`, called from Rust only, so the page gets no new permissions. `crates/app` reaches it through `Host`, because `crates/*` do not depend on Tauri.
- The existing daily check stays as it is. The updater reads `latest.json` from the latest release only when the button is pressed.
- Before installing, everything is saved and closed as on quitting. On Windows the installer ends the app itself, so this happens first.
- A `.deb` or `.rpm` is installed by iveq with `apt-get`, `dnf` or `zypper`, not by the plugin. The plugin asks for the password again after a cancel, and RPM 6 refuses an unsigned package when `rpm` installs it.
- `latest.json` has its own entry for each package (`linux-x86_64-deb`, `linux-x86_64-rpm`, and so on).

## Signing and releasing

- Updates are signed with a key of iveq's own. The maintainer creates it (`pnpm tauri signer generate`), stores the private key and its password as GitHub secrets, and keeps an offline copy. The public key goes into the app. **A lost key means installed copies can never update again.**
- CI signs the packages only for version tags. Pull requests and builds from source need no key.
- A script writes `latest.json` from the built packages and their signatures. A release is published only once it and all packages are attached.

## Testing

- Automatic: the button, progress, refusal during a translation and failure, with a stand-in updater.
- Linux: a real update between two builds signed with a throwaway key, from a local server.
- Windows: the same on a real machine before the release. Mac stays experimental and untested by hand.
- README, changelog and both interface languages are updated.

People on 0.9.2 or older download the next version by hand once.

## Left to the builder

Wording, the progress display, and how the signing step is switched on in CI. To confirm in the plugin's source: how `.deb` and `.rpm` are installed, and which files get signatures.

# Orbit on macOS: plan (2026-12-29)

Status: approved by the owner on 2026-12-29. P0 passed on 2026-12-30: go. Not announced; the public
announcement is a separate owner decision.

## Verdict

Possible, with the method of the Linux port: a new crate `orbit-mac` with the same functions as `orbit-win`, picked by `cfg`.

Checked on 2026-12-29 at 6fa6216, type-check only (`cargo check --target aarch64-apple-darwin` on Windows, with an empty
stand-in for the C compiler; nothing was linked or run):

- `orbit-core`, `orbit-providers`, `orbit-agent`: pass unchanged.
- `tao`, `wry`, `tray-icon`, `global-hotkey`: pass at the locked versions.
- `orbit-app`: 65 errors once `build.rs` is skipped. 56 are the missing `sys` crate, 9 are missing Mac branches in
  `overlay.rs` and `platform.rs`. More can appear after these are fixed.
- `build.rs` tests the host with `cfg(windows)`; it must test the target (`CARGO_CFG_TARGET_OS`) to cross-check from Windows.

## P0 results (2026-12-30, CircleCI, Apple Silicon, one 1920x1080 display at 1x)

One `.dmg` is tested on macOS 14, 15 and 26 by `scripts/mac-e2e` (17 checks) and `orbit-mac/examples/live.rs`.

- **Focus: a non-activating panel works.** In TextEdit, Safari and a full-screen app the source app keeps the focus while the ring is
  open, the first click counts and the replaced text lands. No fallback needed.
- **Microphone: the page, not native recording.** WebKit records in the hidden recorder page on macOS 15 and 26. Not checked on macOS 14:
  its WebKit skips the test Mac's virtual microphone.
- **Default shortcut: kept.** With two keyboard languages macOS uses Control+Option+Space for the next language. While Orbit runs, Orbit
  gets it: the ring opens and the language stays. Control+Space still goes to the previous language.
- **Letters follow the keyboard layout** (#187): on a French keyboard Option+Q is the key labelled Q, also after switching while Orbit runs.
- Also passed: Chat, held keys, screenshot, screen text, the four menu styles, the floating button, read aloud, first launch, second start,
  permission removed while the ring is open, and reading, clicking and typing for computer control.

Found only by running it, and fixed: every shortcut stopped while the autocorrect bubble was open in Chat; Orbit crashed when the
area picker or the tour closed.

Not checked anywhere yet: a real person's first run (download warning, permission prompts), Retina and two displays, a real microphone,
a non-Latin keyboard, Intel, a whole computer-control task with Gemini, updating from one version to the next.

## Before starting

| Need | Why | Who |
|---|---|---|
| GitHub Actions unlocked | Locked for billing (last seen 2026-12-23). A Mac build needs a Mac to link; Mac runners are free for public repos | Owner |
| A Mac to test on | Nobody on the project has one: see Testing without a Mac | Runners first, rented Mac before the beta (owner decides) |
| Apple Developer Program, 99 USD a year | Only for the public release (P5), not for the beta | Owner |

## Testing without a Mac

Decided 2026-12-29: no tester is available, so the port is not held up waiting for one.

1. **GitHub's Mac runners, every pull request.** The runner image already grants `/bin/bash` Accessibility and Screen Recording, has
   microphone entries for the runner itself and logs a user in automatically. It has no sound input, so the workflow
   installs BlackHole, a silent one. A script can press the shortcut,
   click the ring, check the frontmost app and the replaced text, and keep screenshots as artifacts. To prove in P0: that
   Orbit, started from that script, gets the same permissions.
   The same scripts also run on CircleCI (`.circleci/config.yml`), whose free plan has Macs: about 150 minutes a month, branches with
   `macos` in their name only. `scripts/mac-e2e/grant.sh` sets the permissions there.
2. **A rented Mac, before the beta and the release.** Scaleway rents a Mac mini with remote desktop from 0.11 EUR an hour, 24 hours
   minimum (about 2.64 EUR before tax, 2026-12-29). It covers what runners cannot: the real permission prompts, the first
   run, the look and feel. The owner approves each rental.
3. **Users, during the beta.** Real microphones, two screens, other keyboards and languages.

Not an option: a macOS VM on the Windows PC. Apple's license allows macOS on Apple computers only.
Anything not checked is listed as not checked in the release notes.

## Scope

- Beta (P0 to P2): tray, shortcut, ring, selection, answer card, replace, chat, Settings, history, updates notice.
- Full release (P3 to P5): read aloud, voice, screenshot, screen text, computer control, signing.
- Apple Silicon first. Intel is a second build of the same code, added when the beta works.
- macOS 13 or later.
- Not planned: Mac App Store (its sandbox conflicts with reading and typing in other apps), a native Swift UI, new features.

## Design

`orbit-app`: `#[cfg(target_os = "macos")] use orbit_mac as sys;` plus Mac branches in `platform.rs`, `overlay.rs`,
`main.rs`, `voice.rs`, `updater.rs`. No new trait. Windows and Linux code paths stay as they are.

| Module | macOS |
|---|---|
| shortcuts | `global-hotkey`, as on Windows. Create the manager on the main thread |
| capture, uia | Accessibility API (`AXSelectedText`), then simulated Cmd+C with the clipboard restored |
| input, keys, wheel | `CGEvent` to send, `CGEventTap` to listen. Copy and paste use Cmd, not Ctrl |
| clipboard | `NSPasteboard`, every type saved and restored |
| screen | `NSScreen` and `NSEvent.mouseLocation`, converted once to Orbit's coordinates |
| shots | the system `screencapture` tool into a private temp file, deleted right after reading |
| ocr | Vision framework, on the device |
| secrets | Keychain through the `security-framework` crate, never the `security` command (it would show the key in the process list) |
| autostart | `SMAppService` |
| instance | file lock and Unix socket, as on Linux |
| dialog, theme, shell | `NSAlert`, `NSAppearance`, `NSWorkspace` |
| paths | `~/Library/Application Support/orbit-rs` |
| system voices | `speechSynthesis` in WKWebView if it works there, else `AVSpeechSynthesizer` |
| updater | notice with a download link, as on Linux |

UI text: `data/i18n/mac.json` replaces strings that name Windows, like `linux.json`; `table_json_for` takes the system instead of
a `linux` bool. Settings shows Control, Option and Command names.

## Hard parts, tested first

1. **Focus.** Every overlay must leave the source app active. `tao` creates an `NSWindow`; a non-activating window on macOS is an
   `NSPanel`. Spike: make the overlay a non-activating panel (the approach of `tauri-nspanel`), with
   `with_accept_first_mouse` in `wry` so the first click counts. If it fails, the fallback is to reactivate the source app
   before copy and replace.
2. **Permissions.** Accessibility (selection, replace, agent), Screen Recording (screen tools), Microphone (voice). The first
   run explains Accessibility and links to System Settings. A missing permission gives a message, never silence.
3. **Permissions lost on update.** macOS ties them to the app's signature. An ad-hoc signed build has no stable identity, so beta
   users may have to grant them again after each update. A Developer ID fixes it.
4. **Microphone.** `getUserMedia` on a custom scheme has been unreliable in WebKit. `wry` does answer the capture permission request.
   Fallback: record natively in `orbit-mac` with AVFoundation.
5. **Coordinates.** macOS counts in points from the bottom left; Orbit uses physical pixels from the top left. Screens with
   different scales are the risk: `tao` scales the pointer by the main screen only, so `sys::screen` does its own math.
6. **Default shortcut.** Control+Option+Space also switches keyboard language on Macs with several languages. To confirm on a
   Mac, then decide the default. Option+Q types a character on some layouts.

## Phases

Tracked in epic #180 (label `macos`). One issue, branch and pull request per line. The Windows and Linux checks also run on each.

**P0: prove it (go or no-go)**
- `.github/workflows/macos.yml`: fmt, clippy, tests and an unsigned `.app` as an artifact.
- Spike app: shortcut opens a transparent ring at the pointer over TextEdit, Safari and a full-screen app; click an item; read
  the selection; paste a replacement.
- Spike: microphone in the recorder page.
- Exit: the runner's checks and screenshots show the source app keeps focus and the replaced text lands. Otherwise stop or rethink.

**P1: Orbit starts**
- `build.rs` target fix, `orbit-mac` skeleton, `sys` switch, Mac branches. Unfinished functions return "nothing there".
- Menu bar icon without a Dock icon, single instance, paths, Keychain, theme, dialogs, start at login.
- Exit: Settings and Chat open, a key is saved, one answer streams.

**P2: core flow, then beta**
- Shortcut, ring, wheel, menu styles, selection, clipboard, card, replace, follow-up, paste box, permission screen, `mac.json`.
- `scripts/mac-package.sh`: `Orbit.app` with `Info.plist`, `.dmg`, ad-hoc signature, checksum.
- Exit: F-01 to F-42 and F-80 to F-88 checked on a runner, then by hand on a rented Mac.
- Beta as a pre-release, tag `rs-v<version>-mac-beta`, with the "Open Anyway" steps.

**P3: voice and screen tools**
- Read aloud, system voices, voice commands, screenshot, screen text.
- Exit: F-50 to F-61 checked, on two screens too.

**P4: computer control**
- `CGEvent` input, control names from the Accessibility API, password fields refused, Esc stops.
- Exit: F-70 to F-75 checked, safety rules first.

**P5: release**
- Developer ID signature and notarization in CI, Intel build, VoiceOver and text size, speed against Windows.
- README, website button, repo rules and docs.
- Exit: a fresh Mac opens the download without a security workaround, and an update keeps its permissions.

## Rules and docs to change in P1

- `CLAUDE.md`: allow `unsafe` in `orbit-mac`, Keychain for secrets, a macOS line like the Linux one.
- `documentation/01-vision-and-scope.md`: macOS moves from non-goals to G-9.
- `documentation/02-feature-parity-spec.md`: section 2.9, macOS status.

## Release traps already known

- The README Windows button uses `releases/latest`: a Mac-only release must be a pre-release, or that link breaks.
- The Windows updater must ignore the Mac tag; the `-mac-beta` suffix does it, as `-linux-beta` did.

## Not known until tested

- Whether Orbit inherits the permissions the Mac runner gives its shell.
- WebKit's rendering of the ring and card compared with WebView2.
- Real memory use and speed.

## Sources

- Runner permissions: https://github.com/actions/runner-images/blob/main/images/macos/scripts/build/configure-tccdb-macos.sh
- Rented Mac: https://www.scaleway.com/en/pricing/apple-silicon/ and https://www.scaleway.com/en/docs/apple-silicon/faq/
- Runners: https://docs.github.com/en/billing/concepts/product-billing/github-actions
- Developer Program: https://developer.apple.com/programs/
- Opening an app that is not notarized: https://support.apple.com/en-us/102445
- Permissions and ad-hoc signatures: https://developer.apple.com/forums/thread/795739
- Panels: https://github.com/ahkohd/tauri-nspanel
- Shortcut thread rule: https://github.com/tauri-apps/global-hotkey

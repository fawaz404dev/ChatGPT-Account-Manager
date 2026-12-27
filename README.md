<div align="center">
  <img src="src/assets/icon.png" width="100" alt="ChatGPT Account Manager icon">
  <h1>ChatGPT Account Manager</h1>
  <p><strong>Switch ChatGPT profiles on Windows and pick up in the right workspace.</strong></p>
  <p>Windows 11 x64 · English and Arabic · Light and dark themes · Version 1.0.0</p>
  <p>
    <a href="#get-started">Get started</a> ·
    <a href="#interface-gallery">Interface gallery</a> ·
    <a href="#codex-history-and-usage">Codex history and usage</a> ·
    <a href="#build-and-test">Build and test</a> ·
    <a href="CONTRIBUTING.md">Contribute</a>
  </p>
</div>

![English dashboard in light mode with four demo account cards and three sample Codex usage readings](docs/screenshots/dashboard-en-light.png)

ChatGPT Account Manager is an independent Windows utility by **TAKWED**. It launches the official ChatGPT Desktop app with a separate local profile for each entry. The manager keeps track of profiles, switching, and optional Codex history links. Sign-in, conversations, and account authentication remain in ChatGPT.

## Contents

[Overview](#overview) · [Get started](#get-started) · [Interface gallery](#interface-gallery) · [Switching accounts](#switching-accounts) · [Codex history and usage](#codex-history-and-usage) · [Preferences and shortcuts](#preferences-and-shortcuts) · [Local data and privacy](#local-data-and-privacy) · [Troubleshooting](#troubleshooting) · [Build and test](#build-and-test) · [Contribute](#contribute) · [Credits and rights](#credits-and-rights)

## Overview

| Feature | What it does |
| --- | --- |
| Separate local profiles | Assigns each account its own Electron profile and Codex home using a stable internal ID. |
| Account switching | Closes the active ChatGPT process when needed, waits for its resources to release, and verifies the selected window. |
| Account organization | Supports labels, optional email labels, avatar changes, search, card reordering, archiving and restoration. |
| Codex history linking | Opt-in local import of missing projects and conversations from the default Codex profile and other trusted linked profiles. |
| Codex usage | Shows primary and secondary quota windows, reported credit balance, and the last successful refresh. |
| Windows integration | Offers a tray menu, optional start at sign-in, and optional reopening of the last profile. |
| Bilingual interface | Includes English LTR and Arabic RTL layouts, system/light/dark appearance, keyboard navigation and reduced motion. |

## Get started

### Requirements

| Item | Requirement |
| --- | --- |
| Operating system | Windows 11 x64 |
| ChatGPT | Microsoft Store ChatGPT Desktop, tested with package version **26.1218.6710.0** |
| Windows components | WebView2 Runtime and an enabled ChatGPT app execution alias |
| Installation scope | Current Windows user |

An unverified ChatGPT Desktop version blocks new launches. This protects data and process assumptions when the Store app changes its implementation.

### Install

1. Install the [official ChatGPT Desktop app](https://chatgpt.com/download/) from the Microsoft Store.
2. Open this repository’s **Releases** tab and look for **v1.0.0**. Use the x64 setup executable when release assets are available. The standalone executable requires WebView2 already installed. For a source-only checkout, follow [Build and test](#build-and-test).
3. Check the published SHA-256 checksum of the file you received. The project’s local signing build uses Authenticode with an RFC 3161 timestamp and a self-signed certificate. Windows may show an untrusted publisher warning.
4. Start the manager. To replace a development preview, save your work and close the manager before running setup. **1.0.0** is the first release and can replace higher-numbered local previews in place.

### Add and confirm an account

1. Choose **Add Your First Account** or **Add New Account**.
2. Enter a display name and, optionally, an email label. The email field helps identify a card and is not used to authenticate.
3. Choose **Add & Sign In**. Complete sign-in inside the official ChatGPT window.
4. Check the identity shown in ChatGPT, then return to the manager and choose **Confirm sign-in**.
5. Use the account menu to report **Mark login required** if ChatGPT later asks you to authenticate again.

**User confirmed** records your confirmation. It does not probe credentials or guarantee that the session is still valid. Microsoft, Google and Apple sign-in flows remain subject to the official app and Windows browser routing. See the [authentication compatibility notes](docs/authentication-compatibility.md).

## Interface gallery

These screenshots render the production interface with fictional accounts, reserved example email addresses and synthetic usage counters. Click any image for the original size. The [full screenshot gallery](docs/screenshots/README.md) includes **42 captures** and reproduction instructions.

| English · Light | English · Dark |
| --- | --- |
| [![English light dashboard](docs/screenshots/dashboard-en-light.png)](docs/screenshots/dashboard-en-light.png) | [![English dark dashboard](docs/screenshots/dashboard-en-dark.png)](docs/screenshots/dashboard-en-dark.png) |

| Arabic · Light | Arabic · Dark |
| --- | --- |
| [![Arabic light dashboard with right-to-left cards](docs/screenshots/dashboard-ar-light.png)](docs/screenshots/dashboard-ar-light.png) | [![Arabic dark dashboard with right-to-left cards](docs/screenshots/dashboard-ar-dark.png)](docs/screenshots/dashboard-ar-dark.png) |

| Add an account | Set language, theme and behavior |
| --- | --- |
| [![English add account dialog in light mode](docs/screenshots/add-account-en-light.png)](docs/screenshots/add-account-en-light.png) | [![Arabic settings dialog in dark mode](docs/screenshots/settings-ar-dark.png)](docs/screenshots/settings-ar-dark.png) |

| Switch progress | Link Codex history |
| --- | --- |
| [![Arabic switching panel with the open stage selected](docs/screenshots/switching-ar-dark.png)](docs/screenshots/switching-ar-dark.png) | [![English Codex history link confirmation](docs/screenshots/link-history-en-light.png)](docs/screenshots/link-history-en-light.png) |

| Profile actions | Remove or archive |
| --- | --- |
| [![English account options menu](docs/screenshots/account-menu-en-dark.png)](docs/screenshots/account-menu-en-dark.png) | [![Arabic archive and local deletion options](docs/screenshots/remove-account-ar-dark.png)](docs/screenshots/remove-account-ar-dark.png) |

| Notification area | Developer credits |
| --- | --- |
| [![English tray menu with demo accounts](docs/screenshots/tray-en-light.png)](docs/screenshots/tray-en-light.png) | [![Arabic TAKWED developer details in dark mode](docs/screenshots/developer-ar-dark.png)](docs/screenshots/developer-ar-dark.png) |

## Switching accounts

Select a card to open it. **Show** brings an already running managed profile back to the foreground when Windows allows it. Save work before switching, because the manager can request a graceful exit of the default ChatGPT app as well as an earlier managed window.

1. **Prepare** validates the target profile, application package and Codex storage requirements.
2. **Close** requests graceful shutdown when another session is active and waits for its process and locks.
3. **Open** imports applicable history for a linked target, checks for another process, and launches the requested profile.
4. **Verify** confirms that the selected profile owns the expected window before marking it active.

A newer account selection can supersede a queued target. If a close has already been requested, cancellation can stop the next launch while the previous app finishes exiting. The active indicator reflects verified process state. The last opened date is historical.

An unrecognized launch, a held profile lock or an unsupported app version prevents a new launch. A competing process started outside the manager can still race Windows process creation. The manager checks again before opening and during verification.

## Codex history and usage

### Link history

1. Open Codex once in each intended profile so that the official app creates its local databases.
2. In a profile’s account menu, choose **Link Codex history** and review the confirmation.
3. Choose **Link and reopen**. Repeat only for profiles that you trust to hold shared copies.
4. Use **Stop sharing Codex history** to stop future imports. Copies already present remain in those profiles.

Linking is local and opt-in. Missing project and conversation records may be imported from the default Codex home and other linked profiles. Duplicate projects can be matched by name and ordered roots. Missing history can be recovered when the applicable projection information supports it, and existing conflicting revisions are preserved. Source working directories and remote account permissions are unchanged by import.

**Privacy impact:** linked profiles can contain local copies of conversations and workspace metadata from different accounts. Link only accounts with compatible data-handling requirements. This feature does not synchronize edits or deletions, merge divergent histories, transfer cloud projects or copy login sessions. Keep enough disk space for pre-import backups.

### Check quota and credits

Use **Refresh Usage** on a closed profile to query the Codex quota of that profile. The cards can show both quota windows, credits when reported, and the time of the last successful refresh. A failed refresh keeps the last reading visible with the relevant status. The app uses the official local Codex app-server and reports authentication issues without collecting credentials.

In Settings, set an interval in seconds to refresh closed accounts in order. Set it to **0** to turn off automatic refresh. See the [Codex usage guide](docs/codex-usage.md).

## Preferences and shortcuts

Settings includes language, system/light/dark theme, automatic quota refresh, launch at Windows sign-in, tray behavior, last-account reopening, animation reduction and deletion confirmation. The top bar offers quick theme and language actions. The notification-area menu can show the manager, open a managed account and quit the manager.

| Shortcut | Action |
| --- | --- |
| <kbd>Ctrl</kbd> + <kbd>N</kbd> | Add an account when available |
| <kbd>Ctrl</kbd> + <kbd>F</kbd> | Search account names and email labels |
| <kbd>←</kbd> <kbd>↑</kbd> <kbd>↓</kbd> <kbd>→</kbd> | Navigate cards, respecting interface direction |
| <kbd>Alt</kbd> + arrow | Reorder the focused card when available |
| <kbd>Enter</kbd> | Activate the focused item or open the selected account from the window |
| <kbd>Esc</kbd> | Dismiss a dialog or menu, clear search, or cancel an eligible switch |

Use **Remove from Manager** to archive the card while keeping its local files. Open **Settings → Removed accounts** to restore it. **Remove & Delete Local Profile** requests recycling through Windows and can remove local-only conversations, local settings, and sign-in state. It does not delete the cloud account.

## Local data and privacy

The registry, optional email labels, managed profiles and diagnostics are stored under the current Windows user’s local application data. Software running under that Windows user may have access to the files. The manager leaves passwords, session cookies and tokens to the official app. Avatar requests use a random seed and can be replaced by local initials when an image fails. Review the [data and recovery guide](docs/DATA-AND-RECOVERY.md) before removing a profile or sharing diagnostics.

~~~text
%LOCALAPPDATA%\ChatGPTAccountManager\
  registry.sqlite3             Account metadata and settings
  registry.backup.sqlite3      Backup of the registry
  diagnostics.log              Bounded event log created by the manager
  profiles\<UUID>\
    electron\                  ChatGPT Desktop data for this profile
    codex\                     Local Codex data for this profile
    before-import-<UUID>\       Recovery snapshots created before an import
~~~

## Troubleshooting

| Symptom | Check |
| --- | --- |
| ChatGPT is detected but the action is unavailable | Check the Store package version and the ChatGPT execution alias. Use **Check Again** after a change. |
| A switch reports a locked or unrecognized process | Save work and quit the relevant ChatGPT window, including any instance still in the tray. Retry after Windows releases its files. |
| ChatGPT opens with a different identity | Check the destination window and finish sign-in there. Stored email labels do not select a cloud identity. |
| History link is not ready | Open Codex in the intended profile, ensure source and destination databases exist, and verify that there is disk space for backups. |
| Projects appear but some conversations do not | Check the relevant account, workspace and local database state. Imported local records may still be subject to app visibility and ownership rules. |
| Quota is unavailable | Confirm the account inside ChatGPT and quit that instance before refreshing its usage. |
| A profile was archived | Restore its card from **Settings → Removed accounts**. |

## Build and test

Use Node.js **24**, Rust **1.92+** targeting **x86_64-pc-windows-msvc**, Visual Studio C++ Build Tools, a Windows SDK and WebView2. Microsoft Edge is used by Playwright.

~~~powershell
npm ci
npm run tauri -- dev
~~~

~~~powershell
npm run build
npm test
npm run e2e
cargo test --locked --release --manifest-path src-tauri/Cargo.toml --bin chatgpt-account-manager
cargo clippy --locked --release --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
npm run tauri -- build --bundles nsis
~~~

The repository keeps source, lockfiles, documentation and reproducible screenshots. Install dependencies with **npm ci** after cloning. Build output, dependency directories, and test reports are generated locally.

Build output goes to **src-tauri/target/release/**. The NSIS package is in **bundle/nsis/** inside that directory. A normal local build omits signing. See [Publishing](docs/PUBLISHING.md) for release assets and signing, [Testing](docs/TESTING.md) for isolated tests and screenshot generation, and [Architecture](docs/ARCHITECTURE.md) for the state machine and storage boundaries.

| Path | Contains |
| --- | --- |
| [src/](src/) | React views, bilingual strings, themes and accessible interactions |
| [src-tauri/](src-tauri/) | Windows integration, Tauri capabilities, Rust switch engine and SQLite storage |
| [tests/](tests/) | Unit tests, Playwright tests and a synthetic account fixture |
| [docs/](docs/) | User and developer references, screenshots and font licenses |
| [.github/](.github/) | CI, issue forms and pull request guidance |

## Contribute

Ideas, reproducible bug reports, Arabic and English copy improvements, accessibility fixes and pull requests are welcome. Useful test cases include switching with a hidden window, reinforcing a cancel/retry scenario, checking Arabic at smaller viewport widths and testing imports on disposable SQLite data.

Start with the [contribution guide](CONTRIBUTING.md). Use test fixtures or redact screenshots before sharing them. Report exposure of local data or trust-boundary problems using the [security reporting process](SECURITY.md).

## Credits and rights

**TAKWED** is credited for project development and interface design. Copyright © 2026 TAKWED. Project branding and original materials remain subject to the rights described in [NOTICE.md](NOTICE.md). The interface uses the project owner’s licensed copy of Thmanyah Sans. [Font notice](docs/licenses/THMANYAH.md). ChatGPT and Codex are associated with OpenAI. This utility is independent and has no affiliation with or endorsement by OpenAI.

<p align="center">
  <a href="https://takwed.net/"><img src="src/assets/takwed/logo-light.png" width="130" alt="TAKWED"></a>
</p>

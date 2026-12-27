# Contributing

Reports, documentation edits, translations, accessibility feedback and focused patches are welcome.

## Report a bug

Use the bug report form. Include the Windows version, ChatGPT Desktop package version, manager version, interface language and appearance. Describe your starting state, steps, expected result and actual result. For a switch, include the displayed phase and whether another ChatGPT window or tray process was open. See [Security](SECURITY.md) for reports involving private data or process ownership.

Attach redacted screenshots and relevant fault codes. Keep your real account labels, addresses, session files, OAuth data, private paths and database copies out of GitHub.

## Develop locally

Use Windows 11 x64, Node 24, Rust 1.92 or newer and the MSVC Windows build tools. See [Build and test](README.md#build-and-test). Use **npm run tauri -- dev** for Windows integration. The Playwright fixture supplies a synthetic bridge for browser-only testing.

1. Create a focused feature branch.
2. Keep the patch small and explain which behavior changes.
3. Extend a relevant test when modifying switching, importing or permissions. Use disposable profiles for native tests.
4. Run the frontend and Rust checks that cover the patch. Share which checks ran and which Windows scenarios remain unverified.
5. Open a pull request with the rationale, reproduction steps and a screenshot for visual changes.

| Area | Check before submitting |
| --- | --- |
| Switching | Wrong profile, pending target, cancellation, hidden window, unsupported package and locks |
| Storage | Repeat import, partial data, differing revisions and backups |
| UI | English and Arabic, LTR and RTL, light and dark appearance |
| Accessibility | Role names, keyboard navigation, focus and reduced motion |
| Privacy | Sanitized fixtures, no auth files, no signing material and no unrelated permissions |

See [Testing](docs/TESTING.md) for screenshots and native integration tests, and [NOTICE](NOTICE.md) for attribution and project rights.

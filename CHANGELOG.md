# Changelog

## 1.0.5

- Route every managed account through the shared local Codex library from first launch.
- Verify both transcript paths and the effective profile configuration. Stop launch if a known shared database is missing.
- Isolate quota checks from the shared library and recover the private configuration after closing a profile.

## 1.0.4

- Use one local Codex library for linked accounts so they open the same saved projects and conversations.
- Preserve private histories during migration and isolate each profile's sign-in.

## 1.0.3

- Discover updated ChatGPT Store packages by registration and launcher layout.
- Verify the official process path and Electron's lock in the account profile before marking it active.
- Keep account and usage animations separate from the profile switch and its keyboard controls.

## 1.0.0

The first release of ChatGPT Account Manager. Earlier numbers identified local development previews.

- Separate ChatGPT Desktop and Codex profiles, verified account switching and Windows tray controls.
- English and Arabic, RTL layout, system/light/dark appearance, keyboard interaction and reduced motion.
- Per-profile Codex usage readings and optional background refresh.
- Opt-in Codex project and history linking, including project matching and compatible partial-history repair.
- Preflight checks before closing a session, process conflict detection and pre-import backups.
- Reproducible screenshots and licensed Thmanyah Sans typography.

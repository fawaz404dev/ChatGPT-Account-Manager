# Architecture

ChatGPT Account Manager is a Windows-specific Tauri 2 application. The React and TypeScript frontend runs in WebView2. One application renders both the main window and tray menu. It loads the bundled Thmanyah Sans files locally for both languages.

~~~mermaid
flowchart LR
  UI["Main window and tray"] --> IPC["Typed Tauri actions"]
  IPC --> Worker["Rust manager worker"]
  Worker --> Registry["SQLite registry"]
  Worker --> Observe["Package and process discovery"]
  Worker --> Machine["Switch state machine"]
  Machine --> App["Official ChatGPT Desktop"]
  Machine --> Store["Managed Electron and Codex directories"]
  Worker --> UI
~~~

| File | Responsibility |
| --- | --- |
| **src/bridge.ts** | Subscribes to manager snapshots and dispatches typed actions |
| **src/Accounts.tsx** | Account grid, keyboard navigation, menus and reorder actions |
| **src/Dialogs.tsx** | Account editor, settings, link and archive confirmations |
| **src/SwitchActivity.tsx** | Shows phases supplied by the native worker |
| **src-tauri/src/manager.rs** | Orchestrates observation, switching, imports and quota refresh |
| **src-tauri/src/switching.rs** | Stores current stage, identity, deadline and latest queued target |
| **src-tauri/src/desktop.rs** | Resolves the current ChatGPT Store package for the Windows user |
| **src-tauri/src/processes.rs** | Verifies the package and executable of running processes, classifies command lines and tracks process identity |
| **src-tauri/src/profiles.rs** | Validates controlled profile paths and checks locks |
| **src-tauri/src/storage.rs** | Stores preferences, account metadata, owned launches and quota data in SQLite |
| **src-tauri/src/library.rs** | Migrates local Codex records into the shared library |
| **src-tauri/src/shared_library.rs** | Attaches the shared catalog and transcripts to the selected linked profile |
| **src-tauri/src/usage.rs** | Calls the official Codex app-server for quota data |

The Rust worker serializes manager actions and publishes snapshots. Profile folders use UUIDs. Renames and reorders update registry metadata without using labels to construct paths.

## Ownership and switching

1. Validate the destination and resolve the currently registered main package by the official package family.
2. Identify managed processes by PID and creation time and resolve their windows.
3. Request graceful close when needed, check descendants and wait for profile release.
4. Import applicable history, check for competing processes and launch the selected profile.
5. Verify the window, package executable, and exclusive Electron profile lock before marking the account active.

A newer request may replace a queued destination. After close begins, the worker continues tracking the process before attempting a new launch. An unrecognized profile launch blocks the next launch. A verified window can still be hidden.

## Import boundaries

The importer reads registered profiles and the default Codex home, starting with the last opened profile when available. It validates the local schemas and snapshots the destination before migration. Each managed desktop launch requires both transcript directories to point to the shared library and the profile's `sqlite_home` to resolve to its database directory. The manager also sets `CODEX_SQLITE_HOME`. On close, it resolves transcript paths to the shared root, restores private directories and any temporary configuration change, and parks auxiliary SQLite databases in the profile. Each account keeps its Electron profile and Codex home for authentication. Durable markers cause a previously seen missing catalog or history database to block launch, leaving recovery files available.

Staged rollout files and SQLite transactions reduce partial writes. Separate databases and the JSON mirror can still be interrupted between commits. The worker checks for a competing process during import and stops at checkpoints. A previously completed source can remain committed if a later source fails.

## Credential and network boundaries

The official application handles login and sessions. External avatar requests use a random seed. Codex app-server activity uses the official profile’s established session to report quota. Developer contacts and the installation link open only on a user action. See [Data and recovery](DATA-AND-RECOVERY.md).

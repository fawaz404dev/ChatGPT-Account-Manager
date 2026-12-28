# Local data and recovery

| Path or file | Purpose |
| --- | --- |
| **%LOCALAPPDATA%\ChatGPTAccountManager** | Current user’s manager data directory |
| **registry.sqlite3** | Labels, options, link state, archive state, launch ownership and quota readings |
| **registry.backup.sqlite3** | Consistent backup of the registry |
| **profiles\<UUID>\electron** | Official ChatGPT Desktop profile, potentially containing sensitive session data |
| **profiles\<UUID>\codex** | Local Codex databases, history and project metadata |
| **profiles\<UUID>\before-import-\<UUID>** | Local pre-import snapshots |
| **shared-codex** | Shared local Codex databases, projects and transcripts |
| **profiles\<UUID>\before-shared-library** | Original transcript directories while the profile uses the shared library |
| **%USERPROFILE%\.codex** | Default Codex home read as a source when linking is enabled |

## Back up profiles

Save work and quit the manager and relevant ChatGPT processes. Copy the entire manager data directory to a private destination so that the registry and its profiles stay together. Preserve matching SQLite sidecars alongside each database. Use a SQLite-aware backup process if a live database must remain open.

Preserve the shared library as part of the same backup. The `sessions` and `archived_sessions` junctions in an attached profile point to the shared copy. Configure backup software to preserve junctions as links when copying the manager data directory.

The manager’s registry backup excludes profile directories. Pre-import snapshots contain the destination databases and previous copies of extended conversation files under their original relative paths. Keep backups private and plan storage for local history copies.

## Recover after a failure

- Restore an archived card through **Settings → Removed accounts**.
- If a recycled profile is still in the Windows Recycle Bin, restore it to its original path before opening the card.
- If the manager reports registry corruption, quit the relevant processes and preserve the entire affected directory separately before restoring a known-good registry with matching data.
- Preserve the destination and pre-import snapshot before manually repairing a failed import. Restore coordinated files from the same snapshot.
- If Windows reports a lock, close the relevant ChatGPT processes after saving work before retrying.

Use fault codes and redacted screenshots in public reports. Keep conversations, cookies, tokens, local databases and private paths outside GitHub.

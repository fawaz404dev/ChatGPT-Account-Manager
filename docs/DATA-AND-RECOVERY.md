# Local data and recovery

| Path or file | Purpose |
| --- | --- |
| **%LOCALAPPDATA%\ChatGPTAccountManager** | Current user’s manager data directory |
| **registry.sqlite3** | Labels, options, link state, archive state, launch ownership and quota readings |
| **registry.backup.sqlite3** | Consistent backup of the registry |
| **profiles\<UUID>\electron** | Official ChatGPT Desktop profile, potentially containing sensitive session data |
| **profiles\<UUID>\codex** | Local Codex databases, history and project metadata |
| **profiles\<UUID>\before-import-\<UUID>** | Local pre-import snapshots |
| **%USERPROFILE%\.codex** | Default Codex home read as a source when linking is enabled |

## Back up profiles

Save work and quit the manager and relevant ChatGPT processes. Copy the entire manager data directory to a private destination so that the registry and its profiles stay together. Preserve matching SQLite sidecars alongside each database. Use a SQLite-aware backup process if a live database must remain open.

The manager’s registry backup excludes profile directories. Pre-import snapshots can be large and may accumulate. Keep backups private and plan storage for local history copies.

## Recover after a failure

- Restore an archived card through **Settings → Removed accounts**.
- If a recycled profile is still in the Windows Recycle Bin, restore it to its original path before opening the card.
- If the manager reports registry corruption, quit the relevant processes and preserve the entire affected directory separately before restoring a known-good registry with matching data.
- Preserve the destination and pre-import snapshot before manually repairing a failed import. Restore coordinated files from the same snapshot.
- If Windows reports a lock, close the relevant ChatGPT processes after saving work before retrying.

Use fault codes and redacted screenshots in public reports. Keep conversations, cookies, tokens, local databases and private paths outside GitHub.

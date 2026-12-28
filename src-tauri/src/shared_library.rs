use crate::{
    library::{self, ImportCheckpoint},
    model::{Fault, Result},
    profiles::{Profile, check_file, ensure_directory},
};
use rusqlite::{Connection, OpenFlags};
use std::{
    fs,
    io::Write,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
};
use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;

const DIRECTORIES: [&str; 2] = ["sessions", "archived_sessions"];
const ORIGINAL: &str = "before-shared-library";
const MIGRATED: &str = ".shared-library-migrated";
const DEFAULT_MIGRATED: &str = ".default-library-migrated";
const RUNTIME: &str = "shared-library-runtime";
const RUNTIME_ATTACHED: &str = ".runtime-attached";
const MANAGED_CONFIG: &str = ".sqlite-home-managed";
const DATABASES: [(&str, &str); 2] = [
    ("state_5.sqlite", ".shared-codex-catalog-created"),
    ("thread_history_1.sqlite", ".shared-codex-history-created"),
];

pub fn root(data_root: &Path) -> PathBuf {
    data_root.join("shared-codex")
}

fn io<T>(result: std::io::Result<T>) -> Result<T> {
    result.map_err(|_| Fault::Library)
}

fn exists(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(_) => Err(Fault::Library),
    }
}

fn mark(path: &Path) -> Result<()> {
    check_file(path)?;
    if !exists(path)? {
        io(io(fs::File::create_new(path))?.sync_all())?;
    }
    Ok(())
}

fn config(profile: &Profile) -> Result<toml_edit::DocumentMut> {
    let config = profile.codex.join("config.toml");
    check_file(&config)?;
    if !exists(&config)? {
        return Ok(toml_edit::DocumentMut::new());
    }
    io(fs::read_to_string(config))?
        .parse()
        .map_err(|_| Fault::Library)
}

fn check_config(profile: &Profile, directory: &Path) -> Result<()> {
    let config = config(profile)?;
    if let Some(configured) = config.get("sqlite_home")
        && configured.as_str().map(Path::new) != Some(directory)
    {
        return Err(Fault::Library);
    }
    Ok(())
}

fn write_config(profile: &Profile, config: &toml_edit::DocumentMut) -> Result<()> {
    let path = profile.codex.join("config.toml");
    check_file(&path)?;
    let mut staged = io(tempfile::NamedTempFile::new_in(&profile.codex))?;
    io(staged.write_all(config.to_string().as_bytes()))?;
    io(staged.as_file().sync_all())?;
    staged.persist(path).map_err(|_| Fault::Library)?;
    Ok(())
}

fn verify_store(data_root: &Path, remember: bool) -> Result<()> {
    let directory = root(data_root);
    for (file, marker) in DATABASES {
        let marker = data_root.join(marker);
        let database = directory.join(file);
        check_file(&marker)?;
        check_file(&database)?;
        if exists(&database)? {
            if remember {
                mark(&marker)?;
            }
        } else if exists(&marker)? {
            return Err(Fault::Library);
        }
    }
    if exists(&directory)? {
        library::check_destination(&directory)?;
    }
    Ok(())
}

pub fn preflight(data_root: &Path, profile: &Profile) -> Result<()> {
    verify_store(data_root, false)?;
    check_config(profile, &root(data_root))
}

pub fn confirm(data_root: &Path, profile: &Profile) -> Result<()> {
    if !ready(data_root, profile)? {
        return Err(Fault::Library);
    }
    verify_store(data_root, true)
}

// Zip and recycle routines may only accept these two exact junctions. A
// generic symlink, or a directory redirected anywhere else, is an error.
pub fn is_managed_link(data_root: &Path, home: &Path, path: &Path) -> Result<bool> {
    let Some(name) = DIRECTORIES.into_iter().find(|name| home.join(name) == path) else {
        return Ok(false);
    };
    if !io(junction::exists(path))? {
        return Ok(false);
    }
    let directory = root(data_root);
    let target = directory.join(name);
    if !directory.is_dir() || !target.is_dir() {
        return Err(Fault::Library);
    }
    ensure_directory(&directory)?;
    ensure_directory(&target)?;
    Ok(io(path.canonicalize())? == io(target.canonicalize())?)
}

fn present_link(data_root: &Path, home: &Path, name: &str) -> Result<bool> {
    let path = home.join(name);
    if !exists(&path)? {
        return Ok(false);
    }
    let meta = io(fs::symlink_metadata(&path))?;
    if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0 {
        ensure_directory(&path)?;
        return Ok(false);
    }
    if is_managed_link(data_root, home, &path)? {
        Ok(true)
    } else {
        Err(Fault::Profile)
    }
}

pub fn attached(data_root: &Path, profile: &Profile) -> Result<bool> {
    let mut any = false;
    for name in DIRECTORIES {
        any |= present_link(data_root, &profile.codex, name)?;
    }
    Ok(any)
}

pub fn ready(data_root: &Path, profile: &Profile) -> Result<bool> {
    let directory = root(data_root);
    for name in DIRECTORIES {
        if !present_link(data_root, &profile.codex, name)? {
            return Ok(false);
        }
    }
    let runtime = profile.base.join(ORIGINAL).join(RUNTIME_ATTACHED);
    check_file(&runtime)?;
    Ok(exists(&runtime)?
        && config(profile)?
            .get("sqlite_home")
            .and_then(toml_edit::Item::as_str)
            .map(Path::new)
            == Some(directory.as_path()))
}

fn normalize_paths(directory: &Path, profile: &Profile) -> Result<()> {
    let path = directory.join("state_5.sqlite");
    for suffix in ["", "-wal", "-shm", "-journal"] {
        check_file(&directory.join(format!("state_5.sqlite{suffix}")))?;
    }
    if !exists(&path)? {
        return Ok(());
    }
    let mut db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    db.busy_timeout(std::time::Duration::from_millis(300))?;
    db.execute_batch("PRAGMA trusted_schema=OFF;")?;
    let tx = db.transaction()?;
    {
        let mut select = tx.prepare("SELECT id,rollout_path FROM threads")?;
        let mut update = tx.prepare("UPDATE threads SET rollout_path=? WHERE id=?")?;
        let mut rows = select.query([])?;
        let mut changes = Vec::new();
        while let Some(row) = rows.next()? {
            let id: String = row.get(0)?;
            let raw: String = row.get(1)?;
            if let Some(relative) = library::rollout_relative(&profile.codex, &raw) {
                changes.push((directory.join(relative), id));
            }
        }
        drop(rows);
        for (canonical, id) in changes {
            update.execute((canonical.to_str().ok_or(Fault::Library)?, id))?;
        }
    }
    tx.commit()?;
    Ok(())
}

fn move_private_databases(from: &Path, to: &Path) -> Result<()> {
    for entry in io(fs::read_dir(from))? {
        let entry = io(entry)?;
        let name = entry.file_name();
        let Some(name_text) = name.to_str() else {
            continue;
        };
        let base = ["-wal", "-shm", "-journal"]
            .iter()
            .find_map(|suffix| name_text.strip_suffix(suffix))
            .unwrap_or(name_text);
        if !base.ends_with(".sqlite")
            || matches!(
                base,
                "state_5.sqlite" | "thread_history_1.sqlite" | ".codex-global-state.sqlite"
            )
        {
            continue;
        }
        let saved = to.join(&name);
        check_file(&entry.path())?;
        if exists(&saved)? {
            return Err(Fault::Library);
        }
        io(fs::rename(entry.path(), saved))?;
    }
    Ok(())
}

pub fn detach(data_root: &Path, profile: &Profile) -> Result<()> {
    if !exists(&profile.base)? {
        return Ok(());
    }
    profile.check()?;
    let original = profile.base.join(ORIGINAL);
    let was_attached = attached(data_root, profile)?;
    if !was_attached && !exists(&original)? {
        return Ok(());
    }
    if !profile.released()? {
        return Err(Fault::ProfileLocked);
    }
    if was_attached {
        verify_store(data_root, true)?;
        normalize_paths(&root(data_root), profile)?;
    }
    if exists(&original)? {
        ensure_directory(&original)?;
    }
    let runtime_attached = original.join(RUNTIME_ATTACHED);
    check_file(&runtime_attached)?;
    if exists(&runtime_attached)? {
        let runtime = profile.base.join(RUNTIME);
        ensure_directory(&runtime)?;
        move_private_databases(&root(data_root), &runtime)?;
        io(fs::remove_file(runtime_attached))?;
    }
    let managed_config = original.join(MANAGED_CONFIG);
    check_file(&managed_config)?;
    if exists(&managed_config)? {
        let mut config = config(profile)?;
        if config
            .get("sqlite_home")
            .and_then(toml_edit::Item::as_str)
            .map(Path::new)
            == Some(root(data_root).as_path())
        {
            config.remove("sqlite_home");
            write_config(profile, &config)?;
        }
        io(fs::remove_file(managed_config))?;
    }
    for name in DIRECTORIES {
        let link = profile.codex.join(name);
        let backup = original.join(name);
        if present_link(data_root, &profile.codex, name)? {
            // Removing a junction removes just the directory entry, never
            // the contents of the shared target.
            io(fs::remove_dir(&link))?;
        }
        if exists(&backup)? {
            ensure_directory(&backup)?;
            if exists(&link)? {
                return Err(Fault::Library);
            }
            io(fs::rename(backup, link))?;
        }
    }
    if exists(&original)? {
        io(fs::remove_dir(original))?;
    }
    Ok(())
}

fn attach(data_root: &Path, profile: &Profile, check: &impl Fn() -> Result<()>) -> Result<()> {
    let directory = root(data_root);
    let original = profile.base.join(ORIGINAL);
    ensure_directory(&original)?;
    for name in DIRECTORIES {
        check()?;
        let link = profile.codex.join(name);
        let target = directory.join(name);
        ensure_directory(&target)?;
        if exists(&link)? {
            ensure_directory(&link)?;
            let backup = original.join(name);
            if exists(&backup)? {
                return Err(Fault::Library);
            }
            io(fs::rename(&link, backup))?;
        }
        io(junction::create(&target, &link))?;
        if !is_managed_link(data_root, &profile.codex, &link)? {
            return Err(Fault::Library);
        }
    }
    check()?;
    let runtime = profile.base.join(RUNTIME);
    ensure_directory(&runtime)?;
    mark(&original.join(RUNTIME_ATTACHED))?;
    // Codex uses the same SQLite directory for several auxiliary stores.
    // Keep each account's auxiliary databases with its private profile.
    move_private_databases(&runtime, &directory)?;
    let mut config = config(profile)?;
    if config.get("sqlite_home").is_none() {
        mark(&original.join(MANAGED_CONFIG))?;
        config["sqlite_home"] = toml_edit::value(directory.to_str().ok_or(Fault::Library)?);
        write_config(profile, &config)?;
    }
    if !ready(data_root, profile)? {
        return Err(Fault::Library);
    }
    Ok(())
}

pub fn prepare(
    data_root: &Path,
    private_home: Option<&Path>,
    members: &[Profile],
    all_profiles: &[Profile],
    target: Option<&Profile>,
    check: impl Fn() -> Result<()>,
) -> Result<()> {
    // The manager launches only one official instance. Complete recovery
    // of an interrupted attachment before any account opens this library.
    for profile in all_profiles {
        check()?;
        detach(data_root, profile)?;
    }
    let Some(target) = target else { return Ok(()) };
    let directory = root(data_root);
    preflight(data_root, target)?;
    if !exists(&directory)? {
        for profile in all_profiles {
            let marker = profile.base.join(MIGRATED);
            check_file(&marker)?;
            if exists(&marker)? {
                return Err(Fault::Library);
            }
        }
    }
    ensure_directory(&directory)?;
    library::check_destination(&directory)?;
    let checkpoint = |phase| {
        if phase == ImportCheckpoint::BeforeCommit && !target.released()? {
            return Err(Fault::ProfileLocked);
        }
        check()
    };
    for profile in members {
        profile.check()?;
        let marker = profile.base.join(MIGRATED);
        check_file(&marker)?;
        if !exists(&marker)? && library::initialized(&profile.codex)? {
            if !profile.released()? {
                return Err(Fault::ProfileLocked);
            }
            library::import_into(&profile.codex, &directory, &directory, checkpoint)?;
            mark(&marker)?;
        }
    }
    if let Some(home) = private_home {
        let marker = directory.join(DEFAULT_MIGRATED);
        check_file(&marker)?;
        if !exists(&marker)? && library::initialized(home)? {
            library::import_into(home, &directory, &directory, checkpoint)?;
            mark(&marker)?;
        }
    }
    // Old private databases stay in place. This marker also covers a new
    // profile whose first run starts with the central databases directly.
    verify_store(data_root, true)?;
    mark(&target.base.join(MIGRATED))?;
    if !target.released()? {
        return Err(Fault::ProfileLocked);
    }
    attach(data_root, target, &check)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use uuid::Uuid;

    #[test]
    fn interrupted_attach_restores_private_directories_and_can_retry() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        fs::create_dir(home.join("profiles")).unwrap();
        let profile = Profile::new(home, Uuid::new_v4());
        profile.create().unwrap();
        let private = profile.codex.join("sessions");
        fs::create_dir(&private).unwrap();
        fs::write(private.join("private.jsonl"), "original transcript").unwrap();
        let calls = Cell::new(0);
        let profiles = std::slice::from_ref(&profile);
        assert_eq!(
            prepare(home, None, profiles, profiles, Some(&profile), || {
                calls.set(calls.get() + 1);
                if calls.get() == 3 {
                    Err(Fault::Changed)
                } else {
                    Ok(())
                }
            }),
            Err(Fault::Changed)
        );
        assert!(attached(home, &profile).unwrap());
        assert!(!ready(home, &profile).unwrap());
        assert!(!private.join("private.jsonl").exists());
        detach(home, &profile).unwrap();
        assert_eq!(
            fs::read_to_string(private.join("private.jsonl")).unwrap(),
            "original transcript"
        );

        fs::write(
            profile.codex.join("config.toml"),
            "# keep this\nmodel = \"test\"\n",
        )
        .unwrap();
        prepare(home, None, profiles, profiles, Some(&profile), || Ok(())).unwrap();
        assert!(ready(home, &profile).unwrap());
        let common = root(home).join("sessions");
        fs::write(common.join("shared.jsonl"), "shared transcript").unwrap();
        detach(home, &profile).unwrap();
        assert!(common.join("shared.jsonl").is_file());
        assert!(!private.join("shared.jsonl").exists());
        assert_eq!(
            fs::read_to_string(profile.codex.join("config.toml")).unwrap(),
            "# keep this\nmodel = \"test\"\n"
        );

        let outside = home.join("outside");
        fs::create_dir(&outside).unwrap();
        junction::create(&outside, profile.codex.join("archived_sessions")).unwrap();
        assert!(detach(home, &profile).is_err());
        assert!(outside.is_dir());
    }

    #[test]
    fn an_existing_library_must_not_reopen_after_catalog_loss() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        fs::create_dir(home.join("profiles")).unwrap();
        let profile = Profile::new(home, Uuid::new_v4());
        profile.create().unwrap();
        let common = root(home);
        ensure_directory(&common).unwrap();
        let catalog = common.join("state_5.sqlite");
        {
            let db = Connection::open(&catalog).unwrap();
            db.execute_batch("CREATE TABLE _sqlx_migrations(version INT); INSERT INTO _sqlx_migrations VALUES(64);").unwrap();
        }
        verify_store(home, true).unwrap();
        fs::rename(&catalog, common.join("saved-catalog.sqlite")).unwrap();
        let profiles = std::slice::from_ref(&profile);
        assert_eq!(
            prepare(home, None, profiles, profiles, Some(&profile), || Ok(())),
            Err(Fault::Library)
        );
        assert!(!catalog.exists());
        assert!(!attached(home, &profile).unwrap());
    }
}

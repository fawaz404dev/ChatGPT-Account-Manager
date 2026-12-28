use crate::model::{Fault, Result};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use uuid::Uuid;
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ADD_FILE, FILE_ADD_SUBDIRECTORY, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
};

const ELECTRON_LOCKS: &[&str] = &[
    "Default/Session Storage/LOCK",
    "Default/Local Storage/leveldb/LOCK",
    "Default/Partitions/codex-browser-app/Local Storage/leveldb/LOCK",
];
const CODEX_LOCKS: &[&str] = &[
    "sqlite/codex.db",
    "sqlite/codex.db-wal",
    "sqlite/codex.db-shm",
];

pub struct Profile {
    pub base: PathBuf,
    pub electron: PathBuf,
    pub codex: PathBuf,
    id: Uuid,
}

fn plain(path: &Path, directory: bool) -> Result<()> {
    let meta = fs::symlink_metadata(path).map_err(|_| Fault::Profile)?;
    if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || (directory && !meta.is_dir())
        || (!directory && !meta.is_file())
    {
        return Err(Fault::Profile);
    }
    Ok(())
}

pub fn ensure_directory(path: &Path) -> Result<()> {
    if !path.try_exists().map_err(|_| Fault::Profile)? {
        fs::create_dir(path).map_err(|_| Fault::Profile)?;
    }
    plain(path, true)
}

pub fn check_file(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta)
            if meta.is_file() && meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0 =>
        {
            Ok(())
        }
        Ok(_) => Err(Fault::Profile),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(Fault::Storage),
    }
}

impl Profile {
    pub fn new(root: &Path, id: Uuid) -> Self {
        let base = root.join("profiles").join(id.to_string());
        Self {
            electron: base.join("electron"),
            codex: base.join("codex"),
            base,
            id,
        }
    }

    pub fn create(&self) -> Result<()> {
        plain(self.base.parent().unwrap(), true)?;
        fs::create_dir(&self.base).map_err(|_| Fault::Profile)?;
        let mut marker = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(self.base.join(".manager-profile"))
            .map_err(|_| Fault::Profile)?;
        marker
            .write_all(self.id.to_string().as_bytes())
            .map_err(|_| Fault::Profile)?;
        marker.sync_all().map_err(|_| Fault::Profile)?;
        self.finish_creation()
    }

    pub fn finish_creation(&self) -> Result<()> {
        self.check_marker()?;
        ensure_directory(&self.electron)?;
        ensure_directory(&self.codex)?;
        self.validate_access()
    }

    pub fn check(&self) -> Result<()> {
        self.check_marker()?;
        plain(&self.electron, true)?;
        plain(&self.codex, true)
    }

    fn check_marker(&self) -> Result<()> {
        let profiles = self.base.parent().unwrap();
        plain(profiles.parent().unwrap(), true)?;
        plain(profiles, true)?;
        plain(&self.base, true)?;
        let marker = self.base.join(".manager-profile");
        plain(&marker, false)?;
        if fs::metadata(&marker).map_err(|_| Fault::Profile)?.len() != 36
            || fs::read_to_string(marker).map_err(|_| Fault::Profile)? != self.id.to_string()
        {
            return Err(Fault::Profile);
        }
        Ok(())
    }

    pub fn validate_access(&self) -> Result<()> {
        self.check()?;
        for dir in [&self.electron, &self.codex] {
            let handle = OpenOptions::new()
                .access_mode(FILE_ADD_FILE | FILE_ADD_SUBDIRECTORY)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
                .open(dir)
                .map_err(|_| Fault::Profile)?;
            if handle
                .metadata()
                .map_err(|_| Fault::Profile)?
                .file_attributes()
                & FILE_ATTRIBUTE_REPARSE_POINT
                != 0
            {
                return Err(Fault::Profile);
            }
        }
        self.validate_tree()
    }

    pub fn initialized(&self) -> bool {
        let default = self.electron.join("Default");
        [
            default.join("Local Storage"),
            default.join("Session Storage"),
            self.codex.join("sqlite"),
        ]
        .iter()
        .all(|p| plain(p, true).is_ok())
    }

    pub fn released(&self) -> Result<bool> {
        self.check()?;
        Ok(Self::locks_released(&self.electron, ELECTRON_LOCKS)?
            && Self::locks_released(&self.codex, CODEX_LOCKS)?)
    }

    pub fn electron_locked(&self) -> Result<bool> {
        self.check()?;
        Ok(!Self::locks_released(&self.electron, ELECTRON_LOCKS)?)
    }

    fn locks_released(root: &Path, files: &[&str]) -> Result<bool> {
        // Exclusive sharing probes the lock without reading or writing its contents.
        for lock in files {
            let lock = root.join(lock);
            if !lock.try_exists().map_err(|_| Fault::Profile)? {
                continue;
            }
            plain(&lock, false)?;
            match OpenOptions::new()
                .read(true)
                .share_mode(0)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
                .open(lock)
            {
                Ok(_) => (),
                Err(e) if matches!(e.raw_os_error(), Some(32 | 33)) => return Ok(false),
                Err(_) => return Err(Fault::Profile),
            }
        }
        Ok(true)
    }

    fn validate_tree(&self) -> Result<()> {
        // ChatGPT uses a "latest" junction to a sibling in its plugin cache.
        // Resolve the directory name once and never walk through the junction.
        let mut dirs = vec![self.base.clone()];
        while let Some(dir) = dirs.pop() {
            for entry in fs::read_dir(&dir).map_err(|_| Fault::Profile)? {
                let entry = entry.map_err(|_| Fault::Profile)?;
                let meta = entry.metadata().map_err(|_| Fault::Profile)?;
                if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                    if dir == self.codex
                        && crate::shared_library::is_managed_link(
                            self.base.parent().unwrap().parent().unwrap(),
                            &self.codex,
                            &entry.path(),
                        )?
                    {
                        continue;
                    }
                    if meta.file_attributes() & FILE_ATTRIBUTE_DIRECTORY == 0
                        || entry.file_name() != "latest"
                        || !dir.starts_with(self.codex.join("plugins").join("cache"))
                    {
                        return Err(Fault::Profile);
                    }
                    let target = entry.path().canonicalize().map_err(|_| Fault::Profile)?;
                    let parent = dir.canonicalize().map_err(|_| Fault::Profile)?;
                    if target.parent() != Some(&parent)
                        || target.file_name() == Some(&entry.file_name())
                    {
                        return Err(Fault::Profile);
                    }
                    plain(&target, true)?;
                    continue;
                }
                if meta.is_dir() {
                    dirs.push(entry.path());
                }
            }
        }
        self.check()
    }

    pub fn recycle(&self) -> Result<()> {
        self.validate_access()?;
        if !self.released()? {
            return Err(Fault::ProfileLocked);
        }
        crate::shared_library::detach(self.base.parent().unwrap().parent().unwrap(), self)?;
        trash::delete(&self.base).map_err(|_| Fault::Recycle)?;
        if self.base.try_exists().map_err(|_| Fault::Recycle)? {
            return Err(Fault::Recycle);
        }
        Ok(())
    }
}

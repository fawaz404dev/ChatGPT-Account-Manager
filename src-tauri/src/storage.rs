use crate::model::{
    Account, Fault, Language, Preferences, Result, Setup, Status, Theme, UsageSample, validate,
};
use crate::processes::Identity;
use crate::profiles::{Profile, check_file, ensure_directory};
use rusqlite::{Connection, OptionalExtension, params};
use std::path::{Path, PathBuf};
use std::{
    collections::HashSet,
    fs::{File, OpenOptions},
    os::windows::fs::OpenOptionsExt,
};
use uuid::Uuid;

impl From<rusqlite::Error> for Fault {
    fn from(_: rusqlite::Error) -> Self {
        Self::Storage
    }
}

pub struct Store {
    db: Connection,
    _registry_lock: File,
    pub root: PathBuf,
}

impl Store {
    #[cfg(test)]
    pub fn limit_pages_for_test(&self) {
        let pages: i64 = self
            .db
            .query_row("PRAGMA page_count", [], |r| r.get(0))
            .unwrap();
        self.db
            .pragma_update(None, "max_page_count", pages)
            .unwrap();
    }
    pub fn open(root: PathBuf) -> Result<Self> {
        ensure_directory(&root)?;
        ensure_directory(&root.join("profiles"))?;
        let lock = root.join(".manager.lock");
        check_file(&lock)?;
        let registry_lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .share_mode(0)
            .custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT)
            .open(lock)
            .map_err(|_| Fault::Storage)?;
        let path = root.join("registry.sqlite3");
        check_registry_files(&root, "registry.sqlite3")?;
        if !path.try_exists().map_err(|_| Fault::Storage)?
            && root
                .join("registry.backup.sqlite3")
                .try_exists()
                .map_err(|_| Fault::Storage)?
        {
            return Err(Fault::Storage);
        }
        let db = Connection::open(path)?;
        db.execute_batch(
            "PRAGMA foreign_keys = ON; PRAGMA synchronous = FULL; PRAGMA trusted_schema = OFF;",
        )?;
        let version: u32 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version == 0 && root.join("registry.backup.sqlite3").exists() {
            return Err(Fault::Storage);
        }
        match version {
            0 => db.execute_batch("BEGIN IMMEDIATE;
                CREATE TABLE accounts (
                    id TEXT PRIMARY KEY NOT NULL, name TEXT NOT NULL, email TEXT NOT NULL,
                    color INTEGER NOT NULL CHECK(color BETWEEN 0 AND 5),
                    position INTEGER NOT NULL, created INTEGER NOT NULL DEFAULT(unixepoch()),
                    opened INTEGER, archived INTEGER NOT NULL DEFAULT 0 CHECK(archived IN(0,1)),
                    deleting INTEGER NOT NULL DEFAULT 0 CHECK(deleting IN(0,1))
                ) STRICT;
                CREATE TABLE settings (
                    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
                    theme TEXT NOT NULL CHECK(theme IN ('system','light','dark')),
                    startup INTEGER NOT NULL, minimize INTEGER NOT NULL, close_tray INTEGER NOT NULL,
                    reopen INTEGER NOT NULL, reduced INTEGER NOT NULL, confirm INTEGER NOT NULL,
                    selected TEXT REFERENCES accounts(id) ON DELETE SET NULL
                ) STRICT;
                INSERT INTO settings VALUES(1,'system',0,0,1,0,0,1,NULL);
                PRAGMA user_version=1;
                COMMIT;")?,
            1..=5 => (),
            _ => return Err(Fault::Storage),
        }
        let integrity: String = db.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
        if integrity != "ok" {
            return Err(Fault::Storage);
        }
        if version < 2 {
            db.execute_batch("BEGIN IMMEDIATE;
                ALTER TABLE accounts ADD COLUMN setup TEXT NOT NULL DEFAULT 'required'
                    CHECK(setup IN('required','awaiting','confirmed','login'));
                ALTER TABLE accounts ADD COLUMN creating INTEGER NOT NULL DEFAULT 0 CHECK(creating IN(0,1));
                CREATE TABLE launches (
                    id TEXT PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE,
                    pid INTEGER NOT NULL CHECK(pid > 0), started INTEGER NOT NULL CHECK(started > 0)
                ) STRICT;
                PRAGMA user_version=2;
                COMMIT;")?;
        }
        if version < 3 {
            db.execute_batch(
                "BEGIN IMMEDIATE;
                ALTER TABLE accounts ADD COLUMN avatar_seed TEXT NOT NULL DEFAULT '';
                UPDATE accounts SET avatar_seed=lower(hex(randomblob(16)));
                PRAGMA user_version=3;
                COMMIT;",
            )?;
        }
        if version < 4 {
            db.execute_batch(
                "BEGIN IMMEDIATE;
                ALTER TABLE settings ADD COLUMN language TEXT NOT NULL DEFAULT 'en'
                    CHECK(language IN ('en','ar'));
                PRAGMA user_version=4;
                COMMIT;",
            )?;
        }
        if version < 5 {
            db.execute_batch(
                "BEGIN IMMEDIATE;
                ALTER TABLE settings ADD COLUMN usage_refresh_seconds INTEGER NOT NULL DEFAULT 0
                    CHECK(usage_refresh_seconds BETWEEN 0 AND 4294967295);
                PRAGMA user_version=5;
                COMMIT;",
            )?;
        }
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS linked_profiles(id TEXT PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE) STRICT;
            CREATE TABLE IF NOT EXISTS usage_samples (
            id TEXT PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE,
            sample TEXT NOT NULL
        ) STRICT;",
        )?;
        let store = Self {
            db,
            _registry_lock: registry_lock,
            root,
        };
        store.accounts()?;
        store.settings()?;
        store.recover()?;
        store.backup()?;
        Ok(store)
    }

    pub fn backup(&self) -> Result<()> {
        let path = self.root.join("registry.backup.sqlite3");
        check_registry_files(&self.root, "registry.backup.sqlite3")?;
        self.db
            .backup(rusqlite::MAIN_DB, path, rusqlite::backup::NO_PROGRESS)?;
        Ok(())
    }

    fn recover(&self) -> Result<()> {
        let mut creating = self
            .db
            .prepare("SELECT id FROM accounts WHERE creating=1")?;
        let ids = creating
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for raw in ids {
            let id = parse_id(&raw)?;
            let profile = self.profile(id);
            let result = match profile.base.try_exists() {
                Ok(false) => profile.create(),
                Ok(true) => profile.finish_creation(),
                Err(_) => Err(Fault::Profile),
            };
            if result.is_ok() {
                self.finish_creation(id)?;
            } else {
                log_error(&self.root, Fault::Registration);
            }
        }
        let mut query = self
            .db
            .prepare("SELECT id FROM accounts WHERE deleting=1")?;
        let ids = query
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for raw in ids {
            let id = parse_id(&raw)?;
            let exists = self
                .profile(id)
                .base
                .try_exists()
                .map_err(|_| Fault::Profile)?;
            self.finish_delete(id, !exists)?;
        }
        Ok(())
    }

    pub fn profile(&self, id: Uuid) -> Profile {
        Profile::new(&self.root, id)
    }

    pub fn link(&self, id: Uuid, enabled: bool) -> Result<()> {
        self.db.execute(
            if enabled {
                "INSERT OR IGNORE INTO linked_profiles VALUES(?)"
            } else {
                "DELETE FROM linked_profiles WHERE id=?"
            },
            [id.to_string()],
        )?;
        Ok(())
    }

    pub fn accounts(&self) -> Result<(Vec<Account>, Vec<Account>)> {
        let mut query = self.db.prepare(
            "SELECT a.id,a.name,a.email,a.color,a.archived,a.opened,a.setup,u.sample,a.avatar_seed,EXISTS(SELECT 1 FROM linked_profiles WHERE id=a.id)
             FROM accounts a LEFT JOIN usage_samples u ON a.id=u.id ORDER BY a.position,a.id",
        )?;
        let mut rows = query.query([])?;
        let mut active = vec![];
        let mut archived = vec![];
        while let Some(row) = rows.next()? {
            let account = Account {
                linked: row.get(9)?,
                id: parse_id(&row.get::<_, String>(0)?)?,
                name: row.get(1)?,
                email: row.get(2)?,
                color: row.get(3)?,
                avatar_seed: Uuid::parse_str(&row.get::<_, String>(8)?)
                    .map_err(|_| Fault::Storage)?,
                status: Status::Unknown,
                visible: false,
                last_opened: row.get(5)?,
                setup: match row.get::<_, String>(6)?.as_str() {
                    "required" => Setup::Required,
                    "awaiting" => Setup::AwaitingSignIn,
                    "confirmed" => Setup::UserConfirmed,
                    "login" => Setup::LoginRequired,
                    _ => return Err(Fault::Storage),
                },
                usage: row
                    .get::<_, Option<String>>(7)?
                    .and_then(|sample| serde_json::from_str(&sample).ok()),
            };
            validate(&account.name, &account.email, account.color).map_err(|_| Fault::Storage)?;
            if row.get::<_, bool>(4)? {
                archived.push(account);
            } else {
                active.push(account);
            }
        }
        Ok((active, archived))
    }

    pub fn settings(&self) -> Result<(Preferences, Option<Uuid>)> {
        let mut query = self.db.prepare("SELECT theme,startup,minimize,close_tray,reopen,reduced,confirm,selected,language,usage_refresh_seconds FROM settings WHERE singleton=1")?;
        let mut rows = query.query([])?;
        let r = rows.next()?.ok_or(Fault::Storage)?;
        let theme = match r.get::<_, String>(0)?.as_str() {
            "system" => Theme::System,
            "light" => Theme::Light,
            "dark" => Theme::Dark,
            _ => return Err(Fault::Storage),
        };
        let prefs = Preferences {
            theme,
            language: match r.get::<_, String>(8)?.as_str() {
                "en" => Language::En,
                "ar" => Language::Ar,
                _ => return Err(Fault::Storage),
            },
            launch_with_windows: r.get(1)?,
            minimize_to_tray: r.get(2)?,
            close_to_tray: r.get(3)?,
            reopen_last: r.get(4)?,
            reduce_motion: r.get(5)?,
            confirm_deletion: r.get(6)?,
            usage_refresh_seconds: r.get(9)?,
        };
        let selected = r
            .get::<_, Option<String>>(7)?
            .map(|s| parse_id(&s))
            .transpose()?;
        Ok((prefs, selected))
    }

    pub fn save(&self, prefs: &Preferences) -> Result<()> {
        let theme = match prefs.theme {
            Theme::System => "system",
            Theme::Light => "light",
            Theme::Dark => "dark",
        };
        let language = match prefs.language {
            Language::En => "en",
            Language::Ar => "ar",
        };
        self.db.execute("UPDATE settings SET theme=?,startup=?,minimize=?,close_tray=?,reopen=?,reduced=?,confirm=?,language=?,usage_refresh_seconds=? WHERE singleton=1",
            params![theme, prefs.launch_with_windows, prefs.minimize_to_tray, prefs.close_to_tray,
                prefs.reopen_last, prefs.reduce_motion, prefs.confirm_deletion, language, prefs.usage_refresh_seconds])?;
        Ok(())
    }

    pub fn add(&mut self, name: &str, email: &str, color: u8) -> Result<Uuid> {
        validate(name, email, color)?;
        let (name, email) = (name.trim(), email.trim());
        let id = Uuid::new_v4();
        let profile = self.profile(id);
        if profile.base.try_exists().map_err(|_| Fault::Profile)? {
            return Err(Fault::Profile);
        }
        self.db.execute(
            "INSERT INTO accounts(id,name,email,color,position,creating,avatar_seed)
            VALUES(?,?,?,?,(SELECT coalesce(max(position),0)+1 FROM accounts),1,?)",
            params![
                id.to_string(),
                name,
                email,
                color,
                Uuid::new_v4().to_string()
            ],
        )?;
        profile.create().map_err(|_| Fault::Registration)?;
        self.finish_creation(id).map_err(|_| Fault::Registration)?;
        Ok(id)
    }

    fn finish_creation(&self, id: Uuid) -> Result<()> {
        self.db.execute(
            "UPDATE accounts SET creating=0 WHERE id=?",
            [id.to_string()],
        )?;
        Ok(())
    }

    pub fn change_avatar(&self, id: Uuid) -> Result<()> {
        let changed = self.db.execute(
            "UPDATE accounts SET avatar_seed=? WHERE id=? AND archived=0 AND creating=0 AND deleting=0",
            params![Uuid::new_v4().to_string(), id.to_string()],
        )?;
        if changed != 1 {
            return Err(Fault::Stale);
        }
        Ok(())
    }

    pub fn record_launch(&self, id: Uuid, identity: Identity) -> Result<()> {
        self.db.execute(
            "INSERT INTO launches(id,pid,started) VALUES(?,?,?)
            ON CONFLICT(id) DO UPDATE SET pid=excluded.pid,started=excluded.started",
            params![id.to_string(), identity.pid, identity.created as i64],
        )?;
        Ok(())
    }

    pub fn owner(&self, id: Uuid) -> Result<Option<Identity>> {
        Ok(self
            .db
            .query_row(
                "SELECT pid,started FROM launches WHERE id=?",
                [id.to_string()],
                |r| {
                    Ok(Identity {
                        pid: r.get(0)?,
                        created: r.get::<_, i64>(1)? as u64,
                    })
                },
            )
            .optional()?)
    }

    pub fn owners(&self) -> Result<Vec<(Uuid, Identity)>> {
        let mut query = self.db.prepare("SELECT id,pid,started FROM launches")?;
        let mut rows = query.query([])?;
        let mut owners = Vec::new();
        while let Some(row) = rows.next()? {
            owners.push((
                parse_id(&row.get::<_, String>(0)?)?,
                Identity {
                    pid: row.get(1)?,
                    created: row.get::<_, i64>(2)? as u64,
                },
            ));
        }
        Ok(owners)
    }

    pub fn clear_launch(&self, id: Uuid) -> Result<()> {
        self.db
            .execute("DELETE FROM launches WHERE id=?", [id.to_string()])?;
        Ok(())
    }

    pub fn save_usage(&self, id: Uuid, usage: &UsageSample) -> Result<()> {
        let sample = serde_json::to_string(usage).map_err(|_| Fault::Storage)?;
        if self.db.execute(
            "INSERT INTO usage_samples(id,sample)
            SELECT id,? FROM accounts WHERE id=? AND archived=0 AND deleting=0
            ON CONFLICT(id) DO UPDATE SET sample=excluded.sample",
            params![sample, id.to_string()],
        )? != 1
        {
            return Err(Fault::Stale);
        }
        Ok(())
    }

    pub fn set_login(&mut self, id: Uuid, confirmed: bool) -> Result<()> {
        let setup = if confirmed { "confirmed" } else { "login" };
        let tx = self.db.transaction()?;
        if tx.execute(
            "UPDATE accounts SET setup=? WHERE id=? AND archived=0 AND opened IS NOT NULL",
            params![setup, id.to_string()],
        )? != 1
        {
            return Err(Fault::Stale);
        }
        tx.execute("DELETE FROM usage_samples WHERE id=?", [id.to_string()])?;
        tx.commit()?;
        Ok(())
    }

    pub fn edit(&self, id: Uuid, name: &str, email: &str, color: u8) -> Result<()> {
        validate(name, email, color)?;
        let (name, email) = (name.trim(), email.trim());
        let changed = self.db.execute(
            "UPDATE accounts SET name=?,email=?,color=? WHERE id=? AND archived=0",
            params![name, email, color, id.to_string()],
        )?;
        if changed != 1 {
            return Err(Fault::Stale);
        }
        Ok(())
    }

    pub fn select(&mut self, id: Uuid) -> Result<()> {
        let tx = self.db.transaction()?;
        if tx.execute(
            "UPDATE accounts SET opened=unixepoch(),setup=CASE WHEN setup='required' THEN 'awaiting' ELSE setup END
                WHERE id=? AND archived=0 AND creating=0",
            [id.to_string()],
        )? != 1
        {
            return Err(Fault::Stale);
        }
        tx.execute(
            "UPDATE settings SET selected=? WHERE singleton=1",
            [id.to_string()],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn reorder(&mut self, ids: &[Uuid]) -> Result<()> {
        let (active, _) = self.accounts()?;
        let expected: HashSet<_> = active.iter().map(|a| a.id).collect();
        if ids.len() != expected.len() || ids.iter().copied().collect::<HashSet<_>>() != expected {
            return Err(Fault::Stale);
        }
        let tx = self.db.transaction()?;
        for (index, id) in ids.iter().enumerate() {
            tx.execute(
                "UPDATE accounts SET position=? WHERE id=?",
                params![index as i64, id.to_string()],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn archive(&mut self, id: Uuid, archive: bool) -> Result<()> {
        if !archive {
            self.profile(id).check()?;
        }
        let tx = self.db.transaction()?;
        if tx.execute(
            "UPDATE accounts SET archived=?,position=(SELECT max(position)+1 FROM accounts)
            WHERE id=? AND archived<>?",
            params![archive, id.to_string(), archive],
        )? != 1
        {
            return Err(Fault::Stale);
        }
        tx.execute(
            "UPDATE settings SET selected=NULL WHERE selected=?",
            [id.to_string()],
        )?;
        if archive {
            tx.execute("DELETE FROM linked_profiles WHERE id=?", [id.to_string()])?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn delete(&self, id: Uuid) -> Result<()> {
        let profile = self.profile(id);
        profile.check()?;
        if self.db.execute(
            "UPDATE accounts SET deleting=1 WHERE id=?",
            [id.to_string()],
        )? != 1
        {
            return Err(Fault::Stale);
        }
        let result = profile.recycle();
        self.finish_delete(id, result.is_ok())?;
        result
    }

    fn finish_delete(&self, id: Uuid, removed: bool) -> Result<()> {
        let sql = if removed {
            "DELETE FROM accounts WHERE id=? AND deleting=1"
        } else {
            "UPDATE accounts SET deleting=0 WHERE id=?"
        };
        self.db.execute(sql, [id.to_string()])?;
        Ok(())
    }
}

fn check_registry_files(root: &Path, name: &str) -> Result<()> {
    for suffix in ["", "-wal", "-shm", "-journal"] {
        check_file(&root.join(format!("{name}{suffix}")))?;
    }
    Ok(())
}

fn parse_id(raw: &str) -> Result<Uuid> {
    let id = Uuid::parse_str(raw).map_err(|_| Fault::Storage)?;
    if id.to_string() != raw || id.is_nil() {
        return Err(Fault::Storage);
    }
    Ok(id)
}

pub fn log_error(root: &Path, fault: Fault) {
    log_event(root, &format!("{fault:?}"));
}

pub fn log_event(root: &Path, event: &str) {
    use std::{
        fs::OpenOptions,
        io::Write,
        time::{SystemTime, UNIX_EPOCH},
    };
    let file = root.join("diagnostics.log");
    if check_file(&file).is_err() {
        return;
    }
    let rotate = file.metadata().is_ok_and(|m| m.len() > 128 * 1024);
    if let Ok(mut stream) = OpenOptions::new()
        .create(true)
        .write(true)
        .append(!rotate)
        .truncate(rotate)
        .open(file)
    {
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let _ = writeln!(stream, "{time} {event}");
    }
}

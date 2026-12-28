use crate::{
    model::{Fault, Result},
    profiles::{check_file, ensure_directory},
};
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde_json::Value;
use std::{
    fs,
    io::{Read, Seek, SeekFrom},
    path::{Component, Path, PathBuf},
};
use uuid::Uuid;
const FILES: [&str; 3] = [
    "state_5.sqlite",
    "thread_history_1.sqlite",
    ".codex-global-state.sqlite",
];
const CATALOG_SCHEMA: &str = include_str!("library_catalog_v64.sql");
const HISTORY_SCHEMA: &str = include_str!("library_history_v11.sql");
const PREFERENCES_SCHEMA: &str = "
    CREATE TABLE settings(
        scope TEXT NOT NULL, key TEXT NOT NULL, value TEXT NOT NULL,
        PRIMARY KEY(scope, key)
    ) WITHOUT ROWID;
    PRAGMA user_version=1;
";
const KEYS: [&str; 9] = [
    "local-projects",
    "project-order",
    "project-appearances",
    "pinned-project-ids",
    "sidebar-project-thread-orders",
    "thread-project-assignments",
    "thread-project-membership-host-ids",
    "projectless-thread-ids",
    "app-server-project-id-by-legacy-project-id-by-host",
];

// Only repair existing histories when both replicas describe the same projection.
// A newer or divergent revision is not evidence of missing data.
const PARTIAL_PROJECTIONS: &str = "
SELECT source.thread_id
FROM hist.thread_history_projection_state source
JOIN origin.threads catalog ON catalog.id = source.thread_id
JOIN h.thread_history_projection_state target ON target.thread_id = source.thread_id
WHERE source.items_revision <> ''
  AND source.items_revision = target.items_revision
  AND source.items_revision_byte_offset = target.items_revision_byte_offset
  AND source.next_rollout_byte_offset = target.next_rollout_byte_offset
  AND source.next_rollout_ordinal = target.next_rollout_ordinal
  AND (
      EXISTS (
        SELECT 1 FROM hist.thread_turns src WHERE src.thread_id = source.thread_id
          AND NOT EXISTS (
            SELECT 1 FROM h.thread_turns dst WHERE dst.thread_id=src.thread_id AND dst.turn_id=src.turn_id
          )
      ) OR EXISTS (
        SELECT 1 FROM hist.thread_items src WHERE src.thread_id = source.thread_id
          AND NOT EXISTS (
            SELECT 1 FROM h.thread_items dst WHERE dst.thread_id=src.thread_id
              AND dst.turn_id=src.turn_id AND dst.item_id=src.item_id
          )
      )
  )";

// Codex can assign a different ID to the same named project in each profile.
const PROJECT_MAP: &str = r"
CREATE TEMP TABLE project_map AS
WITH roots AS (
    SELECT project_id, position, lower(replace(path, char(92), '/')) AS path FROM main.project_roots
), incoming AS (
    SELECT project_id, position, lower(replace(path, char(92), '/')) AS path FROM origin.project_roots
)
SELECT source.id AS old_id, coalesce((
    SELECT target.id FROM main.projects target
    WHERE target.name = source.name
      AND EXISTS (SELECT 1 FROM incoming WHERE project_id = source.id)
      AND NOT EXISTS (
        SELECT position, path FROM incoming WHERE project_id = source.id
        EXCEPT SELECT position, path FROM roots WHERE project_id = target.id
      )
      AND NOT EXISTS (
        SELECT position, path FROM roots WHERE project_id = target.id
        EXCEPT SELECT position, path FROM incoming WHERE project_id = source.id
      )
    ORDER BY (target.id = source.id) DESC, target.id LIMIT 1
), source.id) AS new_id FROM origin.projects source;";

struct Continuation {
    id: String,
    incoming: PathBuf,
    local: PathBuf,
    planned_copy: Option<(u64, u64)>,
    update_projection: bool,
}

pub(crate) fn rollout_relative<'a>(home: &Path, raw: &'a str) -> Option<&'a Path> {
    let path = Path::new(raw.strip_prefix(r"\\?\").unwrap_or(raw));
    let relative = path.strip_prefix(home).ok()?;
    ((relative.starts_with("sessions") || relative.starts_with("archived_sessions"))
        && relative.extension().and_then(|ext| ext.to_str()) == Some("jsonl")
        && relative.components().all(|part| {
            matches!(part, Component::Normal(_))
                && !part.as_os_str().to_string_lossy().contains(':')
        }))
    .then_some(relative)
}

fn rollout_size(home: &Path, relative: &Path) -> Result<Option<u64>> {
    let mut dir = home.to_owned();
    for part in relative.parent().ok_or(Fault::Library)?.components() {
        dir.push(part);
        if !io(dir.try_exists())? {
            return Ok(None);
        }
        ensure_directory(&dir)?;
    }
    let path = home.join(relative);
    check_file(&path)?;
    match fs::metadata(path) {
        Ok(meta) => Ok(Some(meta.len())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(Fault::Library),
    }
}

fn is_complete_prefix(local: &Path, incoming: &Path, size: u64) -> Result<bool> {
    let mut source = io(fs::File::open(incoming))?;
    let source_size = io(source.metadata())?.len();
    if source_size == 0 || source_size < size {
        return Ok(false);
    }
    io(source.seek(SeekFrom::End(-1)))?;
    let mut end = [0; 1];
    io(source.read_exact(&mut end))?;
    if end[0] != b'\n' {
        return Ok(false);
    }
    if size == 0 {
        return Ok(true);
    }
    io(source.rewind())?;
    let mut target = io(fs::File::open(local))?;
    if io(target.metadata())?.len() != size {
        return Ok(false);
    }
    let mut left = [0; 64 * 1024];
    let mut right = [0; 64 * 1024];
    let mut remaining = size;
    while remaining > 0 {
        let count = remaining.min(left.len() as u64) as usize;
        io(target.read_exact(&mut left[..count]))?;
        io(source.read_exact(&mut right[..count]))?;
        if left[..count] != right[..count] {
            return Ok(false);
        }
        remaining -= count as u64;
        if remaining == 0 && left[count - 1] != b'\n' {
            return Ok(false);
        }
    }
    Ok(true)
}

fn continuations(
    db: &Connection,
    home: &Path,
    dst: &Path,
    check: &impl Fn(ImportCheckpoint) -> Result<()>,
) -> Result<Vec<Continuation>> {
    let mut query = db.prepare(
        "SELECT incoming.id, incoming.rollout_path, local.rollout_path,
                coalesce(a.next_rollout_byte_offset,-1), coalesce(b.next_rollout_byte_offset,-1),
                coalesce(a.next_rollout_ordinal,-1), coalesce(b.next_rollout_ordinal,-1),
                a.items_revision=b.items_revision
         FROM origin.threads incoming JOIN main.threads local ON local.id=incoming.id
         LEFT JOIN hist.thread_history_projection_state a ON a.thread_id=incoming.id
         LEFT JOIN h.thread_history_projection_state b ON b.thread_id=incoming.id",
    )?;
    let mut rows = query.query([])?;
    let mut result = Vec::new();
    while let Some(row) = rows.next()? {
        check(ImportCheckpoint::Working)?;
        let input: String = row.get(1)?;
        let output: String = row.get(2)?;
        let (Some(input), Some(output)) = (
            rollout_relative(home, &input),
            rollout_relative(dst, &output),
        ) else {
            continue;
        };
        let Some(size) = rollout_size(home, input)? else {
            continue;
        };
        if size == 0 {
            continue;
        }
        let local_size = rollout_size(dst, output)?;
        let (incoming_offset, local_offset, incoming_turn, local_turn): (i64, i64, i64, i64) =
            (row.get(3)?, row.get(4)?, row.get(5)?, row.get(6)?);
        let same_revision = row.get::<_, Option<bool>>(7)?.unwrap_or(false);
        let advances_projection = incoming_offset > local_offset || incoming_turn > local_turn;
        let compatible_projection = incoming_offset >= 0
            && incoming_offset as u64 <= size
            && incoming_offset >= local_offset
            && incoming_turn >= local_turn;
        let copied_size = local_size.unwrap_or(0);
        if size < copied_size
            || (size == copied_size && !(advances_projection && compatible_projection))
            || (copied_size == 0 && local_offset >= 0 && !same_revision)
        {
            continue;
        }
        let incoming = home.join(input);
        let local = dst.join(output);
        if is_complete_prefix(&local, &incoming, copied_size)? {
            result.push(Continuation {
                id: row.get(0)?,
                incoming,
                local,
                planned_copy: (size > copied_size).then_some((copied_size, size)),
                update_projection: compatible_projection && (advances_projection || same_revision),
            });
        }
    }
    Ok(result)
}

pub fn initialized(dir: &Path) -> Result<bool> {
    files_present(dir, &FILES)
}

fn files_present(dir: &Path, files: &[&str]) -> Result<bool> {
    if !io(dir.try_exists())? {
        return Ok(false);
    }
    ensure_directory(dir)?;
    for file in files {
        let file = dir.join(file);
        check_file(&file)?;
        if !io(file.try_exists())? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn remap_projects(value: Value, ids: &std::collections::HashMap<String, String>) -> Value {
    match value {
        Value::String(id) => Value::String(ids.get(&id).cloned().unwrap_or(id)),
        Value::Array(values) => {
            Value::Array(values.into_iter().map(|v| remap_projects(v, ids)).collect())
        }
        Value::Object(entries) => {
            let mut result: serde_json::Map<String, Value> = serde_json::Map::new();
            for (key, value) in entries {
                let key = ids.get(&key).cloned().unwrap_or(key);
                let value = remap_projects(value, ids);
                if let Some(existing) = result.get_mut(&key) {
                    combine(existing, value);
                } else {
                    result.insert(key, value);
                }
            }
            Value::Object(result)
        }
        other => other,
    }
}

fn combine(old: &mut Value, new: Value) {
    match (old, new) {
        (Value::Object(a), Value::Object(b)) => {
            for (k, v) in b {
                if let Some(x) = a.get_mut(&k) {
                    combine(x, v)
                } else {
                    a.insert(k, v);
                }
            }
        }
        (Value::Array(a), Value::Array(b)) => {
            for v in b {
                if !a.contains(&v) {
                    a.push(v)
                }
            }
        }
        _ => {}
    }
}
fn io<T>(r: std::io::Result<T>) -> Result<T> {
    r.map_err(|_| Fault::Library)
}
fn json(s: &str) -> Result<Value> {
    serde_json::from_str(s).map_err(|_| Fault::Library)
}
fn uri(p: &Path, mode: &str) -> Result<String> {
    let mut url = tauri::Url::from_file_path(p).map_err(|_| Fault::Library)?;
    url.set_query(Some(mode));
    Ok(url.to_string())
}
pub fn check_storage(dir: &Path) -> Result<()> {
    check_databases(dir, false)
}

pub fn check_destination(dir: &Path) -> Result<()> {
    check_databases(dir, true)
}

fn check_databases(dir: &Path, allow_missing: bool) -> Result<()> {
    fn check(dir: &Path, allow_missing: bool) -> Result<()> {
        if !dir.is_dir() {
            return Err(Fault::Library);
        }
        ensure_directory(dir)?;
        for (index, file) in FILES.iter().enumerate() {
            let path = dir.join(file);
            check_file(&path)?;
            let missing = !io(path.try_exists())?;
            for suffix in ["-wal", "-shm", "-journal"] {
                let sidecar = dir.join(format!("{file}{suffix}"));
                check_file(&sidecar)?;
                if missing && io(sidecar.try_exists())? {
                    return Err(Fault::Library);
                }
            }
            if missing && allow_missing {
                continue;
            }
            let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            conn.busy_timeout(std::time::Duration::from_millis(300))?;
            conn.execute_batch("PRAGMA trusted_schema=OFF;")?;
            let query = match index {
                0 | 1 => "SELECT max(version) FROM _sqlx_migrations",
                _ => {
                    conn.prepare("SELECT scope,key,value FROM settings LIMIT 0")?;
                    continue;
                }
            };
            let version: i64 = conn.query_row(query, [], |row| row.get(0))?;
            if version != [64, 11][index] {
                return Err(Fault::Library);
            }
        }
        check_file(&dir.join(".codex-global-state.json"))?;
        Ok(())
    }
    check(dir, allow_missing).map_err(|_| Fault::Library)
}

fn initialize_databases(
    home: &Path,
    destination: &Path,
    backup_root: &Path,
    check_exclusive: &impl Fn(ImportCheckpoint) -> Result<()>,
) -> Result<()> {
    for (index, (name, schema)) in FILES
        .into_iter()
        .zip([CATALOG_SCHEMA, HISTORY_SCHEMA, PREFERENCES_SCHEMA])
        .enumerate()
    {
        let destination = destination.join(name);
        if io(destination.try_exists())? {
            continue;
        }
        check_exclusive(ImportCheckpoint::Working)?;
        let dir = io(tempfile::tempdir_in(backup_root))?;
        let staged = dir.path().join(name);
        {
            let mut db = Connection::open(&staged)?;
            db.execute_batch("PRAGMA trusted_schema=OFF;")?;
            if index < 2 {
                db.execute("ATTACH ? AS source", [uri(&home.join(name), "mode=ro")?])?;
            }
            let tx = db.transaction()?;
            tx.execute_batch(schema)?;
            if index < 2 {
                // The bundled schemas reproduce the local databases. The only
                // rows needed from the source here are SQLx migration records.
                tx.execute_batch(
                    "INSERT INTO main._sqlx_migrations
                     SELECT version,description,installed_on,success,checksum,execution_time
                     FROM source._sqlx_migrations;",
                )?;
            }
            tx.commit()?;
        }
        io(io(fs::OpenOptions::new().write(true).open(&staged))?.sync_all())?;
        check_exclusive(ImportCheckpoint::Working)?;
        // A hard link publishes the complete database without replacing an
        // existing file if the official app created it in the meantime.
        io(fs::hard_link(&staged, destination))?;
    }
    Ok(())
}

fn preference_changes(
    db: &Connection,
    aliases: (&str, &str),
    mirror: &mut Value,
    project_ids: &std::collections::HashMap<String, String>,
) -> Result<Vec<(&'static str, String)>> {
    let (source, destination) = aliases;
    let mut changes = Vec::new();
    let mut read = db.prepare(&format!(
        "SELECT value FROM {source}.settings WHERE scope='global' AND key=?"
    ))?;
    let mut current = db.prepare(&format!(
        "SELECT value FROM {destination}.settings WHERE scope='global' AND key=?"
    ))?;
    for key in KEYS {
        let Some(input) = read
            .query_row([key], |row| row.get::<_, String>(0))
            .optional()?
        else {
            continue;
        };
        let input = remap_projects(json(&input)?, project_ids);
        let existing = current
            .query_row([key], |row| row.get::<_, String>(0))
            .optional()?
            .as_deref()
            .map(json)
            .transpose()?;
        let mut value = existing
            .clone()
            .or_else(|| mirror.get(key).cloned())
            .unwrap_or_else(|| input.clone());
        combine(&mut value, input);
        if existing.as_ref() != Some(&value) {
            changes.push((key, value.to_string()));
        }
        mirror[key] = value;
    }
    Ok(changes)
}

fn project_ids(db: &Connection) -> Result<std::collections::HashMap<String, String>> {
    Ok(db
        .prepare("SELECT old_id,new_id FROM project_map WHERE old_id != new_id")?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?)
}

#[derive(PartialEq, Eq)]
pub enum ImportCheckpoint {
    Working,
    BeforeCommit,
}

#[cfg(test)]
pub fn import(
    home: &Path,
    profile: &crate::profiles::Profile,
    check_exclusive: impl Fn(ImportCheckpoint) -> Result<()>,
) -> Result<()> {
    import_into(home, &profile.codex, &profile.base, |checkpoint| {
        if !profile.released()? {
            return Err(Fault::ProfileLocked);
        }
        check_exclusive(checkpoint)
    })
}

pub(crate) fn import_into(
    home: &Path,
    dst: &Path,
    backup_root: &Path,
    check_exclusive: impl Fn(ImportCheckpoint) -> Result<()>,
) -> Result<()> {
    check_exclusive(ImportCheckpoint::Working)?;
    ensure_directory(home)?;
    let save = backup_root.join(format!("before-import-{}", Uuid::new_v4()));

    check_storage(home)?;
    check_destination(dst)?;
    initialize_databases(home, dst, backup_root, &check_exclusive)?;
    let global = dst.join(".codex-global-state.json");
    let mirror_on_disk = if global.exists() {
        json(&io(fs::read_to_string(&global))?)?
    } else {
        serde_json::json!({})
    };
    if !mirror_on_disk.is_object() {
        return Err(Fault::Library);
    }
    // Detect preference-only changes, including a stale JSON mirror after a restart.
    {
        let db = Connection::open_with_flags(
            dst.join(FILES[0]),
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI,
        )?;
        db.execute_batch("PRAGMA trusted_schema=OFF;")?;
        for (alias, path) in [
            ("origin", home.join(FILES[0])),
            ("prefs", home.join(FILES[2])),
            ("p", dst.join(FILES[2])),
            ("hist", home.join(FILES[1])),
            ("h", dst.join(FILES[1])),
        ] {
            db.execute(&format!("ATTACH ? AS {alias}"), [uri(&path, "mode=ro")?])?;
        }
        db.execute_batch(PROJECT_MAP)?;
        let mut mirror = mirror_on_disk.clone();
        let preferences = preference_changes(&db, ("prefs", "p"), &mut mirror, &project_ids(&db)?)?;
        if preferences.is_empty()
            && mirror == mirror_on_disk
            && !db
                .prepare("SELECT id FROM origin.threads EXCEPT SELECT id FROM main.threads")?
                .exists([])?
            && !db
                .prepare("SELECT new_id FROM project_map EXCEPT SELECT id FROM main.projects")?
                .exists([])?
            && !db.prepare(PARTIAL_PROJECTIONS)?.exists([])?
            && continuations(&db, home, dst, &check_exclusive)?.is_empty()
        {
            return Ok(());
        }
    }
    check_exclusive(ImportCheckpoint::Working)?;
    io(fs::create_dir(&save))?;
    for file in FILES {
        let conn = Connection::open_with_flags(dst.join(file), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        conn.backup(
            rusqlite::MAIN_DB,
            save.join(file),
            rusqlite::backup::NO_PROGRESS,
        )?;
    }
    check_exclusive(ImportCheckpoint::Working)?;
    let mut db = Connection::open_with_flags(
        dst.join(FILES[0]),
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_URI,
    )?;
    db.execute_batch("PRAGMA trusted_schema=OFF;PRAGMA foreign_keys=ON;")?;
    for (i, alias) in ["origin", "hist", "prefs"].iter().enumerate() {
        db.execute(
            &format!("ATTACH ? AS {alias}"),
            [uri(&home.join(FILES[i]), "mode=ro")?],
        )?;
        if i > 0 {
            let out = if i == 1 { "h" } else { "p" };
            db.execute(
                &format!("ATTACH ? AS {out}"),
                [uri(&dst.join(FILES[i]), "mode=rw")?],
            )?;
        }
    }
    let tx = db.transaction()?;
    for (schema, expected) in [("main", 64), ("origin", 64), ("hist", 11), ("h", 11)] {
        let n: i64 = tx.query_row(
            &format!("SELECT max(version) FROM {schema}._sqlx_migrations"),
            [],
            |r| r.get(0),
        )?;
        if n != expected {
            return Err(Fault::Library);
        }
    }
    tx.execute_batch(PROJECT_MAP)?;
    let project_ids = project_ids(&tx)?;
    let advancing = continuations(&tx, home, dst, &check_exclusive)?;
    tx.execute_batch("PRAGMA defer_foreign_keys=ON;
 CREATE TEMP TABLE missing AS SELECT id FROM origin.threads EXCEPT SELECT id FROM main.threads;
 CREATE TEMP TABLE continued (id TEXT PRIMARY KEY, update_projection INTEGER NOT NULL);
 CREATE TEMP TABLE new_projects AS SELECT new_id AS id FROM project_map EXCEPT SELECT id FROM main.projects;
 INSERT INTO main.projects SELECT * FROM origin.projects WHERE id IN new_projects;
 INSERT INTO main.project_roots SELECT * FROM origin.project_roots WHERE project_id IN new_projects;
 INSERT INTO main.thread_sections SELECT * FROM origin.thread_sections WHERE id NOT IN (SELECT id FROM main.thread_sections);
 INSERT INTO main.threads SELECT * FROM origin.threads WHERE id IN missing;
 UPDATE main.threads SET project_id=(SELECT new_id FROM project_map WHERE old_id=threads.project_id)
 WHERE id IN missing AND project_id IN (SELECT old_id FROM project_map WHERE old_id != new_id);")?;
    for continuation in &advancing {
        tx.execute(
            "INSERT INTO continued VALUES(?,?)",
            (&continuation.id, continuation.update_projection),
        )?;
    }
    // Keep per-profile organization and ownership. Refresh only the saved activity
    // metadata that accompanies a verified continuation.
    tx.execute_batch(
        "UPDATE main.threads AS local
         SET (updated_at,updated_at_ms,recency_at,recency_at_ms,tokens_used,preview) =
             (SELECT source.updated_at,source.updated_at_ms,source.recency_at,source.recency_at_ms,
                     source.tokens_used,source.preview FROM origin.threads source WHERE source.id=local.id)
         WHERE local.id IN (SELECT id FROM continued);",
    )?;
    for t in [
        "thread_dynamic_tools",
        "thread_attachments",
        "thread_read_receipts",
    ] {
        tx.execute_batch(&format!(
            "INSERT INTO main.{t} SELECT * FROM origin.{t} WHERE thread_id IN missing"
        ))?;
    }
    tx.execute_batch(&format!(
        "CREATE TEMP TABLE missing_history AS SELECT id AS thread_id FROM missing
            UNION SELECT id FROM continued WHERE update_projection=1;
         CREATE TEMP TABLE partial_history AS {PARTIAL_PROJECTIONS};"
    ))?;
    for table in [
        "thread_realtime_items",
        "thread_items",
        "thread_turns",
        "thread_history_projection_state",
    ] {
        tx.execute_batch(&format!(
            "DELETE FROM h.{table} WHERE thread_id IN (SELECT id FROM continued WHERE update_projection=1)"
        ))?;
    }
    for (table, key, repair_partial) in [
        ("thread_turns", "thread_id,turn_id", true),
        ("thread_items", "thread_id,turn_id,item_id", true),
        ("thread_realtime_items", "thread_id,item_id", false),
        ("thread_history_projection_state", "thread_id", false),
    ] {
        check_exclusive(ImportCheckpoint::Working)?;
        let partial = if repair_partial {
            "OR thread_id IN partial_history"
        } else {
            ""
        };
        tx.execute_batch(&format!(
            "INSERT INTO h.{table} SELECT * FROM hist.{table}
             WHERE thread_id IN missing_history {partial} ON CONFLICT({key}) DO NOTHING"
        ))?;
    }
    let mut staged_rollouts = Vec::new();
    {
        let mut stmt =
            tx.prepare("SELECT id,rollout_path FROM main.threads WHERE id IN missing")?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            check_exclusive(ImportCheckpoint::Working)?;
            let id: String = row.get(0)?;
            let path: String = row.get(1)?;
            let rel = rollout_relative(home, &path).ok_or(Fault::Library)?;
            let src = home.join(rel);
            let target = dst.join(rel);
            if let Some(source_size) = rollout_size(home, rel)? {
                let mut b = dst.to_path_buf();
                for part in rel.parent().ok_or(Fault::Library)?.components() {
                    b.push(part);
                    ensure_directory(&b)?;
                }
                let current_size = rollout_size(dst, rel)?;
                if let Some(bytes) = current_size
                    && (bytes > source_size || !is_complete_prefix(&target, &src, bytes)?)
                {
                    return Err(Fault::Library);
                }
                if current_size != Some(source_size) {
                    let staging = save.join(format!("rollout-{}.tmp", Uuid::new_v4()));
                    if io(fs::copy(&src, &staging))? != source_size {
                        return Err(Fault::Changed);
                    }
                    io(io(fs::OpenOptions::new().write(true).open(&staging))?.sync_all())?;
                    staged_rollouts.push((staging, target.clone()));
                }
            }
            tx.execute(
                "UPDATE main.threads SET rollout_path=? WHERE id=?",
                (target.to_string_lossy().as_ref(), id),
            )?;
        }
    }
    for continuation in advancing {
        let Some((old_size, new_size)) = continuation.planned_copy else {
            continue;
        };
        check_exclusive(ImportCheckpoint::Working)?;
        let staging = save.join(format!("continued-{}.tmp", Uuid::new_v4()));
        if io(fs::copy(&continuation.incoming, &staging))? != new_size
            || (old_size == 0
                && continuation.local.exists()
                && io(fs::metadata(&continuation.local))?.len() != 0)
            || !is_complete_prefix(&continuation.local, &staging, old_size)?
        {
            return Err(Fault::Changed);
        }
        io(io(fs::OpenOptions::new().write(true).open(&staging))?.sync_all())?;
        let relative = continuation
            .local
            .strip_prefix(dst)
            .map_err(|_| Fault::Library)?;
        let mut parent = dst.to_path_buf();
        for component in relative.parent().ok_or(Fault::Library)?.components() {
            parent.push(component);
            ensure_directory(&parent)?;
        }
        if continuation.local.exists() {
            let backup = save.join(relative);
            io(fs::create_dir_all(backup.parent().ok_or(Fault::Library)?))?;
            io(fs::copy(&continuation.local, backup))?;
        }
        staged_rollouts.push((staging, continuation.local));
    }
    if global.exists() {
        io(fs::copy(&global, save.join(".codex-global-state.json")))?;
    }
    let mut mirror = mirror_on_disk;
    for (key, value) in preference_changes(&tx, ("prefs", "p"), &mut mirror, &project_ids)? {
        tx.execute(
            "INSERT INTO p.settings(scope,key,value) VALUES('global',?,?)
             ON CONFLICT(scope,key) DO UPDATE SET value=excluded.value",
            (key, value),
        )?;
    }
    for schema in ["main", "h", "p"] {
        if tx
            .prepare(&format!("PRAGMA {schema}.foreign_key_check"))?
            .exists([])?
        {
            return Err(Fault::Library);
        }
    }
    let tmp = save.join("merged.json");
    {
        use std::io::Write;
        let mut file = io(fs::File::create_new(&tmp))?;
        io(file.write_all(mirror.to_string().as_bytes()))?;
        io(file.sync_all())?;
    }
    check_exclusive(ImportCheckpoint::BeforeCommit)?;
    for (staging, target) in staged_rollouts {
        io(fs::rename(staging, target))?;
    }
    tx.commit()?;
    io(fs::rename(tmp, global))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profiles::Profile;
    #[test]
    fn merge_keeps_existing() {
        let mut a = serde_json::json!({"a":["one"],"b":1});
        combine(&mut a, serde_json::json!({"a":["one","two"],"b":2}));
        assert_eq!(a, serde_json::json!({"a":["one","two"],"b":1}));
    }
    #[test]
    fn projects_match_by_name_and_all_roots() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("
            ATTACH ':memory:' AS origin;
            CREATE TABLE projects(id TEXT, name TEXT);
            CREATE TABLE origin.projects(id TEXT, name TEXT);
            CREATE TABLE project_roots(project_id TEXT, position INT, path TEXT);
            CREATE TABLE origin.project_roots(project_id TEXT, position INT, path TEXT);
            INSERT INTO projects VALUES ('local','Studio');
            INSERT INTO origin.projects VALUES ('same','Studio'),('different','Studio'),('renamed','Other');
            INSERT INTO project_roots VALUES ('local',0,'C:/Projects/Studio');
            INSERT INTO origin.project_roots VALUES ('same',0,'c:/projects/studio'),
                ('different',0,'c:/projects/studio'),('different',1,'c:/other'),
                ('renamed',0,'c:/projects/studio');").unwrap();
        db.execute_batch(PROJECT_MAP).unwrap();
        let id = |id: &str| {
            db.query_row("SELECT new_id FROM project_map WHERE old_id=?", [id], |r| {
                r.get::<_, String>(0)
            })
            .unwrap()
        };
        assert_eq!(id("same"), "local");
        assert_eq!(id("different"), "different");
        assert_eq!(id("renamed"), "renamed");
        let ids = std::collections::HashMap::from([("same".to_string(), "local".to_string())]);
        assert_eq!(
            remap_projects(serde_json::json!({"same":["same","different"]}), &ids),
            serde_json::json!({"local":["local","different"]})
        );
    }

    #[test]
    fn checks_storage_without_creating_missing_databases() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(check_storage(dir.path()), Err(Fault::Library));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
        for (index, file) in FILES.iter().enumerate() {
            let conn = Connection::open(dir.path().join(file)).unwrap();
            if index < 2 {
                conn.execute_batch("CREATE TABLE _sqlx_migrations(version INTEGER);")
                    .unwrap();
                conn.execute("INSERT INTO _sqlx_migrations VALUES(?)", [[64, 11][index]])
                    .unwrap();
            } else {
                conn.execute_batch("CREATE TABLE settings(scope TEXT, key TEXT, value TEXT);")
                    .unwrap();
            }
        }
        assert_eq!(check_storage(dir.path()), Ok(()));
        let conn = Connection::open(dir.path().join(FILES[1])).unwrap();
        conn.execute("UPDATE _sqlx_migrations SET version=12", [])
            .unwrap();
        assert_eq!(check_storage(dir.path()), Err(Fault::Library));
    }

    fn empty_profile(root: &Path) -> Profile {
        let profile = Profile::new(root, Uuid::new_v4());
        profile.create().unwrap();
        profile
    }

    fn fixture_profile(root: &Path) -> Profile {
        let profile = empty_profile(root);
        for (index, (file, schema)) in FILES
            .into_iter()
            .zip([CATALOG_SCHEMA, HISTORY_SCHEMA, PREFERENCES_SCHEMA])
            .enumerate()
        {
            let conn = Connection::open(profile.codex.join(file)).unwrap();
            conn.execute_batch(schema).unwrap();
            if index < 2 {
                conn.execute(
                    "INSERT INTO _sqlx_migrations(version,description,success,checksum,execution_time)
                     VALUES(?,'fixture',1,X'01',0)",
                    [[64, 11][index]],
                )
                .unwrap();
            }
        }
        profile
    }

    const ROLLOUT: &str = "sessions/thread.jsonl";

    fn save_message(profile: &Profile, order: i64, message: &str) {
        save_message_to(&profile.codex, &profile.codex, order, message)
    }

    fn save_message_to(home: &Path, store: &Path, order: i64, message: &str) {
        use std::io::Write;
        let rollout = home.join(ROLLOUT);
        fs::create_dir_all(rollout.parent().unwrap()).unwrap();
        let mut file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&rollout)
            .unwrap();
        let payload = serde_json::json!({ "message": message }).to_string();
        writeln!(file, "{payload}").unwrap();
        let offset = file.metadata().unwrap().len() as i64;
        let catalog = Connection::open(store.join(FILES[0])).unwrap();
        catalog
            .execute(
                "INSERT OR IGNORE INTO projects(id,name,position,created_at_ms,updated_at_ms)
                 VALUES('project','Studio',0,0,0)",
                [],
            )
            .unwrap();
        catalog
            .execute(
                "INSERT INTO threads(id,rollout_path,project_id,created_at,updated_at,updated_at_ms,
                    recency_at,recency_at_ms,tokens_used,preview,source,model_provider,cwd,title,
                    sandbox_policy,approval_mode)
                 VALUES('thread',?1,'project',0,?2,?2,?2,?2,?2,?3,'vscode','openai','C:/Test',
                    'Fixture','{}','never')
                 ON CONFLICT(id) DO UPDATE SET updated_at=excluded.updated_at,
                    updated_at_ms=excluded.updated_at_ms, recency_at=excluded.recency_at,
                    recency_at_ms=excluded.recency_at_ms, tokens_used=excluded.tokens_used,
                    preview=excluded.preview, rollout_path=excluded.rollout_path",
                (rollout.to_str().unwrap(), order, message),
            )
            .unwrap();
        let history = Connection::open(store.join(FILES[1])).unwrap();
        let item = order.to_string();
        history
            .execute(
                "INSERT INTO thread_turns(thread_id,turn_id,rollout_ordinal,status)
                 VALUES('thread',?1,?2,'completed')",
                (&item, order),
            )
            .unwrap();
        history
            .execute(
                "INSERT INTO thread_items(thread_id,turn_id,item_id,rollout_ordinal,created_at_ms,item_json)
                 VALUES('thread',?1,?1,?2,?2,?3)",
                (&item, order, payload),
            )
            .unwrap();
        history
            .execute(
                "INSERT OR REPLACE INTO thread_history_projection_state VALUES('thread',?1,?2,?3,?1)",
                (offset, order, item),
            )
            .unwrap();
    }

    fn messages(profile: &Profile) -> Vec<String> {
        saved_messages(&profile.codex)
    }

    fn saved_messages(store: &Path) -> Vec<String> {
        let db = Connection::open(store.join(FILES[1])).unwrap();
        db.prepare(
            "SELECT json_extract(item_json,'$.message') FROM thread_items ORDER BY rollout_ordinal",
        )
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
    }

    #[test]
    fn shared_library_writes_to_one_store_and_restores_original_histories() {
        use crate::shared_library::{self, attached, prepare};
        let root = tempfile::tempdir().unwrap();
        let home = root.path();
        fs::create_dir(home.join("profiles")).unwrap();
        let profiles = [
            fixture_profile(home),
            fixture_profile(home),
            empty_profile(home),
        ];
        let [a, b, new] = &profiles;
        save_message(a, 1, "first message");
        save_message(a, 2, "selected branch");
        save_message(b, 1, "first message");
        save_message(b, 2, "preserved branch");
        fs::write(a.codex.join("auth.json"), "synthetic private file A").unwrap();
        fs::write(b.codex.join("auth.json"), "synthetic private file B").unwrap();

        prepare(home, None, &profiles, &profiles, Some(a), || Ok(())).unwrap();
        let shared = shared_library::root(home);
        assert!(attached(home, a).unwrap());
        a.validate_access().unwrap();
        assert_eq!(
            saved_messages(&shared),
            ["first message", "selected branch"]
        );

        save_message_to(&a.codex, &shared, 3, "added while A was active");
        fs::write(
            shared.join("memories_1.sqlite"),
            "synthetic private runtime A",
        )
        .unwrap();
        prepare(home, None, &profiles, &profiles, Some(b), || Ok(())).unwrap();
        assert!(!attached(home, a).unwrap());
        assert!(attached(home, b).unwrap());
        assert_eq!(messages(a), ["first message", "selected branch"]);
        assert_eq!(
            saved_messages(&shared),
            [
                "first message",
                "selected branch",
                "added while A was active"
            ]
        );
        assert_eq!(
            fs::read(b.codex.join(ROLLOUT)).unwrap(),
            fs::read(shared.join(ROLLOUT)).unwrap()
        );
        assert!(!shared.join("memories_1.sqlite").exists());
        save_message_to(&b.codex, &shared, 4, "added while B was active");
        let latest: Vec<_> = (5..=14).map(|n| format!("recent message {n}")).collect();
        for (index, message) in latest.iter().enumerate() {
            save_message_to(&b.codex, &shared, index as i64 + 5, message);
        }
        prepare(home, None, &profiles, &profiles, Some(a), || Ok(())).unwrap();
        assert_eq!(messages(b), ["first message", "preserved branch"]);
        assert_eq!(
            fs::read_to_string(shared.join("memories_1.sqlite")).unwrap(),
            "synthetic private runtime A"
        );
        assert_eq!(&saved_messages(&shared)[4..], latest);
        let catalog = Connection::open(shared.join(FILES[0])).unwrap();
        let rollout: String = catalog
            .query_row(
                "SELECT rollout_path FROM threads WHERE id='thread'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(Path::new(&rollout), shared.join(ROLLOUT));
        drop(catalog);

        prepare(home, None, &profiles, &profiles, Some(new), || Ok(())).unwrap();
        assert!(attached(home, new).unwrap());
        assert_eq!(&saved_messages(&shared)[4..], latest);
        assert!(!new.codex.join("auth.json").exists());
        prepare(home, None, &profiles, &profiles, None, || Ok(())).unwrap();
        assert!(!attached(home, new).unwrap());
        assert_eq!(
            fs::read_to_string(a.codex.join("auth.json")).unwrap(),
            "synthetic private file A"
        );
        assert_eq!(
            fs::read_to_string(b.codex.join("auth.json")).unwrap(),
            "synthetic private file B"
        );
        assert!(!shared.join("auth.json").exists());
    }

    #[test]
    fn first_open_imports_last_ten_messages_into_an_empty_profile() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir(root.path().join("profiles")).unwrap();
        let source = fixture_profile(root.path());
        let target = empty_profile(root.path());
        let expected: Vec<_> = (1..=12).map(|n| format!("saved message {n}")).collect();
        for (index, message) in expected.iter().enumerate() {
            save_message(&source, index as i64 + 1, message);
        }
        let source_prefs = Connection::open(source.codex.join(FILES[2])).unwrap();
        source_prefs
            .execute_batch(
                "INSERT INTO settings VALUES('global','project-order','[\"project\"]'),
                     ('global','unrelated-setting','\"private-source-preference\"');",
            )
            .unwrap();
        drop(source_prefs);
        assert_eq!(fs::read_dir(&target.codex).unwrap().count(), 0);
        assert_eq!(
            import(&source.codex, &target, |checkpoint| {
                if checkpoint == ImportCheckpoint::BeforeCommit {
                    Err(Fault::Changed)
                } else {
                    Ok(())
                }
            }),
            Err(Fault::Changed)
        );
        assert!(messages(&target).is_empty());
        assert!(!target.codex.join(ROLLOUT).exists());

        import(&source.codex, &target, |_| Ok(())).unwrap();
        assert_eq!(messages(&target), expected);
        assert_eq!(
            fs::read(target.codex.join(ROLLOUT)).unwrap(),
            fs::read(source.codex.join(ROLLOUT)).unwrap()
        );
        let catalog = Connection::open(target.codex.join(FILES[0])).unwrap();
        assert!(
            catalog
                .prepare("SELECT 1 FROM projects WHERE id='project'")
                .unwrap()
                .exists([])
                .unwrap()
        );
        let prefs = Connection::open(target.codex.join(FILES[2])).unwrap();
        assert_eq!(
            prefs
                .query_row("SELECT key FROM settings", [], |row| row
                    .get::<_, String>(0))
                .unwrap(),
            "project-order"
        );
        assert!(!target.codex.join("auth.json").exists());
    }

    #[test]
    fn imports_projects_and_resumes_saved_messages_across_linked_profiles() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir(root.path().join("profiles")).unwrap();
        let a = fixture_profile(root.path());
        let b = fixture_profile(root.path());
        fs::remove_file(b.codex.join(FILES[1])).unwrap();
        save_message(&a, 1, "original");

        assert!(!initialized(&b.codex).unwrap());
        import(&a.codex, &b, |_| Ok(())).unwrap();
        assert!(initialized(&b.codex).unwrap());
        assert_eq!(messages(&b), ["original"]);
        assert_eq!(
            fs::read(a.codex.join(ROLLOUT)).unwrap(),
            fs::read(b.codex.join(ROLLOUT)).unwrap()
        );

        save_message(&b, 2, "saved on B");
        Connection::open(b.codex.join(FILES[0]))
            .unwrap()
            .execute(
                "INSERT INTO projects(id,name,position,created_at_ms,updated_at_ms)
                 VALUES('latest','Fresh project',1,2,2)",
                [],
            )
            .unwrap();
        let old_rollout = fs::read(a.codex.join(ROLLOUT)).unwrap();
        assert_eq!(
            import(&b.codex, &a, |checkpoint| {
                if checkpoint == ImportCheckpoint::BeforeCommit {
                    Err(Fault::Changed)
                } else {
                    Ok(())
                }
            }),
            Err(Fault::Changed)
        );
        assert_eq!(messages(&a), ["original"]);
        assert_eq!(fs::read(a.codex.join(ROLLOUT)).unwrap(), old_rollout);

        import(&b.codex, &a, |_| Ok(())).unwrap();
        assert_eq!(messages(&a), ["original", "saved on B"]);
        assert_eq!(
            fs::read(a.codex.join(ROLLOUT)).unwrap(),
            fs::read(b.codex.join(ROLLOUT)).unwrap()
        );
        let catalog = Connection::open(a.codex.join(FILES[0])).unwrap();
        let summary: (i64, String) = catalog
            .query_row("SELECT recency_at_ms,preview FROM threads", [], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .unwrap();
        assert_eq!(summary, (2, "saved on B".into()));
        assert!(
            catalog
                .prepare("SELECT 1 FROM projects WHERE id='latest'")
                .unwrap()
                .exists([])
                .unwrap()
        );
        drop(catalog);
        let backups = fs::read_dir(&a.base).unwrap().count();
        import(&b.codex, &a, |_| Ok(())).unwrap();
        assert_eq!(fs::read_dir(&a.base).unwrap().count(), backups);

        save_message(&a, 3, "saved on A");
        save_message(&b, 3, "another branch");
        save_message(&b, 4, "branch continuation");
        import(&b.codex, &a, |_| Ok(())).unwrap();
        assert_eq!(messages(&a), ["original", "saved on B", "saved on A"]);
    }

    #[test]
    #[ignore = "Reads local Codex databases into a temporary profile without opening ChatGPT"]
    fn local_import() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir(root.path().join("profiles")).unwrap();
        let profile = Profile::new(root.path(), Uuid::new_v4());
        profile.create().unwrap();
        let home = std::env::home_dir().unwrap().join(".codex");
        let fixture = std::path::PathBuf::from(std::env::var_os("CAM_FIXTURE").unwrap());
        for f in FILES {
            fs::copy(fixture.join(f), profile.codex.join(f)).unwrap();
        }
        let stats = |dir: &Path| {
            let mut totals = vec![];
            for (i, t) in [
                (0, "threads"),
                (0, "projects"),
                (1, "thread_turns"),
                (1, "thread_items"),
                (2, "settings WHERE key='project-order'"),
            ] {
                let db = Connection::open_with_flags(
                    dir.join(FILES[i]),
                    OpenFlags::SQLITE_OPEN_READ_ONLY,
                )
                .unwrap();
                totals.push(
                    db.query_row(&format!("SELECT count(*) FROM {t}"), [], |r| {
                        r.get::<_, i64>(0)
                    })
                    .unwrap(),
                );
            }
            totals
        };
        let before = stats(&profile.codex);
        let original = stats(&home);
        println!("Before {before:?}, source {original:?}");
        import(&home, &profile, |_| Ok(())).unwrap();
        let first = stats(&profile.codex);
        println!("Imported {first:?}");
        assert!(first.iter().zip(&original).all(|(x, y)| x >= y));
        assert!(first.iter().zip(&before).all(|(x, y)| x >= y));
        assert!(!profile.codex.join("auth.json").exists());
        import(&home, &profile, |_| Ok(())).unwrap();
        assert_eq!(stats(&profile.codex), first);
        let second = Profile::new(root.path(), Uuid::new_v4());
        second.create().unwrap();
        for f in FILES {
            fs::copy(fixture.join(f), second.codex.join(f)).unwrap();
        }
        import(&profile.codex, &second, |_| Ok(())).unwrap();
        assert_eq!(stats(&second.codex), first);
        {
            // Simulate the index surviving an interrupted commit while a thread's
            // history projection and its messages never reached the history DB.
            let history = Connection::open(second.codex.join(FILES[1])).unwrap();
            history.execute_batch("PRAGMA foreign_keys=ON;").unwrap();
            let id: String = history.query_row(
                "SELECT thread_id FROM thread_items GROUP BY thread_id HAVING count(*) > 0 LIMIT 1",
                [], |row| row.get(0),
            ).unwrap();
            for table in [
                "thread_realtime_items",
                "thread_items",
                "thread_turns",
                "thread_history_projection_state",
            ] {
                history
                    .execute(&format!("DELETE FROM {table} WHERE thread_id=?"), [&id])
                    .unwrap();
            }
            let index = Connection::open(second.codex.join(FILES[0])).unwrap();
            assert!(
                index
                    .prepare("SELECT 1 FROM threads WHERE id=?")
                    .unwrap()
                    .exists([&id])
                    .unwrap()
            );
        }
        assert!(stats(&second.codex)[3] < first[3]);
        import(&profile.codex, &second, |_| Ok(())).unwrap();
        assert_eq!(stats(&second.codex), first);
        {
            // Remove one message while leaving the projection record intact.
            let history = Connection::open(second.codex.join(FILES[1])).unwrap();
            let (thread_id, turn_id, item_id): (String, String, String) = history
                .query_row(
                    "SELECT item.thread_id, item.turn_id, item.item_id
                 FROM thread_items item JOIN thread_history_projection_state projection
                 ON projection.thread_id=item.thread_id LIMIT 1",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )
                .unwrap();
            let revision: Option<String> = history
                .query_row(
                    "SELECT items_revision FROM thread_history_projection_state WHERE thread_id=?",
                    [&thread_id],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(
                history
                    .execute(
                        "DELETE FROM thread_items WHERE thread_id=? AND turn_id=? AND item_id=?",
                        (&thread_id, &turn_id, &item_id),
                    )
                    .unwrap(),
                1
            );
            history.execute(
                "UPDATE thread_history_projection_state SET items_revision='different-test-revision' WHERE thread_id=?",
                [&thread_id],
            ).unwrap();
            import(&profile.codex, &second, |_| Ok(())).unwrap();
            assert_eq!(stats(&second.codex)[3], first[3] - 1);
            history
                .execute(
                    "UPDATE thread_history_projection_state SET items_revision=? WHERE thread_id=?",
                    (&revision, &thread_id),
                )
                .unwrap();
            drop(history);
            // Simulate an instance appearing just before commit. The transaction must roll back.
            assert_eq!(
                import(&profile.codex, &second, |checkpoint| {
                    if checkpoint == ImportCheckpoint::BeforeCommit {
                        Err(Fault::Changed)
                    } else {
                        Ok(())
                    }
                }),
                Err(Fault::Changed)
            );
            assert_eq!(stats(&second.codex)[3], first[3] - 1);
            import(&profile.codex, &second, |_| Ok(())).unwrap();
            assert_eq!(stats(&second.codex), first);
            println!(
                "Recovered one missing message from a matching revision and kept a divergent revision unchanged"
            );
        }
        let mirror_file = second.codex.join(".codex-global-state.json");
        let before = fs::read_to_string(&mirror_file).unwrap();
        let mut stale = json(&before).unwrap();
        stale.as_object_mut().unwrap().remove("project-order");
        fs::write(&mirror_file, stale.to_string()).unwrap();
        import(&profile.codex, &second, |_| Ok(())).unwrap();
        let repaired = json(&fs::read_to_string(&mirror_file).unwrap()).unwrap();
        assert_eq!(
            repaired["project-order"],
            json(&before).unwrap()["project-order"]
        );
        let backups = fs::read_dir(&second.base).unwrap().count();
        import(&profile.codex, &second, |_| Ok(())).unwrap();
        assert_eq!(fs::read_dir(&second.base).unwrap().count(), backups);
        let merged =
            json(&fs::read_to_string(second.codex.join(".codex-global-state.json")).unwrap())
                .unwrap();
        println!(
            "Project order after linked import: {}",
            merged["project-order"].as_array().unwrap().len()
        );
        let db = Connection::open(second.codex.join(FILES[0])).unwrap();
        assert_eq!(
            db.query_row(
                "SELECT count(*) FROM threads WHERE rollout_path LIKE ?",
                [format!("{}%", home.display())],
                |row| row.get::<_, i64>(0)
            )
            .unwrap(),
            0
        );
        for file in FILES {
            let conn = Connection::open(second.codex.join(file)).unwrap();
            assert_eq!(
                conn.query_row("PRAGMA quick_check", [], |row| row.get::<_, String>(0))
                    .unwrap(),
                "ok"
            );
        }
    }
}

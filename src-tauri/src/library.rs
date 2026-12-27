use crate::{
    model::{Fault, Result},
    profiles::{Profile, check_file, ensure_directory},
};
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde_json::Value;
use std::{
    fs,
    path::{Component, Path},
};
use uuid::Uuid;
const FILES: [&str; 3] = [
    "state_5.sqlite",
    "thread_history_1.sqlite",
    ".codex-global-state.sqlite",
];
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

// SQLite commits each WAL database independently. A prior interruption may
// have committed the thread index while leaving its history database behind.
const MISSING_PROJECTIONS: &str = "
SELECT source.thread_id
FROM hist.thread_history_projection_state source
JOIN origin.threads catalog ON catalog.id = source.thread_id
WHERE NOT EXISTS (
    SELECT 1 FROM h.thread_history_projection_state target WHERE target.thread_id = source.thread_id
)";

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
    fn check(dir: &Path) -> Result<()> {
        if !dir.is_dir() {
            return Err(Fault::Library);
        }
        ensure_directory(dir)?;
        for (index, file) in FILES.iter().enumerate() {
            for suffix in ["", "-wal", "-shm", "-journal"] {
                check_file(&dir.join(format!("{file}{suffix}")))?;
            }
            let conn =
                Connection::open_with_flags(dir.join(file), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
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
    check(dir).map_err(|_| Fault::Library)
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

pub fn import(
    home: &Path,
    profile: &Profile,
    check_exclusive: impl Fn(ImportCheckpoint) -> Result<()>,
) -> Result<()> {
    check_exclusive(ImportCheckpoint::Working)?;
    if !profile.released()? || !home.is_dir() {
        return Err(Fault::ProfileLocked);
    }
    ensure_directory(home)?;
    let dst = &profile.codex;
    let save = profile
        .base
        .join(format!("before-import-{}", Uuid::new_v4()));

    check_storage(home)?;
    check_storage(dst)?;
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
            && !db.prepare(MISSING_PROJECTIONS)?.exists([])?
            && !db.prepare(PARTIAL_PROJECTIONS)?.exists([])?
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
    tx.execute_batch("PRAGMA defer_foreign_keys=ON;
 CREATE TEMP TABLE missing AS SELECT id FROM origin.threads EXCEPT SELECT id FROM main.threads;
 CREATE TEMP TABLE new_projects AS SELECT new_id AS id FROM project_map EXCEPT SELECT id FROM main.projects;
 INSERT INTO main.projects SELECT * FROM origin.projects WHERE id IN new_projects;
 INSERT INTO main.project_roots SELECT * FROM origin.project_roots WHERE project_id IN new_projects;
 INSERT INTO main.thread_sections SELECT * FROM origin.thread_sections WHERE id NOT IN (SELECT id FROM main.thread_sections);
 INSERT INTO main.threads SELECT * FROM origin.threads WHERE id IN missing;
 UPDATE main.threads SET project_id=(SELECT new_id FROM project_map WHERE old_id=threads.project_id)
 WHERE id IN missing AND project_id IN (SELECT old_id FROM project_map WHERE old_id != new_id);")?;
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
        "CREATE TEMP TABLE missing_history AS SELECT id AS thread_id FROM missing UNION {MISSING_PROJECTIONS};
         CREATE TEMP TABLE partial_history AS {PARTIAL_PROJECTIONS};"
    ))?;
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
    {
        let mut stmt =
            tx.prepare("SELECT id,rollout_path FROM main.threads WHERE id IN missing")?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            check_exclusive(ImportCheckpoint::Working)?;
            let id: String = row.get(0)?;
            let path: String = row.get(1)?;
            let normalized = path.strip_prefix(r"\\?\").unwrap_or(&path);
            let src = Path::new(normalized);
            let rel = src.strip_prefix(home).map_err(|_| Fault::Library)?;
            if !(rel.starts_with("sessions") || rel.starts_with("archived_sessions"))
                || rel.extension().and_then(|x| x.to_str()) != Some("jsonl")
                || rel.components().any(|x| {
                    !matches!(x, Component::Normal(_))
                        || x.as_os_str().to_string_lossy().contains(':')
                })
            {
                return Err(Fault::Library);
            }
            let target = dst.join(rel);
            if io(src.try_exists())? {
                let mut a = home.to_owned();
                let mut b = dst.clone();
                for part in rel.parent().ok_or(Fault::Library)?.components() {
                    a.push(part);
                    b.push(part);
                    ensure_directory(&a)?;
                    ensure_directory(&b)?;
                }
                check_file(src)?;
                check_file(&target)?;
                if !target.exists() {
                    let mut input = io(fs::File::open(src))?;
                    let staging = save.join(format!("rollout-{}.tmp", Uuid::new_v4()));
                    {
                        let mut output = io(fs::File::create_new(&staging))?;
                        io(std::io::copy(&mut input, &mut output))?;
                        io(output.sync_all())?;
                    }
                    io(fs::rename(staging, &target))?;
                } else if io(fs::read(src))? != io(fs::read(&target))? {
                    return Err(Fault::Library);
                }
            }
            tx.execute(
                "UPDATE main.threads SET rollout_path=? WHERE id=?",
                (target.to_string_lossy().as_ref(), id),
            )?;
        }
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
    if !profile.released()? {
        return Err(Fault::ProfileLocked);
    }
    check_exclusive(ImportCheckpoint::BeforeCommit)?;
    tx.commit()?;
    io(fs::rename(tmp, global))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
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

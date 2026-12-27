use super::*;
use crate::{
    model::{Language, Setup, Status},
    processes::{Identity, still_running},
    storage::Store,
};
use std::{
    fs,
    time::{Duration, Instant},
};

#[test]
fn only_one_registry_worker_can_own_the_root() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("Ownership");
    let db = Store::open(root.clone()).unwrap();
    assert!(matches!(Store::open(root.clone()), Err(Fault::Storage)));
    drop(db);
    assert!(Store::open(root).is_ok());
}

#[test]
fn schema_one_migration_retains_metadata_without_guessing_login() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Migration");
    let mut db = Store::open(root.clone()).unwrap();
    let id = db.add("Original", "", 2).unwrap();
    db.select(id).unwrap();
    drop(db);
    let raw = rusqlite::Connection::open(root.join("registry.sqlite3")).unwrap();
    raw.execute_batch(
        "DROP TABLE launches; ALTER TABLE accounts DROP COLUMN setup;
        ALTER TABLE accounts DROP COLUMN creating;
        ALTER TABLE accounts DROP COLUMN avatar_seed;
        ALTER TABLE settings DROP COLUMN language;
        ALTER TABLE settings DROP COLUMN usage_refresh_seconds; PRAGMA user_version=1;",
    )
    .unwrap();
    drop(raw);
    let restored = Store::open(root).unwrap();
    let account = &restored.accounts().unwrap().0[0];
    assert_eq!(account.id, id);
    assert_eq!(account.setup, Setup::Required);
    assert!(account.last_opened.is_some());
    assert_eq!(restored.settings().unwrap().1, Some(id));
    assert_eq!(restored.owner(id).unwrap(), None);
}

#[test]
fn schema_two_migration_assigns_avatars_to_existing_accounts() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Avatar migration");
    let mut db = Store::open(root.clone()).unwrap();
    let active_id = db.add("Active", "", 0).unwrap();
    let archived_id = db.add("Archived", "", 0).unwrap();
    db.archive(archived_id, true).unwrap();
    drop(db);
    let raw = rusqlite::Connection::open(root.join("registry.sqlite3")).unwrap();
    raw.execute_batch(
        "ALTER TABLE accounts DROP COLUMN avatar_seed;
        ALTER TABLE settings DROP COLUMN language;
        ALTER TABLE settings DROP COLUMN usage_refresh_seconds; PRAGMA user_version=2;",
    )
    .unwrap();
    drop(raw);

    let db = Store::open(root.clone()).unwrap();
    let (active, archived) = db.accounts().unwrap();
    let first = active[0].avatar_seed;
    let second = archived[0].avatar_seed;
    assert_eq!(active[0].id, active_id);
    assert_eq!(archived[0].id, archived_id);
    assert_ne!(first, active_id);
    assert_ne!(second, archived_id);
    assert_ne!(first, second);
    drop(db);

    let db = Store::open(root).unwrap();
    let (active, archived) = db.accounts().unwrap();
    assert_eq!(active[0].avatar_seed, first);
    assert_eq!(archived[0].avatar_seed, second);
}

#[test]
fn language_and_avatar_changes_persist_after_upgrading_schema_three() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Interface settings");
    let mut db = Store::open(root.clone()).unwrap();
    let id = db.add("العمل", "", 2).unwrap();
    db.add("Personal", "", 3).unwrap();
    let (before, _) = db.accounts().unwrap();
    drop(db);
    let raw = rusqlite::Connection::open(root.join("registry.sqlite3")).unwrap();
    raw.execute_batch(
        "ALTER TABLE settings DROP COLUMN language;
        ALTER TABLE settings DROP COLUMN usage_refresh_seconds; PRAGMA user_version=3;",
    )
    .unwrap();
    drop(raw);

    let db = Store::open(root.clone()).unwrap();
    let (mut prefs, _) = db.settings().unwrap();
    assert_eq!(prefs.language, Language::En);
    assert_eq!(db.accounts().unwrap().0, before);
    prefs.language = Language::Ar;
    db.save(&prefs).unwrap();
    db.change_avatar(id).unwrap();
    let (after, _) = db.accounts().unwrap();
    assert_ne!(after[0].avatar_seed, before[0].avatar_seed);
    assert_eq!(after[1], before[1]);
    drop(db);

    let mut db = Store::open(root).unwrap();
    assert_eq!(db.settings().unwrap().0.language, Language::Ar);
    assert_eq!(db.accounts().unwrap().0, after);
    db.archive(id, true).unwrap();
    assert_eq!(db.change_avatar(id), Err(Fault::Stale));
}

#[test]
fn schema_four_upgrade_keeps_preferences_and_persists_usage_interval() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Usage schedule");
    let db = Store::open(root.clone()).unwrap();
    let prefs = crate::model::Preferences {
        language: Language::Ar,
        close_to_tray: false,
        reduce_motion: true,
        ..Default::default()
    };
    db.save(&prefs).unwrap();
    drop(db);
    let raw = rusqlite::Connection::open(root.join("registry.sqlite3")).unwrap();
    raw.execute_batch(
        "ALTER TABLE settings DROP COLUMN usage_refresh_seconds; PRAGMA user_version=4;",
    )
    .unwrap();
    drop(raw);

    let db = Store::open(root.clone()).unwrap();
    assert_eq!(db.settings().unwrap().0, prefs);
    let prefs = crate::model::Preferences {
        usage_refresh_seconds: 35,
        ..prefs
    };
    db.save(&prefs).unwrap();
    drop(db);
    assert_eq!(Store::open(root).unwrap().settings().unwrap().0, prefs);
}

#[test]
fn incomplete_creation_resumes_only_with_an_owned_marker() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Creation");
    let mut db = Store::open(root.clone()).unwrap();
    let id = db.add("Partial", "", 0).unwrap();
    let other = db.add("Foreign", "", 1).unwrap();
    let partial = db.profile(id);
    let foreign = db.profile(other);
    fs::remove_dir(&partial.codex).unwrap();
    fs::write(foreign.base.join(".manager-profile"), id.to_string()).unwrap();
    drop(db);
    let raw = rusqlite::Connection::open(root.join("registry.sqlite3")).unwrap();
    raw.execute("UPDATE accounts SET creating=1", []).unwrap();
    drop(raw);
    let restored = Store::open(root).unwrap();
    assert_eq!(restored.accounts().unwrap().0.len(), 2);
    assert!(partial.check().is_ok());
    assert_eq!(foreign.check(), Err(Fault::Profile));
}

#[test]
fn session_reports_are_explicit_and_persist_independently() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Session");
    let mut db = Store::open(root.clone()).unwrap();
    let id = db.add("First", "", 2).unwrap();
    assert_eq!(db.set_login(id, true), Err(Fault::Stale));
    db.select(id).unwrap();
    assert_eq!(db.accounts().unwrap().0[0].setup, Setup::AwaitingSignIn);
    db.set_login(id, true).unwrap();
    db.edit(id, "Changed", "", 1).unwrap();
    drop(db);
    let mut db = Store::open(root.clone()).unwrap();
    assert_eq!(db.accounts().unwrap().0[0].setup, Setup::UserConfirmed);
    db.set_login(id, false).unwrap();
    drop(db);
    let db = Store::open(root).unwrap();
    assert_eq!(db.accounts().unwrap().0[0].setup, Setup::LoginRequired);
    assert!(db.profile(id).check().is_ok());
}

#[test]
fn usage_cache_survives_reopen_and_stays_with_its_profile() {
    use crate::model::{UsageCredits, UsageSample, UsageWindow};
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Cache");
    let mut db = Store::open(root.clone()).unwrap();
    let first = db.add("Same name", "", 0).unwrap();
    let second = db.add("Same name", "", 0).unwrap();
    db.select(first).unwrap();
    let sample = UsageSample {
        fetched_at: 1_798_320_000,
        primary: Some(UsageWindow {
            remaining_percent: 38,
            duration_minutes: Some(300),
            resets_at: None,
        }),
        secondary: None,
        credits: Some(UsageCredits {
            balance: Some("0".into()),
            has_credits: Some(false),
            unlimited: false,
        }),
    };
    db.save_usage(first, &sample).unwrap();
    drop(db);
    let mut db = Store::open(root).unwrap();
    let (accounts, _) = db.accounts().unwrap();
    assert_eq!(accounts[0].usage.as_ref(), Some(&sample));
    assert!(accounts[1].usage.is_none());
    assert_ne!(first, second);
    db.set_login(first, false).unwrap();
    assert!(db.accounts().unwrap().0[0].usage.is_none());
}

#[test]
fn locks_prevent_deletion_and_open_without_touching_content() {
    use std::os::windows::fs::OpenOptionsExt;
    let tmp = tempfile::tempdir().unwrap();
    let mut db = Store::open(tmp.path().join("Locked")).unwrap();
    let id = db.add("Locked", "", 0).unwrap();
    let profile = db.profile(id);
    let lock = profile.electron.join("Default/Session Storage/LOCK");
    fs::create_dir_all(lock.parent().unwrap()).unwrap();
    fs::write(&lock, b"test").unwrap();
    let handle = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&lock)
        .unwrap();
    assert!(!profile.released().unwrap());
    assert_eq!(db.delete(id), Err(Fault::ProfileLocked));
    assert_eq!(db.accounts().unwrap().0.len(), 1);
    drop(handle);
    assert_eq!(fs::read(&lock).unwrap(), b"test");
    assert!(profile.released().unwrap());
}

#[test]
fn missing_directory_and_bad_marker_block_switch_without_removing_data() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("Missing");
    let mut db = Store::open(root.clone()).unwrap();
    let id = db.add("Missing", "", 0).unwrap();
    let profile = db.profile(id);
    fs::remove_dir(&profile.codex).unwrap();
    drop(db);
    let mut manager =
        AccountManager::at(std::env::var_os("LOCALAPPDATA").unwrap().into(), root).unwrap();
    assert_eq!(manager.state.accounts[0].status, Status::Attention);
    assert_eq!(manager.state.selected, None);
    manager.execute(Action::Open { id }).unwrap();
    assert!(manager.refresh().contains(&Fault::Profile));
    assert!(manager.state.progress.is_none());
    assert_eq!(manager.state.failed_target, Some(id));
    assert_eq!(manager.state.accounts.len(), 1);
    assert!(!profile.codex.exists());
}

#[test]
fn switch_requests_cancel_and_keep_latest_without_spawning() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("Selection");
    let mut db = Store::open(root.clone()).unwrap();
    let ids = (0..50)
        .map(|_| db.add("Repeated", "", 2).unwrap())
        .collect::<Vec<_>>();
    drop(db);
    let mut manager = AccountManager::at(tmp.path().to_path_buf(), root).unwrap();
    for id in &ids {
        manager.execute(Action::Open { id: *id }).unwrap();
    }
    assert_eq!(manager.state.progress.unwrap().queued, Some(ids[49]));
    assert!(matches!(
        manager.execute(Action::Add {
            name: "Late".into(),
            email: String::new(),
            color: 1
        }),
        Err(Fault::Busy)
    ));
    manager.execute(Action::CancelSwitch).unwrap();
    assert!(manager.state.progress.is_none());
    assert!(manager.state.selected.is_none());
    assert!(
        manager
            .state
            .accounts
            .iter()
            .all(|a| a.status == Status::Closed)
    );
    assert!(manager.refresh().is_empty());
    assert!(
        manager
            .state
            .accounts
            .iter()
            .all(|a| a.last_opened.is_none())
    );
}

#[test]
fn stale_process_identity_is_not_accepted_even_with_a_live_pid() {
    let pid = std::process::id();
    assert!(!still_running(Identity { pid, created: 1 }).unwrap());
}

#[test]
fn registry_full_preserves_committed_data() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("Disk");
    let mut db = Store::open(root.clone()).unwrap();
    let id = db.add("First", "", 0).unwrap();
    db.limit_pages_for_test();
    let mut failed = false;
    for _ in 0..100 {
        if let Err(e) = db.add(
            &"a".repeat(64),
            &format!("{}@example.org", "x".repeat(215)),
            1,
        ) {
            assert_eq!(e, Fault::Storage);
            failed = true;
            break;
        }
    }
    assert!(failed);
    drop(db);
    let reopened = Store::open(root).unwrap();
    assert_eq!(reopened.accounts().unwrap().0[0].id, id);
    assert!(reopened.profile(id).check().is_ok());
}

#[test]
fn deadline_and_cancel_do_not_leave_loading() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("Timeout");
    let mut db = Store::open(root.clone()).unwrap();
    let id = db.add("Test", "", 1).unwrap();
    drop(db);
    let mut manager = AccountManager::at(tmp.path().to_path_buf(), root).unwrap();
    manager.execute(Action::Open { id }).unwrap();
    manager.set_test_deadline(Instant::now() - Duration::from_secs(1));
    assert!(manager.refresh().contains(&Fault::Timeout));
    assert!(manager.state.progress.is_none());
    assert_eq!(manager.state.failed_target, Some(id));
    assert_eq!(manager.state.selected, None);
}

#[test]
fn archiving_and_unlinking_commit_together() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(dir.path().join("Archive")).unwrap();
    let id = store.add("Linked", "", 1).unwrap();
    store.link(id, true).unwrap();
    store.select(id).unwrap();
    store.archive(id, true).unwrap();
    assert!(!store.accounts().unwrap().1[0].linked);
    assert_eq!(store.settings().unwrap().1, None);
    store.archive(id, false).unwrap();
    assert!(!store.accounts().unwrap().0[0].linked);
}

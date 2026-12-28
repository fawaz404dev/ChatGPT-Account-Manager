use super::*;
use crate::{
    model::{Preferences, Status},
    storage::Store,
};
use std::{fs, time::Instant};
use tempfile::TempDir;
use uuid::Uuid;

fn store() -> (TempDir, Store) {
    let tmp = tempfile::tempdir().unwrap();
    let store = Store::open(tmp.path().join("Test storage")).unwrap();
    (tmp, store)
}

#[test]
fn persists_order_selection_and_separate_profiles() {
    let (_tmp, mut db) = store();
    let a = db.add("Work", "", 0).unwrap();
    let b = db.add("Work", "work@example.org", 4).unwrap();
    assert_ne!(a, b);
    let (original, _) = db.accounts().unwrap();
    assert_ne!(original[0].avatar_seed, original[1].avatar_seed);
    assert_ne!(original[0].avatar_seed, a);
    assert_ne!(original[1].avatar_seed, b);
    let profile = db.profile(a);
    fs::write(profile.codex.join("marker"), b"test").unwrap();
    assert!(!db.profile(b).codex.join("marker").exists());
    db.edit(a, "文書 🔆", "", 1).unwrap();
    db.select(a).unwrap();
    assert_eq!(db.reorder(&[a, a]), Err(Fault::Stale));
    assert_eq!(db.reorder(&[a]), Err(Fault::Stale));
    db.reorder(&[b, a]).unwrap();
    let prefs = Preferences {
        theme: model::Theme::Dark,
        reduce_motion: true,
        ..Default::default()
    };
    db.save(&prefs).unwrap();
    let root = db.root.clone();
    drop(db);
    let mut db = Store::open(root).unwrap();
    let (active, _) = db.accounts().unwrap();
    assert_eq!(active.iter().map(|x| x.id).collect::<Vec<_>>(), [b, a]);
    assert_eq!(active[1].name, "文書 🔆");
    assert_eq!(active[0].avatar_seed, original[1].avatar_seed);
    assert_eq!(active[1].avatar_seed, original[0].avatar_seed);
    assert_eq!(db.settings().unwrap(), (prefs, Some(a)));
    db.archive(a, true).unwrap();
    assert_eq!(db.settings().unwrap().1, None);
    assert_eq!(db.accounts().unwrap().1[0].id, a);
    db.archive(a, false).unwrap();
    assert_eq!(db.accounts().unwrap().0[1].id, a);
    assert!(profile.codex.join("marker").exists());
}

#[test]
fn invalid_input_and_unowned_paths_fail_closed() {
    let (_tmp, mut db) = store();
    for name in ["", " ", "x\n", "a\u{202e}b"] {
        assert_eq!(db.add(name, "", 0), Err(Fault::InvalidDetails));
    }
    assert_eq!(db.add("Work", "invalid", 0), Err(Fault::InvalidDetails));
    assert_eq!(db.add("Work", "", 6), Err(Fault::InvalidDetails));
    let id = db.add("../work", "", 0).unwrap();
    let profile = db.profile(id);
    assert_eq!(profile.base.parent().unwrap(), db.root.join("profiles"));
    fs::write(profile.base.join(".manager-profile"), "wrong").unwrap();
    assert_eq!(db.delete(id), Err(Fault::Profile));
    assert!(profile.base.is_dir());
    assert_eq!(db.accounts().unwrap().0.len(), 1);
    assert!(db.delete(Uuid::new_v4()).is_err());
}

#[test]
fn interrupted_deletion_and_storage_corruption() {
    let (_tmp, mut db) = store();
    let a = db.add("A", "", 2).unwrap();
    let b = db.add("B", "", 3).unwrap();
    let root = db.root.clone();
    let path = root.join("registry.sqlite3");
    fs::rename(db.profile(b).base, root.join("moved")).unwrap();
    drop(db);
    let raw = rusqlite::Connection::open(&path).unwrap();
    raw.execute("UPDATE accounts SET deleting=1", []).unwrap();
    drop(raw);
    let db = Store::open(root.clone()).unwrap();
    assert_eq!(db.accounts().unwrap().0[0].id, a);
    drop(db);
    fs::write(&path, b"corrupt").unwrap();
    assert!(matches!(Store::open(root.clone()), Err(Fault::Storage)));
    assert_eq!(fs::read(&path).unwrap(), b"corrupt");
    fs::rename(&path, root.join("corrupt-copy")).unwrap();
    assert!(matches!(Store::open(root.clone()), Err(Fault::Storage)));
    fs::copy(root.join("registry.backup.sqlite3"), &path).unwrap();
    assert_eq!(Store::open(root).unwrap().accounts().unwrap().0[0].id, a);
}

#[test]
fn command_uses_child_only_paths() {
    let (_tmp, mut db) = store();
    let id = db.add("A", "", 2).unwrap();
    let p = db.profile(id);
    let shared = crate::shared_library::root(&db.root);
    let cmd = desktop::launch_command(std::path::Path::new("alias"), &p, Some(&shared));
    let env: std::collections::HashMap<_, _> = cmd.get_envs().collect();
    assert_eq!(
        env[std::ffi::OsStr::new("CODEX_HOME")],
        Some(p.codex.as_os_str())
    );
    assert_eq!(
        env[std::ffi::OsStr::new("CODEX_ELECTRON_USER_DATA_PATH")],
        Some(p.electron.as_os_str())
    );
    assert_eq!(
        env[std::ffi::OsStr::new("CODEX_SQLITE_HOME")],
        Some(shared.as_os_str())
    );
    assert_eq!(
        cmd.get_args().next().unwrap().to_string_lossy(),
        format!("--user-data-dir={}", p.electron.display())
    );
    assert_eq!(cmd.get_current_dir(), Some(p.base.as_path()));
}

#[test]
fn deletion_requires_confirmation() {
    let root = tempfile::tempdir().unwrap();
    let mut db = Store::open(root.path().join("ChatGPTAccountManager")).unwrap();
    let id = db.add("Test", "", 1).unwrap();
    drop(db);
    let mut manager = AccountManager::at(
        root.path().to_path_buf(),
        root.path().join("ChatGPTAccountManager"),
    )
    .unwrap();
    assert!(matches!(
        manager.execute(Action::Delete {
            id,
            confirmed: false
        }),
        Err(Fault::Stale)
    ));
    assert_eq!(manager.state.accounts.len(), 1);
    assert_eq!(manager.state.accounts[0].status, Status::Closed);
}

#[test]
fn profile_count_and_timing() {
    let (_tmp, mut db) = store();
    let mut count = 0;
    for n in [1, 2, 5, 10, 20, 50, 100, 250, 500] {
        let start = Instant::now();
        for _ in count..n {
            db.add("Example", "", 3).unwrap();
            db.backup().unwrap();
        }
        let add_time = start.elapsed();
        let start = Instant::now();
        let accounts = db.accounts().unwrap().0;
        for account in &accounts {
            db.profile(account.id).check().unwrap();
        }
        println!(
            "{n} profiles: batch create {add_time:?}, read and validate {:?}",
            start.elapsed()
        );
        assert_eq!(accounts.len(), n);
        let mut ids = accounts.iter().map(|a| a.id).collect::<Vec<_>>();
        ids.reverse();
        let start = Instant::now();
        db.reorder(&ids).unwrap();
        let reorder = start.elapsed();
        assert_eq!(db.accounts().unwrap().0[0].id, ids[0]);
        println!("reorder {n}: {reorder:?}");
        count = n;
    }
}

#[test]
#[ignore = "Uses the Windows Recycle Bin for a new, empty test profile"]
fn recycle_owned_profile() {
    let (_tmp, mut db) = store();
    let id = db.add("Retire", "", 0).unwrap();
    db.delete(id).unwrap();
    assert!(!db.profile(id).base.exists());
    assert!(db.accounts().unwrap().0.is_empty());
}

#[test]
#[ignore = "Starts real empty profiles sequentially and requests graceful shutdown"]
fn real_desktop() {
    use crate::model::{Phase, Setup};
    use std::time::Duration;
    let local = std::env::var_os("LOCALAPPDATA").unwrap().into();
    let root = tempfile::tempdir().unwrap().keep();
    let mut manager = AccountManager::at(local, root.clone()).unwrap();
    assert_eq!(manager.state.compatibility, None);
    println!("Test profiles: {}", root.display());

    fn finish(manager: &mut AccountManager) {
        let start = Instant::now();
        let mut prior = None;
        while let Some(progress) = manager.state.progress {
            if prior != Some(progress.phase) {
                println!("  {:?} after {:?}", progress.phase, start.elapsed());
                prior = Some(progress.phase);
            }
            assert!(start.elapsed() < Duration::from_secs(100));
            let faults = manager.refresh();
            if let Some(active) = manager.state.selected {
                assert!(manager.identity(active).is_some());
            }
            assert!(
                faults.is_empty(),
                "Switch failed in {:?}: {faults:?}",
                progress.phase
            );
            assert!(
                manager
                    .state
                    .accounts
                    .iter()
                    .filter(|a| a.status == Status::Running)
                    .count()
                    <= 1
            );
            std::thread::sleep(Duration::from_millis(160));
        }
    }
    let add = |name: &str| Action::Add {
        name: name.into(),
        email: String::new(),
        color: 1,
    };
    manager.execute(add("First")).unwrap();
    finish(&mut manager);
    let a = manager.state.selected.unwrap();
    assert_eq!(manager.state.accounts[0].setup, Setup::AwaitingSignIn);
    let first = manager.identity(a).unwrap();
    let profile = crate::profiles::Profile::new(&root, a);
    assert!(profile.initialized());
    assert!(!profile.released().unwrap());
    println!("A started, PID {}", first.pid);
    manager.execute(Action::Open { id: a }).unwrap();
    let focus_result = manager.refresh();
    assert!(focus_result.is_empty() || focus_result == [Fault::Focus]);
    if manager.state.progress.is_some() {
        finish(&mut manager);
    }
    assert_eq!(manager.identity(a), Some(first));
    assert!(matches!(
        manager.execute(Action::Delete {
            id: a,
            confirmed: true
        }),
        Err(Fault::Busy)
    ));
    drop(manager);
    let mut manager = AccountManager::at(
        std::env::var_os("LOCALAPPDATA").unwrap().into(),
        root.clone(),
    )
    .unwrap();
    assert_eq!(manager.state.selected, Some(a));
    manager.execute(add("Second")).unwrap();
    finish(&mut manager);
    let b = manager.state.selected.unwrap();
    assert_ne!(a, b);
    assert!(profile.released().unwrap());
    assert_eq!(manager.state.accounts[0].status, Status::Closed);
    let second = manager.identity(b).unwrap();
    assert!(!crate::processes::still_running(first).unwrap());
    assert!(manager.state.accounts[1].last_opened.is_some());
    println!("B started, PID {}", second.pid);
    manager.execute(Action::Open { id: a }).unwrap();
    let start = Instant::now();
    while manager.state.progress.unwrap().phase == Phase::Validating {
        assert!(start.elapsed() < Duration::from_secs(5));
        assert!(manager.refresh().is_empty());
    }
    assert_eq!(manager.state.progress.unwrap().phase, Phase::Closing);
    manager.execute(Action::CancelSwitch).unwrap();
    assert!(manager.state.progress.is_none());
    assert_eq!(manager.identity(b), Some(second));

    // A newer selection for the already open account supersedes the old
    // request even after the manager has entered Closing.
    manager.execute(Action::Open { id: a }).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while manager.state.progress.unwrap().phase == Phase::Validating {
        assert!(Instant::now() < deadline);
        assert!(manager.refresh().is_empty());
    }
    assert_eq!(manager.state.progress.unwrap().phase, Phase::Closing);
    manager.execute(Action::Open { id: b }).unwrap();
    assert!(manager.refresh().is_empty());
    assert_eq!(manager.state.progress.unwrap().phase, Phase::Validating);
    let faults = manager.refresh();
    assert!(faults.is_empty() || faults == [Fault::Focus]);
    if manager.state.progress.is_some() {
        finish(&mut manager);
    }
    assert_eq!(manager.identity(b), Some(second));
    assert!(crate::processes::still_running(second).unwrap());
    println!("Retargeted before closing B and preserved its process");
    for _ in 0..5 {
        manager.execute(Action::Open { id: a }).unwrap();
    }
    assert_eq!(manager.state.progress.unwrap().phase, Phase::Validating);
    finish(&mut manager);
    assert_eq!(manager.state.selected, Some(a));
    let reopened = manager.identity(a).unwrap();
    assert_ne!(reopened, first);
    assert_ne!(reopened, second);
    assert!(!crate::processes::still_running(second).unwrap());
    assert!(crate::profiles::Profile::new(&root, b).released().unwrap());
    println!("A reopened, PID {}", reopened.pid);
    manager.execute(Action::Open { id: b }).unwrap();
    finish(&mut manager);
    assert_eq!(manager.state.selected, Some(b));
    assert!(!crate::processes::still_running(reopened).unwrap());
    let second_b = manager.identity(b).unwrap();
    manager.execute(add("Third")).unwrap();
    finish(&mut manager);
    let c = manager.state.selected.unwrap();
    assert!(!crate::processes::still_running(second_b).unwrap());
    assert_ne!(a, c);
    assert_ne!(b, c);
    let third = manager.identity(c).unwrap();
    println!("C started, PID {}", third.pid);
    manager.execute(Action::Open { id: b }).unwrap();
    manager.execute(Action::Open { id: a }).unwrap();
    finish(&mut manager);
    assert_eq!(manager.state.selected, Some(a));
    assert!(!crate::processes::still_running(third).unwrap());
    assert!(crate::profiles::Profile::new(&root, c).released().unwrap());
    let final_a = manager.identity(a).unwrap();
    println!("A reopened after C, PID {}", final_a.pid);
    manager.execute(Action::Close { id: a }).unwrap();
    finish(&mut manager);
    assert!(profile.released().unwrap());
    assert_eq!(manager.state.selected, None);
    assert!(!crate::processes::still_running(final_a).unwrap());
    assert_eq!(manager.state.last_opened, Some(a));
    assert!(
        manager
            .state
            .accounts
            .iter()
            .all(|a| a.status == Status::Closed)
    );
    assert!(
        manager
            .state
            .accounts
            .iter()
            .all(|a| a.setup == Setup::AwaitingSignIn)
    );
    // A real, independently issued launch with the same profile argument is
    // observable, but the production manager must not adopt or shut it down.
    let local = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap());
    let alias = local
        .join("Microsoft/WindowsApps")
        .join(crate::desktop::FAMILY)
        .join("chatgpt-desktop.exe");
    let mut external = crate::desktop::launch_command(&alias, &profile, None)
        .spawn()
        .unwrap();
    let external_identity = crate::processes::Identity::from_child(&external).unwrap();
    let start = Instant::now();
    loop {
        manager.refresh();
        if manager.state.error == Some(Fault::Unowned) && manager.has_visible_window(a) {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(15));
        std::thread::sleep(Duration::from_millis(160));
    }
    assert_eq!(manager.identity(a), Some(external_identity));
    manager.execute(Action::Open { id: b }).unwrap();
    assert!(manager.refresh().contains(&Fault::Unowned));
    assert!(manager.state.progress.is_none());
    assert!(crate::processes::still_running(external_identity).unwrap());
    assert!(manager.identity(b).is_none());
    // Only the exact empty test process can stand in for the original profile.
    manager.simulate_original(external_identity);
    manager.refresh();
    assert!(manager.original_open());
    manager.execute(Action::Open { id: b }).unwrap();
    finish(&mut manager);
    assert!(!crate::processes::still_running(external_identity).unwrap());
    assert_eq!(manager.state.selected, Some(b));
    println!("Verified original shutdown and replacement with B");
    manager.execute(Action::Close { id: b }).unwrap();
    finish(&mut manager);
    // The external fixture must have exited naturally.

    let start = Instant::now();
    while crate::processes::still_running(external_identity).unwrap()
        || !profile.released().unwrap()
    {
        assert!(start.elapsed() < Duration::from_secs(15));
        std::thread::sleep(Duration::from_millis(160));
    }
    external.wait().unwrap();
    manager.refresh();
    println!("Ignored a real unmanaged launch that reused A's profile path");
    for id in [a, b, c] {
        let end = Instant::now() + Duration::from_secs(15);
        loop {
            match manager.execute(Action::Delete {
                id,
                confirmed: true,
            }) {
                Ok(_) => break,
                Err(Fault::Busy | Fault::Discovery | Fault::Recycle) if Instant::now() < end => {
                    std::thread::sleep(Duration::from_millis(400));
                    manager.refresh();
                }
                Err(error) => panic!("Confirmed recycling failed: {error:?}"),
            }
        }
    }
    assert!(manager.state.accounts.is_empty());
    println!("Released and recycled all three test profiles");
    drop(manager);
    fs::remove_dir(root.join("profiles")).unwrap();
    for name in [
        "registry.sqlite3",
        "registry.backup.sqlite3",
        "diagnostics.log",
        ".manager.lock",
    ] {
        fs::remove_file(root.join(name)).unwrap();
    }
    fs::remove_dir(root).unwrap();
}

#[test]
#[ignore = "Observe an already running default ChatGPT process without closing it"]
fn observe_default() {
    let mut scanner = crate::processes::Scanner::default();
    scanner.track_default = true;
    let root = tempfile::tempdir().unwrap();
    scanner.scan(root.path(), &[], &[]).unwrap();
    assert!(scanner.original.is_some());
    println!(
        "Verified packaged original PID {}",
        scanner.original.unwrap().pid
    );
}

#[test]
fn new_accounts_remain_registered_after_restart() {
    let (_tmp, mut db) = store();
    let a = db.add("One", "", 1).unwrap();
    let b = db.add("Two", "", 2).unwrap();
    let root = db.root.clone();
    drop(db);
    let db = Store::open(root).unwrap();
    assert_eq!(
        db.accounts()
            .unwrap()
            .0
            .iter()
            .map(|p| p.id)
            .collect::<Vec<_>>(),
        [a, b]
    );
}

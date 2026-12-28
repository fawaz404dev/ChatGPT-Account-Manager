#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod desktop;
mod library;
mod manager;
mod model;
mod processes;
mod profiles;
mod shared_library;
mod shutdown;
mod storage;
mod switching;
mod usage;
mod window;

use manager::Manager as AccountManager;
use model::{Action, Fault, Notice, Phase, Result, Snapshot};
use std::{
    sync::mpsc::{self, RecvTimeoutError},
    time::Instant,
};
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::oneshot;

struct Request {
    action: Action,
    reply: Option<oneshot::Sender<Result<Option<Notice>>>>,
}

struct Dispatcher(mpsc::Sender<Request>);

#[tauri::command]
async fn dispatch(action: Action, state: State<'_, Dispatcher>) -> Result<Option<Notice>> {
    let (sender, receiver) = oneshot::channel();
    state
        .0
        .send(Request {
            action,
            reply: Some(sender),
        })
        .map_err(|_| Fault::Storage)?;
    receiver.await.map_err(|_| Fault::Storage)?
}

fn publish(app: &AppHandle, snapshot: &Snapshot, previous: &Snapshot) {
    if previous.accounts != snapshot.accounts
        || previous.preferences != snapshot.preferences
        || previous.compatibility != snapshot.compatibility
        || previous.error != snapshot.error
        || previous.refreshing_usage != snapshot.refreshing_usage
    {
        window::update(app, snapshot);
    }
    let _ = app.emit("accounts", snapshot);
}

fn worker(app: AppHandle, rx: mpsc::Receiver<Request>) {
    let local = app.path().local_data_dir().map_err(|_| Fault::Storage);
    let mut manager = match local.and_then(AccountManager::new) {
        Ok(manager) => manager,
        Err(fault) => {
            for request in rx {
                if let Some(reply) = request.reply {
                    let _ = reply.send(Err(fault));
                }
            }
            return;
        }
    };
    let mut first_sync = true;
    let mut next_tick = Instant::now() + manager.interval();
    loop {
        let before = manager.state.clone();
        let request = if Instant::now() >= next_tick {
            Err(RecvTimeoutError::Timeout)
        } else {
            rx.recv_timeout(next_tick.saturating_duration_since(Instant::now()))
        };
        match request {
            Ok(Request { action, reply }) => {
                let sync = matches!(action, Action::Sync);
                let result = manager.execute(action);
                if sync && first_sync {
                    first_sync = false;
                    if manager.state.preferences.reopen_last
                        && !manager.original_open()
                        && manager.state.error.is_none()
                        && manager.state.selected.is_none()
                        && let Some(id) = manager.state.last_opened
                        && let Err(fault) = manager.execute(Action::Open { id })
                    {
                        let _ = app.emit("fault", fault);
                    }
                }
                if sync {
                    window::update(&app, &manager.state);
                }
                if sync || before != manager.state {
                    publish(&app, &manager.state, &before);
                }
                if (before.progress.is_none() && manager.state.progress.is_some())
                    || (before.refreshing_usage.is_none()
                        && manager.state.refreshing_usage.is_some())
                    || before.preferences.usage_refresh_seconds
                        != manager.state.preferences.usage_refresh_seconds
                {
                    next_tick = Instant::now() + manager.interval();
                }
                if let Some(reply) = reply {
                    let _ = reply.send(result);
                } else if let Err(fault) = result {
                    window::show(&app);
                    let _ = app.emit("fault", fault);
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                let faults = manager.refresh();
                next_tick = Instant::now() + manager.interval();
                if before != manager.state {
                    publish(&app, &manager.state, &before);
                }
                if before.progress.is_some_and(|progress| {
                    progress.phase == Phase::Verifying
                        && progress.target.is_some()
                        && progress.target == manager.state.selected
                }) && manager.state.progress.is_none()
                    && faults.is_empty()
                {
                    let _ = app.emit("notice", Notice::Opened);
                }
                for fault in faults {
                    let _ = app.emit("fault", fault);
                }
            }
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _| {
            if !args.iter().any(|arg| arg == "--startup") {
                window::show(app);
            }
        }))
        .invoke_handler(tauri::generate_handler![
            dispatch,
            window::tray_action,
            window::manager_ready,
            desktop::open_developer_link
        ])
        .setup(|app| {
            let (tx, rx) = mpsc::channel();
            app.manage(Dispatcher(tx));
            window::setup(app)?;
            let handle = app.handle().clone();
            std::thread::Builder::new()
                .name("account-manager".into())
                .spawn(move || worker(handle, rx))?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("The desktop window could not start");
}

#[cfg(test)]
mod recovery_tests;
#[cfg(test)]
mod tests;

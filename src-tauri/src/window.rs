use crate::{
    Dispatcher, Request,
    model::{Action, Fault, Language, Result, Snapshot},
};
use serde::Deserialize;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use tauri::{
    App, AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewWindow, WindowEvent,
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};
use uuid::Uuid;

const TITLE: &str = "ChatGPT Account Manager";
const TITLE_AR: &str = "مدير حسابات ChatGPT";
const TRAY: &str = "accounts";
const TRAY_MENU: &str = "tray-menu";

#[derive(Default)]
struct Behavior {
    start_hidden: bool,
    ready: AtomicBool,
    minimize: AtomicBool,
    close: AtomicBool,
    reading_usage: AtomicBool,
    rtl: AtomicBool,
    accounts: AtomicUsize,
}

pub fn show(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

fn toggle(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main")
        && window.is_visible().unwrap_or(false)
        && !window.is_minimized().unwrap_or(false)
        && window.hide().is_ok()
    {
        return;
    }
    show(app);
}

#[tauri::command]
pub fn manager_ready(window: WebviewWindow) {
    if window.label() == "main" {
        let app = window.app_handle();
        let behavior = app.state::<Behavior>();
        let show_at_launch = !behavior.start_hidden || app.tray_by_id(TRAY).is_none();
        if !behavior.ready.swap(true, Ordering::Relaxed) && show_at_launch {
            show(app);
        }
    }
}

fn show_tray_menu(app: &AppHandle, cursor: PhysicalPosition<f64>) -> tauri::Result<()> {
    let Some(window) = app.get_webview_window(TRAY_MENU) else {
        return Ok(());
    };
    let Some(monitor) = window
        .monitor_from_point(cursor.x, cursor.y)?
        .or(window.primary_monitor()?)
    else {
        return Ok(());
    };
    let behavior = app.state::<Behavior>();
    let area = monitor.work_area();
    let scale = monitor.scale_factor();
    let account_count = behavior.accounts.load(Ordering::Relaxed);
    let to_pixels = |logical: usize| (logical as f64 * scale).round() as u32;
    let width = to_pixels(310).min(area.size.width);
    let height = to_pixels(96 + account_count.min(6) * 46).min(area.size.height);
    let left = area.position.x;
    let top = area.position.y;
    let right = left + (area.size.width - width) as i32;
    let bottom = top + (area.size.height - height) as i32;
    let anchor = cursor.x as i32;
    let x = if behavior.rtl.load(Ordering::Relaxed) {
        anchor
    } else {
        anchor - width as i32
    };
    let y = cursor.y as i32 - height as i32 - to_pixels(4) as i32;
    window.set_position(PhysicalPosition::new(
        x.clamp(left, right),
        y.clamp(top, bottom),
    ))?;
    window.set_size(PhysicalSize::new(width, height))?;
    window.show()?;
    window.set_focus()
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
pub enum TrayAction {
    Show,
    Open { id: Uuid },
    Quit,
}

#[tauri::command]
pub fn tray_action(window: WebviewWindow, action: TrayAction) -> Result<()> {
    if window.label() != TRAY_MENU {
        return Err(Fault::Tray);
    }
    let app = window.app_handle();
    match action {
        TrayAction::Show => {
            window.hide().map_err(|_| Fault::Tray)?;
            show(app);
        }
        TrayAction::Open { id } => {
            window.hide().map_err(|_| Fault::Tray)?;
            app.state::<Dispatcher>()
                .0
                .send(Request {
                    action: Action::Open { id },
                    reply: None,
                })
                .map_err(|_| Fault::Storage)?;
        }
        TrayAction::Quit => {
            if app
                .state::<Behavior>()
                .reading_usage
                .load(Ordering::Relaxed)
            {
                return Err(Fault::UsageBusy);
            }
            app.exit(0);
        }
    }
    Ok(())
}

pub fn update(app: &AppHandle, snapshot: &Snapshot) {
    let behavior = app.state::<Behavior>();
    behavior
        .reading_usage
        .store(snapshot.refreshing_usage.is_some(), Ordering::Relaxed);
    behavior
        .accounts
        .store(snapshot.accounts.len(), Ordering::Relaxed);
    let rtl = snapshot.preferences.language == Language::Ar;
    let changed = behavior.rtl.swap(rtl, Ordering::Relaxed) != rtl;
    let title = if rtl { TITLE_AR } else { TITLE };
    if changed {
        for label in ["main", TRAY_MENU] {
            if let Some(window) = app.get_webview_window(label) {
                let _ = window.set_title(title);
            }
        }
    }
    let Some(tray) = app.tray_by_id(TRAY) else {
        behavior.minimize.store(false, Ordering::Relaxed);
        behavior.close.store(false, Ordering::Relaxed);
        let _ = app.emit("fault", Fault::Tray);
        return;
    };
    behavior
        .minimize
        .store(snapshot.preferences.minimize_to_tray, Ordering::Relaxed);
    behavior
        .close
        .store(snapshot.preferences.close_to_tray, Ordering::Relaxed);
    if changed {
        let _ = tray.set_tooltip(Some(title));
    }
}

pub fn setup(app: &App) -> tauri::Result<()> {
    app.manage(Behavior {
        start_hidden: std::env::args_os().any(|arg| arg == "--startup"),
        ..Default::default()
    });
    let window = app.get_webview_window("main").unwrap();
    let handle = app.handle().clone();
    window.on_window_event(move |event| {
        let behavior = handle.state::<Behavior>();
        let Some(window) = handle.get_webview_window("main") else {
            return;
        };
        match event {
            WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                if behavior.close.load(Ordering::Relaxed) && window.hide().is_ok() {
                    return;
                }
                if behavior.reading_usage.load(Ordering::Relaxed) {
                    let _ = handle.emit("fault", Fault::UsageBusy);
                } else {
                    handle.exit(0);
                }
            }
            WindowEvent::Resized(_)
                if behavior.minimize.load(Ordering::Relaxed)
                    && window.is_minimized().unwrap_or(false) =>
            {
                let _ = window.hide();
            }
            _ => {}
        }
    });
    if let Some(menu) = app.get_webview_window(TRAY_MENU) {
        let popup = menu.clone();
        menu.on_window_event(move |event| {
            if matches!(event, WindowEvent::Focused(false)) {
                let _ = popup.hide();
            }
        });
    }
    let icon = app.default_window_icon().unwrap().clone();
    let result = TrayIconBuilder::with_id(TRAY)
        .icon(icon)
        .tooltip(TITLE)
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button,
                button_state: MouseButtonState::Up,
                position,
                ..
            } = event
            {
                let app = tray.app_handle();
                match button {
                    MouseButton::Left => toggle(app),
                    MouseButton::Right if show_tray_menu(app, position).is_err() => {
                        show(app);
                        let _ = app.emit("fault", Fault::Tray);
                    }
                    _ => {}
                }
            }
        })
        .build(app);
    if result.is_err() {
        let _ = app.emit("fault", Fault::Tray);
    }
    Ok(())
}

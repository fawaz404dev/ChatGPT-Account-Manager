use crate::{
    model::{Fault, Result},
    profiles::Profile,
};
use std::{
    ffi::OsStr,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    ptr::{null, null_mut},
};
use windows_sys::{
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS},
        Storage::Packaging::Appx::{GetPackagePathByFullName, GetPackagesByPackageFamily},
        System::Registry::*,
        UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
    },
    core::{PCWSTR, w},
};

pub const FAMILY: &str = "OpenAI.Codex_2p2nqsd0c76g0";
pub const TESTED_VERSION: &str = "26.1218.6710.0";

pub struct Desktop {
    pub version: Option<String>,
    pub issue: Option<Fault>,
    alias: PathBuf,
    package: Option<String>,
}

fn wide(text: &OsStr) -> Vec<u16> {
    text.encode_wide().chain([0]).collect()
}

fn package_name() -> Result<String> {
    let family = wide(OsStr::new(FAMILY));
    let (mut count, mut length) = (0, 0);
    // The two calls size the buffers and then retrieve current-user registrations.
    let code = unsafe {
        GetPackagesByPackageFamily(
            family.as_ptr(),
            &mut count,
            null_mut(),
            &mut length,
            null_mut(),
        )
    };
    if code == ERROR_SUCCESS && count == 0 {
        return Err(Fault::Missing);
    }
    if code != ERROR_INSUFFICIENT_BUFFER {
        return Err(Fault::Discovery);
    }
    let mut entries = vec![null_mut(); count as usize];
    let mut buffer = vec![0u16; length as usize];
    let code = unsafe {
        GetPackagesByPackageFamily(
            family.as_ptr(),
            &mut count,
            entries.as_mut_ptr(),
            &mut length,
            buffer.as_mut_ptr(),
        )
    };
    if code != ERROR_SUCCESS {
        return Err(Fault::Discovery);
    }
    if count != 1 {
        return Err(Fault::Unsupported);
    }
    let name = String::from_utf16_lossy(
        &buffer[..buffer
            .iter()
            .position(|v| *v == 0)
            .ok_or(Fault::Discovery)?],
    );
    Ok(name)
}

impl Desktop {
    pub fn detect(local: &Path) -> Self {
        let alias = local
            .join("Microsoft")
            .join("WindowsApps")
            .join(FAMILY)
            .join("chatgpt-desktop.exe");
        let result = package_name();
        let version = result
            .as_ref()
            .ok()
            .and_then(|name| name.split('_').nth(1))
            .map(str::to_owned);
        let issue = match (result.as_ref(), version.as_deref()) {
            (Err(fault), _) => Some(*fault),
            (Ok(_), Some(TESTED_VERSION)) if alias.is_file() => None,
            (Ok(_), Some(TESTED_VERSION)) => Some(Fault::Alias),
            (Ok(_), _) => Some(Fault::Unsupported),
        };
        Self {
            version,
            issue,
            alias,
            package: result.ok(),
        }
    }

    pub fn launch(&self, profile: &Profile) -> Result<Child> {
        if let Some(fault) = self.issue {
            return Err(fault);
        }
        profile.check()?;
        launch_command(&self.alias, profile)
            .spawn()
            .map_err(|_| Fault::Launch)
    }

    pub fn usage_command(&self, profile: &Profile) -> Result<Command> {
        if let Some(fault) = self.issue {
            return Err(fault);
        }
        let package = wide(OsStr::new(self.package.as_deref().ok_or(Fault::Discovery)?));
        let mut size = 0;
        if unsafe { GetPackagePathByFullName(package.as_ptr(), &mut size, null_mut()) }
            != ERROR_INSUFFICIENT_BUFFER
            || size == 0
        {
            return Err(Fault::UsageUnavailable);
        }
        let mut install = vec![0u16; size as usize];
        if unsafe { GetPackagePathByFullName(package.as_ptr(), &mut size, install.as_mut_ptr()) }
            != ERROR_SUCCESS
            || size == 0
        {
            return Err(Fault::UsageUnavailable);
        }
        let path = PathBuf::from(String::from_utf16_lossy(&install[..size as usize - 1]))
            .join("app")
            .join("resources")
            .join("codex.exe");
        if !path.is_file() {
            return Err(Fault::UsageUnavailable);
        }
        let mut command = profile_command(&path, profile);
        command
            .args(["app-server", "--stdio"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .env("GIT_TERMINAL_PROMPT", "0");
        Ok(command)
    }
}

fn profile_command(executable: &Path, profile: &Profile) -> Command {
    let mut command = Command::new(executable);
    for (key, _) in std::env::vars_os() {
        let upper = key.to_string_lossy().to_ascii_uppercase();
        if [
            "CODEX_",
            "OPENAI_",
            "CHATGPT_",
            "ELECTRON_",
            "NODE_",
            "TAURI_",
            "WEBVIEW2_",
            "RUST_LOG",
        ]
        .iter()
        .any(|prefix| upper.starts_with(prefix))
        {
            command.env_remove(key);
        }
    }
    command
        .current_dir(&profile.base)
        .env("CODEX_HOME", &profile.codex);
    command
}

pub fn launch_command(alias: &Path, profile: &Profile) -> Command {
    let mut command = profile_command(alias, profile);
    let mut arg = std::ffi::OsString::from("--user-data-dir=");
    arg.push(&profile.electron);
    command
        .env("CODEX_ELECTRON_USER_DATA_PATH", &profile.electron)
        .arg(arg)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
}

pub fn download() -> Result<()> {
    open_external(w!("https://chatgpt.com/download/"))
        .then_some(())
        .ok_or(Fault::Install)
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DeveloperLink {
    Website,
    Email,
    WhatsApp,
}

#[tauri::command]
pub fn open_developer_link(window: tauri::WebviewWindow, link: DeveloperLink) -> bool {
    if window.label() != "main" {
        return false;
    }
    let target = match link {
        DeveloperLink::Website => w!("https://takwed.net/"),
        DeveloperLink::Email => w!("mailto:info@takwed.net"),
        DeveloperLink::WhatsApp => w!("https://wa.me/201111933193"),
    };
    open_external(target)
}

fn open_external(target: PCWSTR) -> bool {
    let status = unsafe {
        ShellExecuteW(
            null_mut(),
            w!("open"),
            target,
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    };
    status as isize > 32
}

pub fn startup(enable: bool) -> Result<()> {
    let mut key = null_mut();
    let path = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    let name = w!("ChatGPT Account Manager");
    let command = if enable {
        let exe = std::env::current_exe().map_err(|_| Fault::Startup)?;
        let mut arg = std::ffi::OsString::from("\"");
        arg.push(exe);
        arg.push("\" --startup");
        let value = wide(&arg);
        if value.len() > 260 {
            return Err(Fault::Startup);
        }
        Some(value)
    } else {
        None
    };
    // Only the current user's Run entry for this manager is writable.
    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, path, 0, KEY_SET_VALUE, &mut key) != ERROR_SUCCESS {
            return Err(Fault::Startup);
        }
        let status = if let Some(value) = command {
            RegSetValueExW(
                key,
                name,
                0,
                REG_SZ,
                value.as_ptr().cast(),
                (value.len() * 2) as u32,
            )
        } else {
            RegDeleteValueW(key, name)
        };
        RegCloseKey(key);
        if status != ERROR_SUCCESS && (enable || status != ERROR_FILE_NOT_FOUND) {
            return Err(Fault::Startup);
        }
    }
    Ok(())
}

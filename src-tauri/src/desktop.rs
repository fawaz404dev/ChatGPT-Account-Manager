use crate::{
    model::{Fault, Result},
    profiles::Profile,
};
use std::{
    ffi::{OsStr, OsString},
    mem::size_of,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    ptr::{null, null_mut},
};
use windows_sys::{
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS},
        Storage::Packaging::Appx::{
            FindPackagesByPackageFamily, GetPackagePathByFullName, PACKAGE_FILTER_HEAD,
        },
        System::Registry::*,
        UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
    },
    core::{PCWSTR, w},
};

pub const FAMILY: &str = "OpenAI.Codex_2p2nqsd0c76g0";

pub struct Desktop {
    pub version: Option<String>,
    pub issue: Option<Fault>,
    alias: PathBuf,
    package_root: Option<PathBuf>,
}

fn wide(text: &OsStr) -> Vec<u16> {
    text.encode_wide().chain([0]).collect()
}

fn package_name() -> Result<String> {
    let family = wide(OsStr::new(FAMILY));
    // A Store transaction can change registrations between sizing and reading.
    for _ in 0..3 {
        let (mut count, mut length) = (0, 0);
        let code = unsafe {
            FindPackagesByPackageFamily(
                family.as_ptr(),
                PACKAGE_FILTER_HEAD,
                &mut count,
                null_mut(),
                &mut length,
                null_mut(),
                null_mut(),
            )
        };
        if code == ERROR_SUCCESS && count == 0 {
            return Err(Fault::Missing);
        }
        if code != ERROR_INSUFFICIENT_BUFFER || count == 0 || length == 0 {
            return Err(Fault::Discovery);
        }
        let mut entries = vec![null_mut(); count as usize];
        let mut buffer = vec![0u16; length as usize];
        let code = unsafe {
            FindPackagesByPackageFamily(
                family.as_ptr(),
                PACKAGE_FILTER_HEAD,
                &mut count,
                entries.as_mut_ptr(),
                &mut length,
                buffer.as_mut_ptr(),
                null_mut(),
            )
        };
        if code == ERROR_INSUFFICIENT_BUFFER {
            continue;
        }
        if code != ERROR_SUCCESS {
            return Err(Fault::Discovery);
        }
        let names = entries
            .get(..count as usize)
            .ok_or(Fault::Discovery)?
            .iter()
            .map(|entry| {
                let offset = ((*entry as usize)
                    .checked_sub(buffer.as_ptr() as usize)
                    .ok_or(Fault::Discovery)?)
                    / size_of::<u16>();
                let units = buffer.get(offset..).ok_or(Fault::Discovery)?;
                let end = units
                    .iter()
                    .position(|unit| *unit == 0)
                    .ok_or(Fault::Discovery)?;
                String::from_utf16(&units[..end]).map_err(|_| Fault::Discovery)
            })
            .collect::<Result<Vec<_>>>()?;
        return newest_package(names);
    }
    Err(Fault::Discovery)
}

fn version_text(full_name: &str) -> Option<&str> {
    full_name.split('_').nth(1)
}

fn newest_package(names: Vec<String>) -> Result<String> {
    let mut versions = names
        .into_iter()
        .map(|name| {
            let version = version_text(&name)
                .ok_or(Fault::Discovery)?
                .split('.')
                .map(str::parse::<u16>)
                .collect::<std::result::Result<Vec<_>, _>>()
                .map_err(|_| Fault::Discovery)?;
            let numbers: [u16; 4] = version.try_into().map_err(|_| Fault::Discovery)?;
            Ok((numbers, name))
        })
        .collect::<Result<Vec<_>>>()?;
    versions.sort_unstable();
    versions.dedup();
    let (version, name) = versions.pop().ok_or(Fault::Missing)?;
    if versions.last().is_some_and(|(other, _)| *other == version) {
        return Err(Fault::Discovery);
    }
    Ok(name)
}

pub fn package_root(full_name: &[u16]) -> Result<PathBuf> {
    if full_name.last() != Some(&0) {
        return Err(Fault::Discovery);
    }
    let mut size = 0;
    if unsafe { GetPackagePathByFullName(full_name.as_ptr(), &mut size, null_mut()) }
        != ERROR_INSUFFICIENT_BUFFER
        || size == 0
    {
        return Err(Fault::Discovery);
    }
    let mut path = vec![0u16; size as usize];
    if unsafe { GetPackagePathByFullName(full_name.as_ptr(), &mut size, path.as_mut_ptr()) }
        != ERROR_SUCCESS
        || size < 2
    {
        return Err(Fault::Discovery);
    }
    Ok(PathBuf::from(OsString::from_wide(
        &path[..size as usize - 1],
    )))
}

pub fn desktop_executable(root: &Path) -> PathBuf {
    root.join("app").join("ChatGPT.exe")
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
            .and_then(|name| version_text(name))
            .map(str::to_owned);
        let root = result.and_then(|name| package_root(&wide(OsStr::new(&name))));
        let issue = match &root {
            Err(fault) => Some(*fault),
            Ok(path) if !desktop_executable(path).is_file() => Some(Fault::Unsupported),
            Ok(_) if !alias.is_file() => Some(Fault::Alias),
            Ok(_) => None,
        };
        Self {
            version,
            issue,
            alias,
            package_root: root.ok(),
        }
    }

    pub fn launch(&self, profile: &Profile, shared_library: &Path) -> Result<Child> {
        if let Some(fault) = self.issue {
            return Err(fault);
        }
        profile.check()?;
        launch_command(&self.alias, profile, Some(shared_library))
            .spawn()
            .map_err(|_| Fault::Launch)
    }

    pub fn usage_command(&self, profile: &Profile) -> Result<Command> {
        if let Some(fault) = self.issue {
            return Err(fault);
        }
        let path = self
            .package_root
            .as_ref()
            .ok_or(Fault::UsageUnavailable)?
            .join("app")
            .join("resources")
            .join("codex.exe");
        if !path.is_file() {
            return Err(Fault::UsageUnavailable);
        }
        let usage_state = profile.base.join("usage-state");
        crate::profiles::ensure_directory(&usage_state)?;
        let sqlite = toml_edit::Value::from(usage_state.to_str().ok_or(Fault::UsageUnavailable)?);
        let mut command = profile_command(&path, profile);
        command
            .args(["app-server", "--stdio"])
            .arg("-c")
            .arg(format!("sqlite_home={sqlite}"))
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

pub fn launch_command(alias: &Path, profile: &Profile, shared_library: Option<&Path>) -> Command {
    let mut command = profile_command(alias, profile);
    if let Some(directory) = shared_library {
        command.env("CODEX_SQLITE_HOME", directory);
    }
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

pub fn open_chatgpt_web() -> Result<()> {
    open_external(w!("https://chatgpt.com/"))
        .then_some(())
        .ok_or(Fault::Web)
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

#[cfg(test)]
mod package_tests {
    use super::*;

    fn name(version: &str) -> String {
        format!("OpenAI.Codex_{version}_x64__2p2nqsd0c76g0")
    }

    #[test]
    fn accepts_newer_store_builds_and_orders_versions_numerically() {
        let new = name("26.1218.14179.0");
        let old = name("26.1218.6710.0");
        assert_eq!(newest_package(vec![new.clone(), old]), Ok(new));
        let future = name("27.1.1.0");
        assert_eq!(newest_package(vec![future.clone()]), Ok(future));
    }

    #[test]
    fn reports_missing_and_ambiguous_registrations() {
        assert_eq!(newest_package(vec![]), Err(Fault::Missing));
        assert_eq!(newest_package(vec![name("unknown")]), Err(Fault::Discovery));
        let x64 = name("26.1218.14179.0");
        let other_arch = x64.replace("_x64_", "_arm64_");
        assert_eq!(newest_package(vec![x64, other_arch]), Err(Fault::Discovery));
    }
}

use crate::{
    desktop::{FAMILY, TESTED_VERSION},
    model::{Fault, Result},
    profiles::Profile,
};
use serde::Deserialize;
use std::{
    collections::HashMap,
    mem::size_of,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::{Path, PathBuf},
    thread,
    time::Duration,
};
use uuid::Uuid;
use windows_sys::Win32::{
    Foundation::{
        ERROR_NO_MORE_FILES, ERROR_SUCCESS, FILETIME, GetLastError, HWND, INVALID_HANDLE_VALUE,
        LocalFree, WAIT_OBJECT_0, WAIT_TIMEOUT,
    },
    Storage::Packaging::Appx::{
        GetPackageFamilyName, GetPackageFullName, GetPackagePathByFullName,
    },
    System::{
        Diagnostics::ToolHelp::*,
        Threading::{
            GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
            QueryFullProcessImageNameW, WaitForSingleObject,
        },
    },
    UI::{Shell::CommandLineToArgvW, WindowsAndMessaging::*},
};
use wmi::WMIConnection;

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ProcessRecord {
    process_id: u32,
    command_line: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Identity {
    pub pid: u32,
    pub created: u64,
}

impl Identity {
    pub fn from_child(child: &std::process::Child) -> Result<Self> {
        Ok(Self {
            pid: child.id(),
            created: creation_time(child.as_raw_handle())?,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Instance {
    pub identity: Identity,
    hwnd: Option<isize>,
    pub visible: bool,
}

impl Instance {
    #[cfg(test)]
    pub fn hidden_window_for_test(identity: Identity) -> Self {
        Self {
            identity,
            hwnd: Some(1),
            visible: false,
        }
    }

    pub fn has_window(self) -> bool {
        self.hwnd.is_some()
    }

    fn window(self) -> Result<HWND> {
        let hwnd = self.hwnd.ok_or(Fault::Ambiguous)? as HWND;
        let handle = process(self.identity.pid)?;
        if creation_time(handle.as_raw_handle())? != self.identity.created
            || !belongs_to_chatgpt(&handle)
            || owner(hwnd) != self.identity.pid
        {
            return Err(Fault::Ambiguous);
        }
        Ok(hwnd)
    }

    pub fn focus(self) -> Result<()> {
        let hwnd = self.window()?;
        // ShowWindowAsync also restores the hidden main window left by WM_CLOSE.
        unsafe {
            if IsIconic(hwnd) != 0 || IsWindowVisible(hwnd) == 0 {
                ShowWindowAsync(hwnd, SW_RESTORE);
            }
            SetForegroundWindow(hwnd);
            for _ in 0..8 {
                if GetForegroundWindow() == hwnd
                    && IsWindowVisible(hwnd) != 0
                    && IsIconic(hwnd) == 0
                {
                    return Ok(());
                }
                thread::sleep(Duration::from_millis(25));
            }
            if owner(hwnd) == self.identity.pid {
                FlashWindowEx(&FLASHWINFO {
                    cbSize: size_of::<FLASHWINFO>() as u32,
                    hwnd,
                    dwFlags: FLASHW_TRAY,
                    uCount: 3,
                    dwTimeout: 0,
                });
            }
        }
        Err(Fault::Focus)
    }

    pub fn close(self) -> Result<()> {
        let hwnd = self.window()?;
        if unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0) } == 0 {
            return Err(Fault::Close);
        }
        Ok(())
    }
}

fn process(pid: u32) -> Result<OwnedHandle> {
    let handle = unsafe {
        OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
            0,
            pid,
        )
    };
    if handle.is_null() {
        return Err(Fault::Discovery);
    }
    // OpenProcess returns a unique handle, closed by OwnedHandle.
    Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
}

pub fn still_running(identity: Identity) -> Result<bool> {
    let handle = unsafe {
        OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
            0,
            identity.pid,
        )
    };
    if handle.is_null() {
        return if unsafe { GetLastError() }
            == windows_sys::Win32::Foundation::ERROR_INVALID_PARAMETER
        {
            Ok(false)
        } else {
            Err(Fault::Discovery)
        };
    }
    let handle = unsafe { OwnedHandle::from_raw_handle(handle) };
    if unsafe { WaitForSingleObject(handle.as_raw_handle(), 0) } == WAIT_OBJECT_0 {
        return Ok(false);
    }
    Ok(creation_time(handle.as_raw_handle())? == identity.created)
}

fn creation_time(raw: std::os::windows::io::RawHandle) -> Result<u64> {
    let (mut start, mut end, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    if unsafe { GetProcessTimes(raw, &mut start, &mut end, &mut kernel, &mut user) } == 0
        || unsafe { WaitForSingleObject(raw, 0) } != WAIT_TIMEOUT
    {
        return Err(Fault::Discovery);
    }
    Ok((u64::from(start.dwHighDateTime) << 32) | u64::from(start.dwLowDateTime))
}

fn belongs_to_chatgpt(handle: &OwnedHandle) -> bool {
    let mut name = [0u16; 128];
    let mut length = name.len() as u32;
    let status =
        unsafe { GetPackageFamilyName(handle.as_raw_handle(), &mut length, name.as_mut_ptr()) };
    if status != ERROR_SUCCESS
        || length == 0
        || String::from_utf16_lossy(&name[..length as usize - 1]) != FAMILY
    {
        return false;
    }
    let mut full = [0u16; 256];
    let mut len = full.len() as u32;
    let raw = handle.as_raw_handle();
    if unsafe { GetPackageFullName(raw, &mut len, full.as_mut_ptr()) } != ERROR_SUCCESS || len == 0
    {
        return false;
    }
    let package = String::from_utf16_lossy(&full[..len as usize - 1]);
    if package.split('_').nth(1) != Some(TESTED_VERSION) {
        return false;
    }
    let mut root = [0u16; 1024];
    let mut root_len = root.len() as u32;
    if unsafe { GetPackagePathByFullName(full.as_ptr(), &mut root_len, root.as_mut_ptr()) }
        != ERROR_SUCCESS
        || root_len == 0
    {
        return false;
    }
    let mut exe = [0u16; 1024];
    let mut exe_len = exe.len() as u32;
    if unsafe { QueryFullProcessImageNameW(raw, 0, exe.as_mut_ptr(), &mut exe_len) } == 0 {
        return false;
    }
    let expected = PathBuf::from(String::from_utf16_lossy(&root[..root_len as usize - 1]))
        .join("app")
        .join("ChatGPT.exe");
    expected
        .to_string_lossy()
        .eq_ignore_ascii_case(&String::from_utf16_lossy(&exe[..exe_len as usize]))
}

fn owner(hwnd: HWND) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    pid
}

fn main_window(pid: u32) -> Result<Option<HWND>> {
    struct Search {
        pid: u32,
        windows: Vec<HWND>,
    }
    unsafe extern "system" fn collect(hwnd: HWND, state: isize) -> i32 {
        // EnumWindows calls back synchronously with our live Search pointer.
        let search = unsafe { &mut *(state as *mut Search) };
        if owner(hwnd) != search.pid {
            return 1;
        }
        let mut class = [0u16; 64];
        unsafe {
            let len = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32);
            if len > 0
                && String::from_utf16_lossy(&class[..len as usize]) == "Chrome_WidgetWin_1"
                && GetWindow(hwnd, GW_OWNER).is_null()
                && GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW == 0
                && GetWindowTextLengthW(hwnd) > 0
            {
                search.windows.push(hwnd);
            }
        }
        1
    }
    let mut search = Search {
        pid,
        windows: vec![],
    };
    if unsafe { EnumWindows(Some(collect), &mut search as *mut _ as isize) } == 0 {
        return Err(Fault::Discovery);
    }
    match search.windows.as_slice() {
        [] => Ok(None),
        [window] => Ok(Some(*window)),
        _ => Err(Fault::Ambiguous),
    }
}

#[derive(Debug, PartialEq, Eq)]
enum CommandRole {
    Default,
    Helper,
    Profile(PathBuf),
    Ambiguous,
}

fn command_role(line: &str) -> Result<CommandRole> {
    use std::os::windows::ffi::OsStringExt;
    let wide: Vec<u16> = line.encode_utf16().chain([0]).collect();
    let mut count = 0;
    let args = unsafe { CommandLineToArgvW(wide.as_ptr(), &mut count) };
    if args.is_null() {
        return Err(Fault::Discovery);
    }
    let mut dir = None;
    let mut helper = false;
    let mut malformed = false;
    // Windows owns a single allocation containing the array and its strings.
    let args_slice = unsafe { std::slice::from_raw_parts(args, count as usize) };
    let data_flag: Vec<_> = "--user-data-dir=".encode_utf16().collect();
    let helper_flag: Vec<_> = "--type=".encode_utf16().collect();
    for arg in args_slice.iter().skip(1) {
        let mut len = 0;
        while unsafe { *arg.add(len) } != 0 {
            len += 1;
        }
        let value = unsafe { std::slice::from_raw_parts(*arg, len) };
        if value == [45, 45] {
            break;
        }
        if let Some(kind) = value.strip_prefix(helper_flag.as_slice()) {
            helper |= !kind.is_empty();
            malformed |= kind.is_empty();
        }
        if let Some(path) = value.strip_prefix(data_flag.as_slice()) {
            malformed |= path.is_empty() || dir.is_some();
            dir = Some(PathBuf::from(std::ffi::OsString::from_wide(path)));
        } else if value == &data_flag[..data_flag.len() - 1]
            || value == &helper_flag[..helper_flag.len() - 1]
        {
            malformed = true;
        }
    }
    unsafe { LocalFree(args.cast()) };
    Ok(if helper {
        CommandRole::Helper
    } else if malformed {
        CommandRole::Ambiguous
    } else if let Some(path) = dir {
        CommandRole::Profile(path)
    } else {
        CommandRole::Default
    })
}

#[derive(Default)]
pub struct Scanner {
    #[cfg(test)]
    pub original_fixture: Option<Identity>,
    pub track_default: bool,
    pub original: Option<Identity>,
    connection: Option<WMIConnection>,
    descendants: HashMap<Uuid, HashMap<u32, OwnedHandle>>,
}

pub type Running = HashMap<Uuid, Instance>;

impl Scanner {
    pub fn scan(
        &mut self,
        root: &Path,
        ids: &[Uuid],
        launches: &[(Uuid, Identity)],
    ) -> Result<Running> {
        if ids.is_empty() && !self.track_default {
            return Ok(Running::new());
        }
        if self.connection.is_none() {
            self.connection = Some(WMIConnection::new().map_err(|_| Fault::Discovery)?);
        }
        let conn = self.connection.as_ref().unwrap();
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn ProcessIdToSessionId(pid: u32, session: *mut u32) -> i32;
        }
        let mut session = 0;
        if unsafe { ProcessIdToSessionId(std::process::id(), &mut session) } == 0 {
            return Err(Fault::Discovery);
        }
        let query = format!(
            "SELECT ProcessId,CommandLine FROM Win32_Process WHERE Name='ChatGPT.exe' AND SessionId={session}"
        );
        let mut original = None;
        let records: Vec<ProcessRecord> = conn.raw_query(&query).map_err(|_| {
            self.connection = None;
            Fault::Discovery
        })?;
        let paths: HashMap<_, _> = ids
            .iter()
            .map(|id| (Profile::new(root, *id).electron, *id))
            .collect();
        let mut running = Running::new();
        for record in records {
            let line = record.command_line.ok_or(Fault::Discovery)?;
            let id = match command_role(&line)? {
                CommandRole::Helper => continue,
                CommandRole::Ambiguous if self.track_default => return Err(Fault::Ambiguous),
                CommandRole::Ambiguous => continue,
                CommandRole::Default if self.track_default => {
                    let pid = record.process_id;
                    let handle = process(pid)?;
                    if !belongs_to_chatgpt(&handle) {
                        return Err(Fault::Ambiguous);
                    }
                    let identity = Identity {
                        pid,
                        created: creation_time(handle.as_raw_handle())?,
                    };
                    if original.replace(identity).is_some() {
                        return Err(Fault::Multiple);
                    }
                    continue;
                }
                CommandRole::Default => continue,
                CommandRole::Profile(dir) => match paths.get(&dir) {
                    Some(id) => id,
                    None if self.track_default => {
                        let handle = process(record.process_id)?;
                        return Err(if belongs_to_chatgpt(&handle) {
                            Fault::Unowned
                        } else {
                            Fault::Ambiguous
                        });
                    }
                    None => continue,
                },
            };
            let pid = record.process_id;
            let handle = process(pid)?;
            if !belongs_to_chatgpt(&handle) {
                return Err(Fault::Ambiguous);
            }
            let created = creation_time(handle.as_raw_handle())?;
            #[cfg(test)]
            if self.original_fixture == Some(Identity { pid, created }) && !self.track_default {
                original = self.original_fixture;
                continue;
            }
            let window = main_window(pid)?;
            let visible = window.is_some_and(|h| unsafe { IsWindowVisible(h) != 0 });
            let instance = Instance {
                identity: Identity { pid, created },
                hwnd: window.map(|h| h as isize),
                visible,
            };
            if running.insert(*id, instance).is_some() {
                return Err(Fault::Ambiguous);
            }
        }
        // Only observing an unowned main process is allowed. Its core workers
        // can still indicate that the profile is occupied after the main exits.
        let mut roots = launches.to_vec();
        for (&id, instance) in &running {
            if !roots.contains(&(id, instance.identity)) {
                roots.push((id, instance.identity));
            }
        }
        if let Some(identity) = original {
            roots.push((Uuid::nil(), identity));
        }
        self.follow_children(&roots)?;
        self.original = original;
        Ok(running)
    }

    pub fn has_children(&self, id: Uuid) -> bool {
        self.descendants.get(&id).is_some_and(|set| !set.is_empty())
    }

    pub fn any_children(&self) -> bool {
        !self.descendants.is_empty() && self.descendants.values().any(|s| !s.is_empty())
    }

    fn follow_children(&mut self, launches: &[(Uuid, Identity)]) -> Result<()> {
        for set in self.descendants.values_mut() {
            set.retain(|_, handle| unsafe { WaitForSingleObject(handle.as_raw_handle(), 0) } != WAIT_OBJECT_0);
        }
        self.descendants.retain(|_, set| !set.is_empty());
        if launches.is_empty() {
            return Ok(());
        }
        let tree = process_tree()?;
        for (id, instance) in launches {
            let children = self.descendants.entry(*id).or_default();
            let mut parents = vec![(instance.pid, instance.created)];
            while let Some((parent, started)) = parents.pop() {
                for &pid in tree.get(&parent).into_iter().flatten() {
                    if pid == instance.pid {
                        continue;
                    }
                    let handle = match children.get(&pid) {
                        Some(handle) => handle,
                        None => {
                            let Ok(handle) = process(pid) else {
                                if !process_tree()?
                                    .get(&parent)
                                    .is_some_and(|ids| ids.contains(&pid))
                                {
                                    continue;
                                }
                                return Err(Fault::Discovery);
                            };
                            let Ok(created) = creation_time(handle.as_raw_handle()) else {
                                continue;
                            };
                            if created < started {
                                continue;
                            }
                            children.entry(pid).or_insert(handle)
                        }
                    };
                    let Ok(created) = creation_time(handle.as_raw_handle()) else {
                        continue;
                    };
                    if created >= started && !parents.iter().any(|(p, _)| *p == pid) {
                        parents.push((pid, created));
                    }
                }
            }
        }
        Ok(())
    }
}

fn process_tree() -> Result<HashMap<u32, Vec<u32>>> {
    let handle = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if handle == INVALID_HANDLE_VALUE {
        return Err(Fault::Discovery);
    }
    let snapshot = unsafe { OwnedHandle::from_raw_handle(handle) };
    let mut record = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut tree = HashMap::<u32, Vec<u32>>::new();
    if unsafe { Process32FirstW(snapshot.as_raw_handle(), &mut record) } == 0 {
        return Err(Fault::Discovery);
    }
    loop {
        let end = record.szExeFile.iter().position(|c| *c == 0).unwrap_or(260);
        let name = String::from_utf16_lossy(&record.szExeFile[..end]);
        if tracks_profile(&name) {
            tree.entry(record.th32ParentProcessID)
                .or_default()
                .push(record.th32ProcessID);
        }
        if unsafe { Process32NextW(snapshot.as_raw_handle(), &mut record) } == 0 {
            if unsafe { GetLastError() } != ERROR_NO_MORE_FILES {
                return Err(Fault::Discovery);
            }
            return Ok(tree);
        }
    }
}

fn tracks_profile(name: &str) -> bool {
    // Track the profile's application and core runtime tree. External programs such
    // as Git and browser processes can outlive the application. Lock probes cover
    // profile use by processes outside the core tree.
    [
        "ChatGPT.exe",
        "codex.exe",
        "codex-command-runner.exe",
        "codex-code-mode-host.exe",
        "codex-core-command-runner.exe",
    ]
    .iter()
    .any(|image| name.eq_ignore_ascii_case(image))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_actual_arguments_instead_of_substrings() {
        let dir = r"C:\My Profiles\中文 --type=demo\electron";
        let line = format!("\"C:\\Windows Apps\\ChatGPT.exe\" \"--user-data-dir={dir}\"");
        assert_eq!(
            command_role(&line).unwrap(),
            CommandRole::Profile(dir.into())
        );
        assert_eq!(
            command_role(&format!("{line} --type=renderer")).unwrap(),
            CommandRole::Helper
        );
        assert_eq!(
            command_role(&format!("{line} --user-data-dir=other")).unwrap(),
            CommandRole::Ambiguous
        );
        assert_eq!(
            command_role("ChatGPT.exe --user-data-dir").unwrap(),
            CommandRole::Ambiguous
        );
        assert_eq!(
            command_role("ChatGPT.exe --user-data-dir=").unwrap(),
            CommandRole::Ambiguous
        );
        assert_eq!(
            command_role("ChatGPT.exe \"open --user-data-dir=test\"").unwrap(),
            CommandRole::Default
        );
        assert_eq!(
            command_role("ChatGPT.exe -- --type=renderer").unwrap(),
            CommandRole::Default
        );
        assert_eq!(command_role("ChatGPT.exe").unwrap(), CommandRole::Default);
    }
}

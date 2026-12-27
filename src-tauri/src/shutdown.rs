use crate::{
    model::{Fault, Result},
    processes::Identity,
};
use std::{
    ptr::null,
    sync::mpsc::{self, Receiver},
    thread,
};
use windows_sys::Win32::{
    Foundation::{ERROR_SUCCESS, FILETIME},
    System::RestartManager::*,
};

struct Session(u32);

impl Drop for Session {
    fn drop(&mut self) {
        unsafe { RmEndSession(self.0) };
    }
}

fn shutdown(identity: Identity) -> Result<()> {
    let mut handle = 0;
    let mut key = [0u16; CCH_RM_SESSION_KEY as usize + 1];
    if unsafe { RmStartSession(&mut handle, 0, key.as_mut_ptr()) } != ERROR_SUCCESS {
        return Err(Fault::Close);
    }
    let session = Session(handle);
    let process = RM_UNIQUE_PROCESS {
        dwProcessId: identity.pid,
        ProcessStartTime: FILETIME {
            dwLowDateTime: identity.created as u32,
            dwHighDateTime: (identity.created >> 32) as u32,
        },
    };
    // Register just this process identity, with no file, executable or service name.
    if unsafe { RmRegisterResources(session.0, 0, null(), 1, &process, 0, null()) } != ERROR_SUCCESS
    {
        return Err(Fault::Close);
    }
    let mut count = 1;
    let mut needed = 0;
    let mut reasons = 0;
    let mut affected = RM_PROCESS_INFO::default();
    let code = unsafe {
        RmGetList(
            session.0,
            &mut needed,
            &mut count,
            &mut affected,
            &mut reasons,
        )
    };
    if code != ERROR_SUCCESS || reasons != 0 {
        return Err(Fault::Close);
    }
    if count == 0 {
        return Ok(());
    }
    let actual = affected.Process;
    if count != 1
        || needed != 1
        || actual.dwProcessId != identity.pid
        || actual.ProcessStartTime.dwHighDateTime != process.ProcessStartTime.dwHighDateTime
        || actual.ProcessStartTime.dwLowDateTime != process.ProcessStartTime.dwLowDateTime
        || [RmCritical, RmExplorer, RmService].contains(&affected.ApplicationType)
    {
        return Err(Fault::Unowned);
    }
    // No force flag. The caller independently checks exit and profile release.
    if unsafe { RmShutdown(session.0, 0, None) } != ERROR_SUCCESS {
        return Err(Fault::Close);
    }
    Ok(())
}

pub fn request(identity: Identity) -> Result<Receiver<Result<()>>> {
    let (tx, rx) = mpsc::channel();
    thread::Builder::new()
        .name("close-chatgpt".into())
        .spawn(move || {
            let _ = tx.send(shutdown(identity));
        })
        .map_err(|_| Fault::Close)?;
    Ok(rx)
}

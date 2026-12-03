//! Small Win32 helpers: ending processes, priorities, elevation check.

use crate::monitor::ProcRow;
use std::collections::HashMap;
use windows::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED, GetLastError};
use windows::Win32::System::Threading::{
    ABOVE_NORMAL_PRIORITY_CLASS, BELOW_NORMAL_PRIORITY_CLASS, GetCurrentProcess, GetPriorityClass,
    HIGH_PRIORITY_CLASS, IDLE_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS, OpenProcess,
    OpenProcessToken, PROCESS_CREATION_FLAGS, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_SET_INFORMATION, PROCESS_TERMINATE, SetPriorityClass, TerminateProcess,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Prio {
    Idle,
    BelowNormal,
    Normal,
    AboveNormal,
    High,
}

impl Prio {
    pub const ALL: [Prio; 5] = [
        Prio::Idle,
        Prio::BelowNormal,
        Prio::Normal,
        Prio::AboveNormal,
        Prio::High,
    ];

    fn class(self) -> PROCESS_CREATION_FLAGS {
        match self {
            Prio::Idle => IDLE_PRIORITY_CLASS,
            Prio::BelowNormal => BELOW_NORMAL_PRIORITY_CLASS,
            Prio::Normal => NORMAL_PRIORITY_CLASS,
            Prio::AboveNormal => ABOVE_NORMAL_PRIORITY_CLASS,
            Prio::High => HIGH_PRIORITY_CLASS,
        }
    }
}

pub enum KillError {
    AccessDenied,
    Other,
}

/// Processes whose termination takes Windows down (or logs the user out).
pub fn is_protected(row: &ProcRow) -> bool {
    if row.pid <= 4 {
        return true;
    }
    let n = row.name.to_ascii_lowercase();
    matches!(
        n.as_str(),
        "system"
            | "registry"
            | "memory compression"
            | "secure system"
            | "smss.exe"
            | "csrss.exe"
            | "wininit.exe"
            | "winlogon.exe"
            | "services.exe"
            | "lsass.exe"
            | "lsm.exe"
    )
}

pub fn kill(pid: u32) -> Result<(), KillError> {
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_TERMINATE, false, pid) else {
            return Err(if GetLastError() == ERROR_ACCESS_DENIED {
                KillError::AccessDenied
            } else {
                KillError::Other
            });
        };
        let r = TerminateProcess(h, 1);
        let err = GetLastError();
        let _ = CloseHandle(h);
        match r {
            Ok(()) => Ok(()),
            Err(_) if err == ERROR_ACCESS_DENIED => Err(KillError::AccessDenied),
            Err(_) => Err(KillError::Other),
        }
    }
}

/// `root` plus everything below it, children first so parents are ended last.
pub fn tree_pids(rows: &[ProcRow], root: u32) -> Vec<u32> {
    let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
    for r in rows {
        if let Some(p) = r.parent {
            if p != r.pid {
                children.entry(p).or_default().push(r.pid);
            }
        }
    }
    let mut order = vec![root];
    let mut i = 0;
    while i < order.len() {
        if let Some(kids) = children.get(&order[i]) {
            for k in kids {
                if !order.contains(k) {
                    order.push(*k);
                }
            }
        }
        i += 1;
    }
    order.reverse();
    order
}

pub fn get_priority(pid: u32) -> Option<Prio> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let c = GetPriorityClass(h);
        let _ = CloseHandle(h);
        Prio::ALL.iter().copied().find(|p| p.class().0 == c)
    }
}

pub fn set_priority(pid: u32, prio: Prio) -> bool {
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_SET_INFORMATION, false, pid) else {
            return false;
        };
        let ok = SetPriorityClass(h, prio.class()).is_ok();
        let _ = CloseHandle(h);
        ok
    }
}

pub fn is_elevated() -> bool {
    use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
    unsafe {
        let mut token = windows::Win32::Foundation::HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut elev = TOKEN_ELEVATION::default();
        let mut len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            Some(&mut elev as *mut _ as *mut _),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(token);
        ok && elev.TokenIsElevated != 0
    }
}

pub fn open_location(path: &str) {
    use std::os::windows::process::CommandExt;
    let _ = std::process::Command::new("explorer.exe")
        .raw_arg(format!("/select,\"{path}\""))
        .spawn();
}

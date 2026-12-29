//! Read-only access to another process.
use std::ffi::c_void;

use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_TIMEOUT};
use windows::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, MODULEENTRY32W, Module32FirstW, PROCESSENTRY32W, Process32FirstW,
    Process32NextW, TH32CS_SNAPMODULE, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_VM_READ,
    WaitForSingleObject,
};

use crate::game::Memory;

struct Owned(HANDLE);

impl Drop for Owned {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

pub struct Process {
    handle: Owned,
    /// Address of the main executable.
    pub base: u64,
}

impl Process {
    /// Opens a running process by executable name, without write access.
    pub fn open(name: &str) -> windows::core::Result<Option<Self>> {
        let Some(pid) = find(name)? else { return Ok(None) };
        let rights = PROCESS_VM_READ | PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE;
        let handle = Owned(unsafe { OpenProcess(rights, false, pid)? });
        let modules = Owned(unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPMODULE, pid)? });
        let mut main = MODULEENTRY32W {
            dwSize: size_of::<MODULEENTRY32W>() as u32,
            ..Default::default()
        };
        // The first module is always the executable itself.
        unsafe { Module32FirstW(modules.0, &mut main)? };
        Ok(Some(Self { handle, base: main.modBaseAddr as u64 }))
    }

    pub fn is_running(&self) -> bool {
        unsafe { WaitForSingleObject(self.handle.0, 0) == WAIT_TIMEOUT }
    }
}

impl Memory for Process {
    fn read_into(&self, address: u64, buffer: &mut [u8]) -> bool {
        // Fails cleanly on a bad address instead of crashing.
        unsafe {
            ReadProcessMemory(
                self.handle.0,
                address as *const c_void,
                buffer.as_mut_ptr().cast(),
                buffer.len(),
                None,
            )
        }
        .is_ok()
    }
}

fn find(name: &str) -> windows::core::Result<Option<u32>> {
    let list = Owned(unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)? });
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut more = unsafe { Process32FirstW(list.0, &mut entry) };
    while more.is_ok() {
        let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(0);
        if String::from_utf16_lossy(&entry.szExeFile[..len]).eq_ignore_ascii_case(name) {
            return Ok(Some(entry.th32ProcessID));
        }
        more = unsafe { Process32NextW(list.0, &mut entry) };
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_live_process_and_survives_bad_addresses() {
        let exe = std::env::current_exe().unwrap();
        let me = Process::open(exe.file_name().unwrap().to_str().unwrap()).unwrap().unwrap();
        assert!(me.is_running());
        let mut magic = [0; 2];
        assert!(me.read_into(me.base, &mut magic));
        assert_eq!(&magic, b"MZ");
        assert!(!me.read_into(8, &mut magic));
    }
}

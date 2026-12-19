//! Handle to the running game process (Win32).

use std::ffi::c_void;

use anyhow::{anyhow, bail, Result};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, HMODULE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::Debug::{FlushInstructionCache, ReadProcessMemory, WriteProcessMemory};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Memory::{
    VirtualAllocEx, VirtualFreeEx, VirtualProtectEx, VirtualQueryEx, MEMORY_BASIC_INFORMATION,
};
use windows_sys::Win32::System::ProcessStatus::{K32EnumProcessModules, K32GetModuleInformation, MODULEINFO};
use windows_sys::Win32::System::Threading::{OpenProcess, WaitForSingleObject};

use crate::memory::Memory;
use crate::ModuleImage;

const PROCESS_VM_OPERATION: u32 = 0x0008;
const PROCESS_VM_READ: u32 = 0x0010;
const PROCESS_VM_WRITE: u32 = 0x0020;
const PROCESS_QUERY_INFORMATION: u32 = 0x0400;
const SYNCHRONIZE: u32 = 0x0010_0000;
const MEM_COMMIT: u32 = 0x1000;
const MEM_RESERVE: u32 = 0x2000;
const MEM_RELEASE: u32 = 0x8000;
const MEM_FREE: u32 = 0x10000;
const PAGE_EXECUTE_READWRITE: u32 = 0x40;
const WAIT_OBJECT_0: u32 = 0;

/// Handle to the running game process. `Send + Sync`: every method is a stateless Win32 call on the handle.
/// The handle is closed on drop.
#[derive(Debug)]
pub struct ProcessMemory {
    /// Process handle stored as an integer so the type is `Send + Sync`.
    handle: usize,
    process_id: u32,
    process_name: String,
    base_address: u64,
    module_size: usize,
    can_write: bool,
}

impl ProcessMemory {
    /// Process names to look for, in order: Xbox/GDK build first, then Steam builds.
    pub const DEFAULT_PROCESS_NAMES: [&'static str; 3] = [
        "Grounded2-WinGDK-Shipping",
        "Grounded2Steam-Win64-Shipping",
        "Grounded2-Win64-Shipping",
    ];

    /// Attaches to the first running process matching one of the names (without ".exe", case-insensitive;
    /// an empty slice means [`Self::DEFAULT_PROCESS_NAMES`]). `Ok(None)` when none is running.
    /// `read_only` opens the process without write/operation rights; then every write fails.
    /// Errs when the process exists but could not be opened (try running elevated).
    pub fn attach(read_only: bool, process_names: &[&str]) -> Result<Option<ProcessMemory>> {
        let names: &[&str] = if process_names.is_empty() { &Self::DEFAULT_PROCESS_NAMES } else { process_names };
        let running = list_processes();
        for name in names {
            let Some((pid, exe_name)) = running.iter().find(|(_, n)| n.eq_ignore_ascii_case(name)) else {
                continue;
            };
            let mut access = PROCESS_VM_READ | PROCESS_QUERY_INFORMATION | SYNCHRONIZE;
            if !read_only {
                access |= PROCESS_VM_WRITE | PROCESS_VM_OPERATION;
            }
            // SAFETY: plain Win32 call.
            let handle = unsafe { OpenProcess(access, 0, *pid) };
            if handle.is_null() {
                let err = std::io::Error::last_os_error();
                bail!("Could not open {name} (pid {pid}): {err}");
            }
            let mut pm = ProcessMemory {
                handle: handle as usize,
                process_id: *pid,
                process_name: exe_name.clone(),
                base_address: 0,
                module_size: 0,
                can_write: !read_only,
            };
            // On error `pm` is dropped, which closes the handle.
            let (base, size) = main_module(handle).ok_or_else(|| anyhow!("Process has no main module."))?;
            pm.base_address = base;
            pm.module_size = size;
            return Ok(Some(pm));
        }
        Ok(None)
    }

    fn h(&self) -> HANDLE {
        self.handle as HANDLE
    }

    pub fn process_id(&self) -> u32 {
        self.process_id
    }
    /// Executable name without ".exe", e.g. "Grounded2-WinGDK-Shipping".
    pub fn process_name(&self) -> &str {
        &self.process_name
    }
    pub fn base_address(&self) -> u64 {
        self.base_address
    }
    pub fn module_size(&self) -> usize {
        self.module_size
    }
    /// False when attached read-only.
    pub fn can_write(&self) -> bool {
        self.can_write
    }

    /// True once the process has really ended (the handle is signalled).
    pub fn has_exited(&self) -> bool {
        // SAFETY: plain Win32 call on our handle.
        self.handle == 0 || unsafe { WaitForSingleObject(self.h(), 0) } == WAIT_OBJECT_0
    }

    /// Snapshot of the main module (see [`ModuleImage::capture`]).
    pub fn capture_image(&self) -> ModuleImage {
        ModuleImage::capture(self, self.base_address, self.module_size)
    }

    /// Allocates executable memory within rel32 range (+-2 GB) of `near`, for code caves. Returns 0 on failure.
    pub fn allocate_near(&self, near: u64, size: usize) -> u64 {
        if !self.can_write {
            return 0;
        }
        const GRANULARITY: u64 = 0x10000;
        const REACH: u64 = 0x7FF0_0000;
        let lo = if near > REACH { near - REACH } else { GRANULARITY };
        let hi = near + REACH;
        let mut addr = lo;
        while addr < hi {
            // SAFETY: zeroed MBI is valid; VirtualQueryEx fills it.
            let mut mbi: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
            let got = unsafe {
                VirtualQueryEx(
                    self.h(),
                    addr as *const c_void,
                    &mut mbi,
                    std::mem::size_of::<MEMORY_BASIC_INFORMATION>(),
                )
            };
            if got == 0 {
                break;
            }
            let region_base = mbi.BaseAddress as u64;
            let region_end = region_base + mbi.RegionSize as u64;
            if mbi.State == MEM_FREE {
                let candidate = (region_base.max(lo) + GRANULARITY - 1) & !(GRANULARITY - 1);
                if candidate + size as u64 <= region_end && candidate < hi {
                    // SAFETY: plain Win32 call.
                    let p = unsafe {
                        VirtualAllocEx(
                            self.h(),
                            candidate as *const c_void,
                            size,
                            MEM_COMMIT | MEM_RESERVE,
                            PAGE_EXECUTE_READWRITE,
                        )
                    };
                    if !p.is_null() {
                        return p as u64;
                    }
                }
            }
            if region_end <= addr {
                break;
            }
            addr = region_end;
        }
        0
    }

    /// Releases memory from [`Self::allocate_near`].
    pub fn free(&self, address: u64) {
        if address != 0 {
            // SAFETY: plain Win32 call.
            unsafe { VirtualFreeEx(self.h(), address as *mut c_void, 0, MEM_RELEASE) };
        }
    }
}

impl Memory for ProcessMemory {
    fn try_read(&self, address: u64, buffer: &mut [u8]) -> bool {
        if buffer.is_empty() {
            return true;
        }
        let mut read = 0usize;
        // SAFETY: buffer is valid for buffer.len() bytes.
        let ok = unsafe {
            ReadProcessMemory(
                self.h(),
                address as *const c_void,
                buffer.as_mut_ptr() as *mut c_void,
                buffer.len(),
                &mut read,
            )
        };
        ok != 0 && read == buffer.len()
    }

    fn try_write(&self, address: u64, data: &[u8]) -> bool {
        if !self.can_write {
            return false;
        }
        if data.is_empty() {
            return true;
        }
        let mut written = 0usize;
        // SAFETY: data is valid for data.len() bytes.
        let ok = unsafe {
            WriteProcessMemory(
                self.h(),
                address as *const c_void,
                data.as_ptr() as *const c_void,
                data.len(),
                &mut written,
            )
        };
        ok != 0 && written == data.len()
    }

    fn try_write_protected(&self, address: u64, data: &[u8]) -> bool {
        if !self.can_write {
            return false;
        }
        let mut old = 0u32;
        // SAFETY: plain Win32 calls.
        unsafe {
            if VirtualProtectEx(self.h(), address as *const c_void, data.len(), PAGE_EXECUTE_READWRITE, &mut old) == 0 {
                return false;
            }
            let ok = self.try_write(address, data);
            let mut ignored = 0u32;
            VirtualProtectEx(self.h(), address as *const c_void, data.len(), old, &mut ignored);
            FlushInstructionCache(self.h(), address as *const c_void, data.len());
            ok
        }
    }
}

impl Drop for ProcessMemory {
    fn drop(&mut self) {
        if self.handle != 0 {
            // SAFETY: we own the handle.
            unsafe { CloseHandle(self.h()) };
            self.handle = 0;
        }
    }
}

/// (pid, exe name without ".exe") of every running process.
fn list_processes() -> Vec<(u32, String)> {
    let mut out = Vec::new();
    // SAFETY: plain Win32 calls; the entry struct is zero-initialised with dwSize set.
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE || snap.is_null() {
            return out;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap, &mut entry);
        while ok != 0 {
            let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
            let mut name = String::from_utf16_lossy(&entry.szExeFile[..len]);
            if name.len() > 4 && name[name.len() - 4..].eq_ignore_ascii_case(".exe") {
                name.truncate(name.len() - 4);
            }
            out.push((entry.th32ProcessID, name));
            ok = Process32NextW(snap, &mut entry);
        }
        CloseHandle(snap);
    }
    out
}

/// Base address and size of the process's main module (first module from EnumProcessModules, as .NET's MainModule).
fn main_module(handle: HANDLE) -> Option<(u64, usize)> {
    // EnumProcessModules can fail transiently (ERROR_PARTIAL_COPY) while a process is starting; retry a little.
    for _ in 0..50 {
        let mut module: HMODULE = std::ptr::null_mut();
        let mut needed = 0u32;
        // SAFETY: room for exactly one module handle.
        let ok = unsafe {
            K32EnumProcessModules(handle, &mut module, std::mem::size_of::<HMODULE>() as u32, &mut needed)
        };
        if ok == 0 || module.is_null() {
            continue;
        }
        // SAFETY: zeroed MODULEINFO is valid.
        let mut info: MODULEINFO = unsafe { std::mem::zeroed() };
        let ok = unsafe { K32GetModuleInformation(handle, module, &mut info, std::mem::size_of::<MODULEINFO>() as u32) };
        if ok != 0 {
            return Some((info.lpBaseOfDll as u64, info.SizeOfImage as usize));
        }
    }
    None
}

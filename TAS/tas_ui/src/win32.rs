#![allow(clippy::upper_case_acronyms)]

use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, Ordering};

type HANDLE = *mut c_void;
type HWND = *mut c_void;
type DWORD = u32;
type BOOL = i32;

const TH32CS_SNAPPROCESS: DWORD = 0x0000_0002;
const PROCESS_QUERY_LIMITED_INFORMATION: DWORD = 0x1000;
const STILL_ACTIVE: DWORD = 259;
const MAX_PATH: usize = 260;
const INVALID_HANDLE_VALUE: HANDLE = -1isize as *mut c_void;
const DWMWA_USE_IMMERSIVE_DARK_MODE: DWORD = 20;
const SW_RESTORE: i32 = 9;

static CACHED_SUPREME_PID: AtomicU32 = AtomicU32::new(0);

pub const VK_F8: i32 = 0x77;
pub const VK_F9: i32 = 0x78;
pub const VK_F10: i32 = 0x79;
pub const VK_F11: i32 = 0x7A;
pub const VK_F12: i32 = 0x7B;

#[repr(C)]
struct ProcessEntry32W {
    dw_size: DWORD,
    cnt_usage: DWORD,
    th32_process_id: DWORD,
    th32_default_heap_id: usize,
    th32_module_id: DWORD,
    cnt_threads: DWORD,
    th32_parent_process_id: DWORD,
    pc_pri_class_base: i32,
    dw_flags: DWORD,
    sz_exe_file: [u16; MAX_PATH],
}

extern "system" {
    fn CreateToolhelp32Snapshot(flags: DWORD, pid: DWORD) -> HANDLE;
    fn Process32FirstW(snap: HANDLE, entry: *mut ProcessEntry32W) -> BOOL;
    fn Process32NextW(snap: HANDLE, entry: *mut ProcessEntry32W) -> BOOL;
    fn OpenProcess(access: DWORD, inherit: BOOL, pid: DWORD) -> HANDLE;
    fn GetExitCodeProcess(handle: HANDLE, exit_code: *mut DWORD) -> BOOL;
    fn CloseHandle(h: HANDLE) -> BOOL;
    fn FindWindowW(class: *const u16, title: *const u16) -> HWND;
    fn IsIconic(hwnd: HWND) -> BOOL;
    fn ShowWindow(hwnd: HWND, cmd_show: i32) -> BOOL;
    fn SetForegroundWindow(hwnd: HWND) -> BOOL;
    fn GetForegroundWindow() -> HWND;
    fn GetWindowThreadProcessId(hwnd: HWND, pid: *mut DWORD) -> DWORD;
    fn GetAsyncKeyState(vk: i32) -> i16;
    fn DwmSetWindowAttribute(hwnd: HWND, attr: DWORD, value: *const c_void, size: DWORD) -> i32;
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn is_pid_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return false;
        }
        let mut code: DWORD = 0;
        let ok = GetExitCodeProcess(handle, &mut code) != 0 && code == STILL_ACTIVE;
        CloseHandle(handle);
        ok
    }
}

pub fn find_supreme_pid() -> Option<u32> {
    let cached = CACHED_SUPREME_PID.load(Ordering::Relaxed);
    if is_pid_alive(cached) {
        return Some(cached);
    }
    let found = find_process_pid(&["Supreme.exe", "Supreme_v1.035.exe"]);
    CACHED_SUPREME_PID.store(found.unwrap_or(0), Ordering::Relaxed);
    found
}

fn utf16_eq_ignore_ascii_case(a: &[u16], b: &[u16]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b.iter()).all(|(&x, &y)| {
            let lx = if (b'A' as u16..=b'Z' as u16).contains(&x) {
                x + 32
            } else {
                x
            };
            let ly = if (b'A' as u16..=b'Z' as u16).contains(&y) {
                y + 32
            } else {
                y
            };
            lx == ly
        })
}

fn find_process_pid(names: &[&str]) -> Option<u32> {
    let targets: Vec<Vec<u16>> = names
        .iter()
        .map(|name| name.encode_utf16().collect())
        .collect();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut entry: ProcessEntry32W = std::mem::zeroed();
        entry.dw_size = std::mem::size_of::<ProcessEntry32W>() as DWORD;
        let mut ok = Process32FirstW(snap, &mut entry);
        while ok != 0 {
            let len = entry
                .sz_exe_file
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(MAX_PATH);
            let name = &entry.sz_exe_file[..len];
            if targets
                .iter()
                .any(|t| utf16_eq_ignore_ascii_case(name, t.as_slice()))
            {
                CloseHandle(snap);
                return Some(entry.th32_process_id);
            }
            ok = Process32NextW(snap, &mut entry);
        }
        CloseHandle(snap);
    }
    None
}

pub fn set_dark_title_bar(hwnd: HWND) {
    let value: BOOL = 1;
    unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &value as *const BOOL as *const c_void,
            std::mem::size_of::<BOOL>() as DWORD,
        );
    }
}

pub fn focus_window_titled(title: &str) {
    let title = wide(title);
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
        if !hwnd.is_null() {
            if IsIconic(hwnd) != 0 {
                ShowWindow(hwnd, SW_RESTORE);
            }
            SetForegroundWindow(hwnd);
        }
    }
}

pub fn key_is_down(vk: i32) -> bool {
    unsafe { (GetAsyncKeyState(vk) as u16 & 0x8000) != 0 }
}

pub fn foreground_window_pid() -> Option<u32> {
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.is_null() {
        return None;
    }
    let mut pid: DWORD = 0;
    unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    Some(pid)
}

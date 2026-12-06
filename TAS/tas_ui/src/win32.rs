#![allow(clippy::upper_case_acronyms)]

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64, Ordering};

type HANDLE = *mut c_void;
type HWND = *mut c_void;
type HDC = *mut c_void;
type DWORD = u32;
type BOOL = i32;
type WPARAM = usize;
type LPARAM = isize;
type LRESULT = isize;

const TH32CS_SNAPPROCESS: DWORD = 0x0000_0002;
const PROCESS_QUERY_LIMITED_INFORMATION: DWORD = 0x1000;
const STILL_ACTIVE: DWORD = 259;
const MAX_PATH: usize = 260;
const INVALID_HANDLE_VALUE: HANDLE = -1isize as *mut c_void;
const DWMWA_USE_IMMERSIVE_DARK_MODE: DWORD = 20;
const SW_RESTORE: i32 = 9;
const GWLP_WNDPROC: i32 = -4;
const WM_DESTROY: u32 = 0x0002;
const WM_SIZE: u32 = 0x0005;
const WM_PAINT: u32 = 0x000F;
const WM_CANCELMODE: u32 = 0x001F;
const WM_WINDOWPOSCHANGED: u32 = 0x0047;
const WM_NCDESTROY: u32 = 0x0082;
const WM_SIZING: u32 = 0x0214;
const WM_ENTERSIZEMOVE: u32 = 0x0231;
const WM_EXITSIZEMOVE: u32 = 0x0232;
const SWP_NOSIZE: u32 = 0x0001;
const SWP_NOMOVE: u32 = 0x0002;
const SWP_NOZORDER: u32 = 0x0004;
const SWP_NOACTIVATE: u32 = 0x0010;
const RDW_INTERNALPAINT: u32 = 0x0002;
const DRAG_PAINT_INTERVAL_MS: u64 = 33;

static CACHED_SUPREME_PID: AtomicU32 = AtomicU32::new(0);
static ORIG_WNDPROC: AtomicIsize = AtomicIsize::new(0);
static IN_SIZE_MOVE: AtomicBool = AtomicBool::new(false);
static IS_RESIZING: AtomicBool = AtomicBool::new(false);
static LAST_DRAG_PAINT_MS: AtomicU64 = AtomicU64::new(0);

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

#[repr(C)]
struct WindowPos {
    hwnd: HWND,
    hwnd_insert_after: HWND,
    x: i32,
    y: i32,
    cx: i32,
    cy: i32,
    flags: u32,
}

#[repr(C)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
struct PaintStruct {
    hdc: HDC,
    f_erase: BOOL,
    rc_paint: Rect,
    f_restore: BOOL,
    f_inc_update: BOOL,
    rgb_reserved: [u8; 32],
}

extern "system" {
    fn CreateToolhelp32Snapshot(flags: DWORD, pid: DWORD) -> HANDLE;
    fn Process32FirstW(snap: HANDLE, entry: *mut ProcessEntry32W) -> BOOL;
    fn Process32NextW(snap: HANDLE, entry: *mut ProcessEntry32W) -> BOOL;
    fn OpenProcess(access: DWORD, inherit: BOOL, pid: DWORD) -> HANDLE;
    fn GetExitCodeProcess(handle: HANDLE, exit_code: *mut DWORD) -> BOOL;
    fn QueryFullProcessImageNameW(
        handle: HANDLE,
        flags: DWORD,
        exe_name: *mut u16,
        size: *mut DWORD,
    ) -> BOOL;
    fn CloseHandle(h: HANDLE) -> BOOL;
    fn FindWindowW(class: *const u16, title: *const u16) -> HWND;
    fn IsIconic(hwnd: HWND) -> BOOL;
    fn ShowWindow(hwnd: HWND, cmd_show: i32) -> BOOL;
    fn SetForegroundWindow(hwnd: HWND) -> BOOL;
    fn GetForegroundWindow() -> HWND;
    fn GetWindowThreadProcessId(hwnd: HWND, pid: *mut DWORD) -> DWORD;
    fn GetAsyncKeyState(vk: i32) -> i16;
    fn DwmSetWindowAttribute(hwnd: HWND, attr: DWORD, value: *const c_void, size: DWORD) -> i32;
    fn SetWindowLongPtrW(hwnd: HWND, index: i32, new_long: isize) -> isize;
    fn CallWindowProcW(prev: isize, hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT;
    fn DefWindowProcW(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT;
    fn BeginPaint(hwnd: HWND, ps: *mut PaintStruct) -> HDC;
    fn EndPaint(hwnd: HWND, ps: *const PaintStruct) -> BOOL;
    fn GetWindowRect(hwnd: HWND, rect: *mut Rect) -> BOOL;
    fn RedrawWindow(hwnd: HWND, rect: *const Rect, rgn: *mut c_void, flags: u32) -> BOOL;
    fn GetTickCount64() -> u64;
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

const SUPREME_EXE_NAMES: [&str; 2] = ["Supreme.exe", "Supreme_v1.035.exe"];

fn is_supreme_image_path(path: &[u16]) -> bool {
    let base_start = path
        .iter()
        .rposition(|&c| c == b'\\' as u16 || c == b'/' as u16)
        .map_or(0, |idx| idx + 1);
    let base = &path[base_start..];
    SUPREME_EXE_NAMES.iter().any(|name| {
        let target: Vec<u16> = name.encode_utf16().collect();
        utf16_eq_ignore_ascii_case(base, &target)
    })
}

fn is_supreme_pid_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return false;
        }
        let mut code: DWORD = 0;
        let active = GetExitCodeProcess(handle, &mut code) != 0 && code == STILL_ACTIVE;
        let matches_image = if active {
            let mut buf = [0u16; 512];
            let mut len = buf.len() as DWORD;
            QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len) != 0
                && is_supreme_image_path(&buf[..len as usize])
        } else {
            false
        };
        CloseHandle(handle);
        matches_image
    }
}

pub fn find_supreme_pid() -> Option<u32> {
    let cached = CACHED_SUPREME_PID.load(Ordering::Relaxed);
    if is_supreme_pid_alive(cached) {
        return Some(cached);
    }
    let found = find_process_pid(&SUPREME_EXE_NAMES);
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

fn is_move_only_windowpos(flags: u32) -> bool {
    (flags & SWP_NOSIZE) != 0 && (flags & SWP_NOMOVE) == 0
}

fn should_throttle_drag_paint(now_ms: u64, last_ms: u64) -> bool {
    now_ms.wrapping_sub(last_ms) < DRAG_PAINT_INTERVAL_MS
}

unsafe extern "system" fn drag_wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_ENTERSIZEMOVE => {
            IN_SIZE_MOVE.store(true, Ordering::Relaxed);
            IS_RESIZING.store(false, Ordering::Relaxed);
            LAST_DRAG_PAINT_MS.store(GetTickCount64(), Ordering::Relaxed);
        }
        WM_EXITSIZEMOVE => {
            let was_moving = IN_SIZE_MOVE.swap(false, Ordering::Relaxed)
                && !IS_RESIZING.swap(false, Ordering::Relaxed);
            let orig = ORIG_WNDPROC.load(Ordering::Relaxed);
            let res = if orig != 0 {
                CallWindowProcW(orig, hwnd, msg, wp, lp)
            } else {
                DefWindowProcW(hwnd, msg, wp, lp)
            };
            if was_moving {
                let mut rect: Rect = std::mem::zeroed();
                if orig != 0 && GetWindowRect(hwnd, &mut rect) != 0 {
                    let wp_final = WindowPos {
                        hwnd,
                        hwnd_insert_after: std::ptr::null_mut(),
                        x: rect.left,
                        y: rect.top,
                        cx: rect.right - rect.left,
                        cy: rect.bottom - rect.top,
                        flags: SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                    };
                    CallWindowProcW(
                        orig,
                        hwnd,
                        WM_WINDOWPOSCHANGED,
                        0,
                        &wp_final as *const WindowPos as LPARAM,
                    );
                }
                RedrawWindow(
                    hwnd,
                    std::ptr::null(),
                    std::ptr::null_mut(),
                    RDW_INTERNALPAINT,
                );
            }
            return res;
        }
        WM_CANCELMODE | WM_DESTROY | WM_NCDESTROY => {
            IN_SIZE_MOVE.store(false, Ordering::Relaxed);
            IS_RESIZING.store(false, Ordering::Relaxed);
        }
        WM_SIZING | WM_SIZE if IN_SIZE_MOVE.load(Ordering::Relaxed) => {
            IS_RESIZING.store(true, Ordering::Relaxed);
        }
        WM_WINDOWPOSCHANGED if IN_SIZE_MOVE.load(Ordering::Relaxed) && lp != 0 => {
            let pos = &*(lp as *const WindowPos);
            if (pos.flags & SWP_NOSIZE) == 0 {
                IS_RESIZING.store(true, Ordering::Relaxed);
            } else if !IS_RESIZING.load(Ordering::Relaxed) && is_move_only_windowpos(pos.flags) {
                return DefWindowProcW(hwnd, msg, wp, lp);
            }
        }
        WM_PAINT
            if IN_SIZE_MOVE.load(Ordering::Relaxed) && !IS_RESIZING.load(Ordering::Relaxed) =>
        {
            let now = GetTickCount64();
            let last = LAST_DRAG_PAINT_MS.load(Ordering::Relaxed);
            if should_throttle_drag_paint(now, last) {
                let mut ps: PaintStruct = std::mem::zeroed();
                BeginPaint(hwnd, &mut ps);
                EndPaint(hwnd, &ps);
                return 0;
            }
            LAST_DRAG_PAINT_MS.store(now, Ordering::Relaxed);
        }
        _ => {}
    }
    let orig = ORIG_WNDPROC.load(Ordering::Relaxed);
    let res = if orig != 0 {
        CallWindowProcW(orig, hwnd, msg, wp, lp)
    } else {
        DefWindowProcW(hwnd, msg, wp, lp)
    };
    if msg == WM_NCDESTROY {
        ORIG_WNDPROC.store(0, Ordering::Relaxed);
    }
    res
}

pub fn install_drag_subclass(hwnd: HWND) {
    if hwnd.is_null() || ORIG_WNDPROC.load(Ordering::Relaxed) != 0 {
        return;
    }
    let hook = drag_wndproc as *const () as isize;
    unsafe {
        let prev = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, hook);
        if prev != 0 && prev != hook {
            ORIG_WNDPROC.store(prev, Ordering::Relaxed);
        }
    }
}

static LATCHED_GLOBAL_KEY_EDGES: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

pub fn latch_global_key_edges(mask: u8) {
    if mask != 0 {
        LATCHED_GLOBAL_KEY_EDGES.fetch_or(mask, Ordering::Release);
    }
}

pub fn take_latched_global_key_edges() -> u8 {
    LATCHED_GLOBAL_KEY_EDGES.swap(0, Ordering::AcqRel)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn move_only_windowpos_requires_nosize_without_nomove() {
        assert!(is_move_only_windowpos(SWP_NOSIZE));
        assert!(is_move_only_windowpos(SWP_NOSIZE | 0x0014));
        assert!(!is_move_only_windowpos(0));
        assert!(!is_move_only_windowpos(SWP_NOMOVE));
        assert!(!is_move_only_windowpos(SWP_NOSIZE | SWP_NOMOVE));
    }

    #[test]
    fn drag_paint_throttle_bounds_and_wraparound() {
        assert!(should_throttle_drag_paint(100, 100));
        assert!(should_throttle_drag_paint(132, 100));
        assert!(!should_throttle_drag_paint(133, 100));
        assert!(should_throttle_drag_paint(10, u64::MAX - 10));
        assert!(!should_throttle_drag_paint(40, u64::MAX - 10));
    }

    #[test]
    fn supreme_image_path_matches_game_executables_and_rejects_reused_pids() {
        let to_u16 = |s: &str| -> Vec<u16> { s.encode_utf16().collect() };
        assert!(is_supreme_image_path(&to_u16(
            r"T:\Games\SupremeORIG\Supreme.exe"
        )));
        assert!(is_supreme_image_path(&to_u16(
            r"C:\Games\SUPREME_V1.035.EXE"
        )));
        assert!(is_supreme_image_path(&to_u16("supreme.exe")));
        assert!(!is_supreme_image_path(&to_u16(
            r"C:\Windows\System32\notepad.exe"
        )));
        assert!(!is_supreme_image_path(&to_u16(
            r"T:\Games\Supreme.exe\other.exe"
        )));
        assert!(!is_supreme_image_path(&to_u16("")));
    }
}

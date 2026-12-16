use std::ffi::CString;
use std::sync::atomic::{AtomicU32, Ordering};

use crate::state::{
    rider_pair, TasCommand, TasSharedState, TAS_SHARED_MEMORY_NAME, TAS_SHARED_VERSION,
};
use crate::{physics_mode_label, rider_label, transport};

type Handle = *mut std::ffi::c_void;
const FILE_MAP_ALL_ACCESS: u32 = 0xF001F;

#[repr(C)]
struct MemoryBasicInformation {
    base_address: *mut std::ffi::c_void,
    allocation_base: *mut std::ffi::c_void,
    allocation_protect: u32,
    #[cfg(target_pointer_width = "64")]
    partition_id: u16,
    region_size: usize,
    state: u32,
    protect: u32,
    type_: u32,
}

extern "system" {
    #[cfg(any(test, feature = "test-mapping"))]
    fn CreateFileMappingA(
        file: Handle,
        attrs: *const std::ffi::c_void,
        protect: u32,
        size_high: u32,
        size_low: u32,
        name: *const u8,
    ) -> Handle;
    fn OpenFileMappingA(desired_access: u32, inherit_handle: i32, name: *const u8) -> Handle;
    fn MapViewOfFile(
        file_mapping: Handle,
        desired_access: u32,
        offset_high: u32,
        offset_low: u32,
        bytes_to_map: usize,
    ) -> *mut std::ffi::c_void;
    fn VirtualQuery(
        address: *const std::ffi::c_void,
        buffer: *mut MemoryBasicInformation,
        length: usize,
    ) -> usize;
    fn GetLastError() -> u32;
    fn UnmapViewOfFile(base_address: *const std::ffi::c_void) -> i32;
    fn CloseHandle(handle: Handle) -> i32;
}

unsafe fn mapped_region_size(view: *const std::ffi::c_void) -> Option<usize> {
    let mut mbi = std::mem::zeroed::<MemoryBasicInformation>();
    let ret = VirtualQuery(
        view,
        &mut mbi,
        std::mem::size_of::<MemoryBasicInformation>(),
    );
    (ret >= std::mem::size_of::<MemoryBasicInformation>()).then_some(mbi.region_size)
}

pub struct TasSharedMemoryClient {
    handle: Handle,
    ptr: *mut TasSharedState,
}

unsafe impl Send for TasSharedMemoryClient {}
unsafe impl Sync for TasSharedMemoryClient {}

impl TasSharedMemoryClient {
    pub fn open() -> Result<Self, String> {
        if cfg!(test) {
            return Err("Unit tests must not open the live game mapping".into());
        }
        let name = CString::new(TAS_SHARED_MEMORY_NAME).unwrap();
        unsafe {
            let handle = OpenFileMappingA(FILE_MAP_ALL_ACCESS, 0, name.as_ptr() as *const u8);
            if handle.is_null() {
                return Err(format!(
                    "OpenFileMappingA failed (err {}; is TAS_Helper.dll loaded?)",
                    GetLastError()
                ));
            }

            let view = MapViewOfFile(handle, FILE_MAP_ALL_ACCESS, 0, 0, 0);
            if view.is_null() {
                let err = GetLastError();
                CloseHandle(handle);
                return Err(format!("MapViewOfFile failed (err {err})"));
            }
            let min_size = std::mem::size_of::<TasSharedState>();
            match mapped_region_size(view) {
                Some(size) if size >= min_size => {}
                other => {
                    UnmapViewOfFile(view);
                    CloseHandle(handle);
                    return Err(format!(
                        "Shared mapping too small: need at least {min_size} bytes, got {:?}",
                        other
                    ));
                }
            }
            let ptr = view as *mut TasSharedState;

            let version = std::ptr::read_volatile(std::ptr::addr_of!((*ptr).version));
            std::sync::atomic::fence(Ordering::Acquire);
            if version != TAS_SHARED_VERSION {
                UnmapViewOfFile(ptr as *const _);
                CloseHandle(handle);
                return Err(format!(
                    "Version mismatch: expected {}, got {}",
                    TAS_SHARED_VERSION, version
                ));
            }

            Ok(Self { handle, ptr })
        }
    }

    #[cfg(any(test, feature = "test-mapping"))]
    pub fn new_test_mapping() -> Self {
        unsafe {
            let handle = CreateFileMappingA(
                (-1isize) as Handle,
                std::ptr::null(),
                0x04,
                0,
                std::mem::size_of::<TasSharedState>() as u32,
                std::ptr::null(),
            );
            assert!(!handle.is_null(), "CreateFileMappingA failed");
            let ptr = MapViewOfFile(handle, FILE_MAP_ALL_ACCESS, 0, 0, 0) as *mut TasSharedState;
            if ptr.is_null() {
                CloseHandle(handle);
                panic!("MapViewOfFile failed");
            }
            (*ptr).version = TAS_SHARED_VERSION;
            Self { handle, ptr }
        }
    }

    pub fn state(&self) -> &TasSharedState {
        unsafe { &*self.ptr }
    }

    pub fn state_mut(&mut self) -> &mut TasSharedState {
        unsafe { &mut *self.ptr }
    }

    pub fn send_command(&mut self, cmd: TasCommand) {
        unsafe {
            let cmd_ptr = std::ptr::addr_of_mut!((*self.ptr).command);
            (&*(cmd_ptr.cast::<AtomicU32>())).store(cmd as u32, Ordering::Release);
        }
    }

    fn command_word(&self) -> u32 {
        unsafe {
            let cmd_ptr = std::ptr::addr_of!((*self.ptr).command);
            (&*(cmd_ptr.cast::<AtomicU32>())).load(Ordering::Acquire)
        }
    }

    pub fn command_idle(&self) -> bool {
        self.command_word() == TasCommand::Idle as u32
    }

    pub fn fpu_control_word(&self) -> u32 {
        unsafe { std::ptr::read_volatile(&self.state().fpu_control_word) }
    }

    pub fn renderer_id(&self) -> u32 {
        unsafe { std::ptr::read_volatile(&self.state().renderer_id) }
    }

    pub fn physics_mode(&self) -> Option<String> {
        physics_mode_label(self.renderer_id(), self.fpu_control_word())
    }

    pub fn rider(&self) -> Option<String> {
        let (character, stance) = rider_pair(self.state());
        rider_label(character, stance)
    }

    pub fn mode_volatile(&self) -> u32 {
        unsafe { std::ptr::read_volatile(&self.state().mode) }
    }

    pub fn frame_count_volatile(&self) -> u32 {
        unsafe { std::ptr::read_volatile(&self.state().frame_count) }
    }

    pub fn game_in_game_volatile(&self) -> u32 {
        unsafe { std::ptr::read_volatile(&self.state().game_in_game) }
    }

    pub fn playback_pos_volatile(&self) -> u32 {
        unsafe { std::ptr::read_volatile(&self.state().playback_pos) }
    }

    pub fn recorded_count_volatile(&self) -> u32 {
        unsafe { std::ptr::read_volatile(&self.state().recorded_count) }
    }

    pub fn restart_state(&self) -> u32 {
        unsafe { std::ptr::read_volatile(&self.state().restart_state) }
    }

    pub fn reset_restart_state(&mut self) {
        unsafe { std::ptr::write_volatile(std::ptr::addr_of_mut!((*self.ptr).restart_state), 0) }
    }
}

impl Drop for TasSharedMemoryClient {
    fn drop(&mut self) {
        unsafe {
            if !self.ptr.is_null() {
                UnmapViewOfFile(self.ptr as *const _);
            }
            if !self.handle.is_null() {
                CloseHandle(self.handle);
            }
        }
    }
}

impl transport::TransportPort for TasSharedMemoryClient {
    fn send_command(&mut self, cmd: TasCommand) {
        self.send_command(cmd);
    }
    fn command_idle(&self) -> bool {
        self.command_idle()
    }
    fn mode(&self) -> u32 {
        self.mode_volatile()
    }
    fn restart_state(&self) -> u32 {
        self.restart_state()
    }
    fn reset_restart_state(&mut self) {
        self.reset_restart_state();
    }
    fn playback_pos(&self) -> u32 {
        let pos = self.playback_pos_volatile();
        std::sync::atomic::fence(std::sync::atomic::Ordering::Acquire);
        pos
    }
    fn play_coords(&self) -> &[[f32; 3]] {
        &self.state().play_coords[..]
    }
    fn rec_coords(&self) -> &[[f32; 3]] {
        &self.state().rec_coords[..]
    }
    fn recorded_count(&self) -> u32 {
        let count = self.recorded_count_volatile();
        std::sync::atomic::fence(std::sync::atomic::Ordering::Acquire);
        count
    }
    fn gate_index(&self) -> u32 {
        let gate = unsafe { std::ptr::read_volatile(&self.state().gate_index) };
        std::sync::atomic::fence(std::sync::atomic::Ordering::Acquire);
        gate
    }
    fn set_continue_from_frame(&mut self, frame: u32) {
        unsafe {
            std::ptr::write_volatile(
                std::ptr::addr_of_mut!((*self.ptr).continue_from_frame),
                frame,
            )
        }
    }
    fn set_gate_align_rec(&mut self, frame: u32) {
        unsafe {
            std::ptr::write_volatile(std::ptr::addr_of_mut!((*self.ptr).gate_align_rec), frame)
        }
    }
    fn set_input_model(&mut self, model: u32) {
        unsafe { std::ptr::write_volatile(std::ptr::addr_of_mut!((*self.ptr).input_model), model) }
    }
    fn set_playback_speed(&mut self, speed: f32) {
        unsafe {
            std::ptr::write_volatile(std::ptr::addr_of_mut!((*self.ptr).playback_speed), speed)
        }
    }
    fn arm_generation(&self) -> u32 {
        let gen = unsafe { std::ptr::read_volatile(&self.state().arm_generation) };
        std::sync::atomic::fence(std::sync::atomic::Ordering::Acquire);
        gen
    }
    fn capture_ok(&self) -> bool {
        let ok = unsafe { std::ptr::read_volatile(&self.state().capture_ok) != 0 };
        std::sync::atomic::fence(std::sync::atomic::Ordering::Acquire);
        ok
    }
    fn approve_cont_splice(&mut self) {
        std::sync::atomic::fence(std::sync::atomic::Ordering::Release);
        unsafe {
            std::ptr::write_volatile(std::ptr::addr_of_mut!((*self.ptr).cont_splice_approved), 1)
        }
    }
    fn request_ownership(&mut self, kind: u32) -> u32 {
        crate::owner::owner_request_submit(
            self.state_mut(),
            kind,
            crate::owner::current_process_identity(),
        )
    }
    fn ownership_answer(&self, seq: u32) -> Option<crate::owner::OwnerAnswer> {
        crate::owner::owner_request_answer(self.state(), seq, std::process::id())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unit_tests_cannot_open_live_game_memory() {
        let mut a = TasSharedMemoryClient::new_test_mapping();
        let b = TasSharedMemoryClient::new_test_mapping();
        a.send_command(TasCommand::ArmRec);
        assert_eq!(b.state().command, TasCommand::Idle as u32);
    }

    #[test]
    fn restart_state_helpers() {
        let mut client = TasSharedMemoryClient::new_test_mapping();
        client.state_mut().restart_state = 2;
        assert_eq!(client.restart_state(), 2);
        client.reset_restart_state();
        assert_eq!(client.restart_state(), 0);
    }

    #[test]
    fn test_mapping_region_covers_shared_state() {
        let client = TasSharedMemoryClient::new_test_mapping();
        let size = unsafe { mapped_region_size(client.ptr.cast()) };
        assert!(size.is_some_and(|n| n >= std::mem::size_of::<TasSharedState>()));
    }
}

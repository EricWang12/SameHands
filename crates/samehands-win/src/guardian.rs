//! The supervisor's slot ledger (design §4.16, "GuardianBlock"): a 4 KiB anonymous shared mapping
//! created by the supervisor and inherited by the worker. The injector (single writer) records
//! every key it injected down and has not released; after a worker crash the supervisor sends the
//! matching key-ups so no synthetic modifier stays stuck.

use crate::util::OwnedHandle;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use windows_sys::Win32::Foundation::{HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
use windows_sys::Win32::System::Memory::{
    CreateFileMappingW, FILE_MAP_ALL_ACCESS, MapViewOfFile, PAGE_READWRITE,
};

pub const SLOTS: usize = 32;
const MAGIC: u64 = u64::from_le_bytes(*b"SAMEHAND");

#[repr(C)]
pub struct GuardianBlock {
    pub magic: AtomicU64,
    pub version: AtomicU32,
    pub worker_pid: AtomicU32,
    pub heartbeat_ms: AtomicU64,
    /// 0 starting, 1 running, 2 clean exit requested.
    pub state: AtomicU32,
    _pad: AtomicU32,
    /// Each slot: 0 = empty, else `1<<63 | ext<<32 | scan<<8 | vk`.
    pub slots: [AtomicU64; SLOTS],
}

pub fn encode_slot(vk: u16, scan: u16, extended: bool) -> u64 {
    (1u64 << 63) | ((extended as u64) << 32) | ((scan as u64 & 0xFFFF) << 8) | (vk as u64 & 0xFF)
}

pub fn decode_slot(v: u64) -> Option<(u16, u16, bool)> {
    if v == 0 {
        return None;
    }
    Some(((v & 0xFF) as u16, ((v >> 8) & 0xFFFF) as u16, (v >> 32) & 1 == 1))
}

/// A mapped GuardianBlock (owned by the supervisor or the worker).
pub struct Guardian {
    pub handle: OwnedHandle,
    ptr: *const GuardianBlock,
}

// SAFETY: the block contains only atomics; the mapping lives as long as `Guardian`.
unsafe impl Send for Guardian {}
// SAFETY: as above.
unsafe impl Sync for Guardian {}

impl Guardian {
    /// Create an inheritable anonymous mapping (supervisor).
    pub fn create() -> Option<Guardian> {
        let sa = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: std::ptr::null_mut(),
            bInheritHandle: 1,
        };
        // SAFETY: pagefile-backed mapping of 4 KiB; valid SECURITY_ATTRIBUTES.
        let h = unsafe {
            CreateFileMappingW(INVALID_HANDLE_VALUE, &sa, PAGE_READWRITE, 0, 4096, std::ptr::null())
        };
        let g = Self::map(OwnedHandle(h))?;
        g.block().magic.store(MAGIC, Ordering::SeqCst);
        g.block().version.store(1, Ordering::SeqCst);
        Some(g)
    }

    /// Map an inherited handle (worker).
    pub fn open(handle_value: usize) -> Option<Guardian> {
        let g = Self::map(OwnedHandle(handle_value as HANDLE))?;
        (g.block().magic.load(Ordering::SeqCst) == MAGIC).then_some(g)
    }

    fn map(h: OwnedHandle) -> Option<Guardian> {
        if !h.is_valid() {
            return None;
        }
        // SAFETY: valid mapping handle; we map the whole 4 KiB section.
        let view = unsafe { MapViewOfFile(h.0, FILE_MAP_ALL_ACCESS, 0, 0, 4096) };
        if view.Value.is_null() {
            return None;
        }
        Some(Guardian { handle: h, ptr: view.Value as *const GuardianBlock })
    }

    pub fn block(&self) -> &GuardianBlock {
        // SAFETY: the view is at least 4 KiB, page-aligned, zero-initialized, and only holds
        // atomics; it stays mapped for the lifetime of `self` (we never unmap).
        unsafe { &*self.ptr }
    }

    /// Record an injected down (before SendInput).
    pub fn add(&self, vk: u16, scan: u16, ext: bool) {
        let v = encode_slot(vk, scan, ext);
        let b = self.block();
        if b.slots.iter().any(|s| s.load(Ordering::Acquire) == v) {
            return;
        }
        for s in &b.slots {
            if s.compare_exchange(0, v, Ordering::AcqRel, Ordering::Acquire).is_ok() {
                return;
            }
        }
    }

    /// Clear after the matching up was sent (or passed natively).
    pub fn remove(&self, vk: u16, scan: u16, ext: bool) {
        let v = encode_slot(vk, scan, ext);
        for s in &self.block().slots {
            let _ = s.compare_exchange(v, 0, Ordering::AcqRel, Ordering::Acquire);
        }
    }

    pub fn clear_all(&self) {
        for s in &self.block().slots {
            s.store(0, Ordering::Release);
        }
    }

    pub fn entries(&self) -> Vec<(u16, u16, bool)> {
        self.block().slots.iter().filter_map(|s| decode_slot(s.load(Ordering::Acquire))).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slot_round_trip() {
        assert_eq!(decode_slot(encode_slot(0xA4, 0x38, false)), Some((0xA4, 0x38, false)));
        assert_eq!(decode_slot(encode_slot(0x5B, 0x5B, true)), Some((0x5B, 0x5B, true)));
        assert_eq!(decode_slot(0), None);
    }
}

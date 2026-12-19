// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2025-2026 Seyud
// Copyright (c) 2026 KOWX712 (PlayIntegrityFix adaptations)
// Adapted from Device Faker: https://github.com/Seyud/device_faker

//! Neutral anonymous VMA naming (`linker_alloc`) with one-time kernel capability probing.

use std::{
    ffi::{CStr, c_void},
    io,
    sync::{
        OnceLock,
        atomic::{AtomicU8, Ordering},
    },
};

use rustix::mm::{MapFlags, ProtFlags, mmap_anonymous, munmap};

use crate::{pif_info, pif_warn, procmaps};

pub const CLONE_ANON_NAME: &CStr = c"linker_alloc";
pub const CLONE_ANON_NAME_STR: &str = "linker_alloc";

/// 0 = unknown, 1 = supported, 2 = unsupported.
static ANON_NAME_STATE: AtomicU8 = AtomicU8::new(0);

pub fn anon_naming_available() -> bool {
    ANON_NAME_STATE.load(Ordering::Relaxed) == 1
}

/// Allocates a private RW anonymous mapping (`MAP_PRIVATE | MAP_ANONYMOUS`).
pub unsafe fn anonymous_mapping(size: usize) -> io::Result<*mut c_void> {
    unsafe {
        mmap_anonymous(
            std::ptr::null_mut(),
            size,
            ProtFlags::READ | ProtFlags::WRITE,
            MapFlags::PRIVATE,
        )
    }
    .map_err(io::Error::from)
}

/// Attempts to label an anonymous VMA as `linker_alloc`.
/// Probes once on a throwaway mapping so older 4.x OEM kernels that show
/// `[anon:<fault>]` permanently fall back to unnamed mappings.
pub fn name_anon_vma(ptr: *mut c_void, size: usize) {
    match ANON_NAME_STATE.load(Ordering::Relaxed) {
        1 => {
            set_anon_name(ptr, size);
        }
        2 => {}
        _ => {
            let ok = probe_anon_naming();
            pif_info!("VMA anon naming probe: ok={ok}");
            if ok {
                ANON_NAME_STATE.store(1, Ordering::Relaxed);
                set_anon_name(ptr, size);
            } else {
                ANON_NAME_STATE.store(2, Ordering::Relaxed);
                pif_warn!("VMA anon naming unusable on this kernel; clones stay unnamed");
            }
        }
    }
}

fn probe_anon_naming() -> bool {
    let size = 0x20000usize;
    let Ok(page) = (unsafe { anonymous_mapping(size) }) else {
        return false;
    };
    let set_ok = set_anon_name(page, size);
    let name_ok = anon_vmas_named(&[page as usize], CLONE_ANON_NAME_STR)[0];
    let _ = unsafe { munmap(page, size) };
    set_ok && name_ok
}

/// Labels `[ptr, ptr + size)` with a process-lifetime heap-leaked C string so the
/// pointer remains valid even after `dlclose` on kernels that do not copy the string.
pub fn set_anon_name(ptr: *mut c_void, size: usize) -> bool {
    let region = unsafe { std::slice::from_raw_parts(ptr.cast::<u8>(), size) };
    rustix::process::set_virtual_memory_region_name(region, Some(leaked_anon_name())).is_ok()
}

fn leaked_anon_name() -> &'static CStr {
    static NAME: OnceLock<&'static CStr> = OnceLock::new();
    NAME.get_or_init(|| {
        let bytes: &'static [u8] = Box::leak(
            CLONE_ANON_NAME
                .to_bytes_with_nul()
                .to_vec()
                .into_boxed_slice(),
        );
        unsafe { CStr::from_bytes_with_nul_unchecked(bytes) }
    })
}

/// Checks in a single `/proc/self/maps` read which start addresses carry `[anon:<want>]`.
///
/// Adjacent anonymous mappings with identical permissions and VMA name are coalesced by
/// the Linux kernel into a single VMA entry, so membership is checked via range containment
/// (`region.start <= start < region.end`) rather than exact `region.start` equality.
pub fn anon_vmas_named(starts: &[usize], want: &str) -> Vec<bool> {
    let Ok(text) = std::fs::read_to_string(procmaps::SELF_MAPS) else {
        return vec![false; starts.len()];
    };
    check_vmas_named_in_maps(&text, starts, want)
}

fn check_vmas_named_in_maps(maps_text: &str, starts: &[usize], want: &str) -> Vec<bool> {
    let mut named = vec![false; starts.len()];
    for region in procmaps::regions(maps_text) {
        let matches_name = anon_name_of(region.path) == want;
        for (slot, &start) in starts.iter().enumerate() {
            if start >= region.start && start < region.end {
                named[slot] = matches_name;
            }
        }
    }
    named
}

fn anon_name_of(path: &str) -> &str {
    path.rfind("[anon:")
        .map_or("", |pos| path[pos + "[anon:".len()..].trim_end_matches(']'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_anon_name() {
        assert_eq!(anon_name_of("[anon:linker_alloc]"), "linker_alloc");
        assert_eq!(anon_name_of("[anon:<fault>]"), "<fault>");
        assert_eq!(anon_name_of("/dev/__properties__/build_prop"), "");
    }

    #[test]
    fn coalesced_vmas_all_match_contained_clone_starts() {
        let maps = "\
7f112fed9000-7f112ffd9000 r--p 00000000 00:00 0 [anon:linker_alloc]\n\
7f1130000000-7f1130020000 r--p 00000000 00:00 0 [anon:<fault>]\n";
        let starts = [
            0x7f11_2ffb_9000,
            0x7f11_2ff9_9000,
            0x7f11_2fed_9000,
            0x7f11_3000_0000,
        ];
        assert_eq!(
            check_vmas_named_in_maps(maps, &starts, CLONE_ANON_NAME_STR),
            vec![true, true, true, false]
        );
    }
}

// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2025-2026 Seyud
// Copyright (c) 2026 KOWX712 (PlayIntegrityFix adaptations)
// Adapted from Device Faker: https://github.com/Seyud/device_faker

//! Heap-allocated readable SELinux context label for `ContextNode::context_`.
//!
//! After `pre_app_specialize`, bionic runs `ContextNode::ResetAccess()` which checks
//! `access("/dev/__properties__/<context_>", R_OK)` and unmaps `pa_` on failure.
//! Relabeling cloned/synthesized nodes to `u:object_r:default_prop:s0` preserves them
//! without altering property routing (which is driven by `property_info`).

use std::sync::atomic::{AtomicUsize, Ordering};

/// Returns a stable heap pointer (leaked for process lifetime, surviving `dlclose`)
/// to `"u:object_r:default_prop:s0\0"`.
pub fn readable_context_label() -> usize {
    static PTR: AtomicUsize = AtomicUsize::new(0);
    let existing = PTR.load(Ordering::Acquire);
    if existing != 0 {
        return existing;
    }
    let bytes: &'static [u8] = Box::leak(b"u:object_r:default_prop:s0\0".to_vec().into_boxed_slice());
    let ptr = bytes.as_ptr() as usize;
    PTR.store(ptr, Ordering::Release);
    ptr
}

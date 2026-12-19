// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2025-2026 Seyud
// Copyright (c) 2026 KOWX712 (PlayIntegrityFix multi-ABI & zero-TLS adaptations)
// Adapted from Device Faker: https://github.com/Seyud/device_faker

//! Per-process COW property spoofing engine.
//!
//! Creates private read-only anonymous clones of touched `/dev/__properties__/*`
//! areas, repoints bionic's `ContextNode` table (`arm64-v8a`, `armeabi-v7a`, `x86_64`),
//! relabels `ContextNode::context_` so post-specialize `ResetAccess()` preserves them,
//! and cleanly degrades to in-place `MAP_PRIVATE` + `mprotect(PROT_READ)` on Android 8
//! (`ContextsSplit`) or unrecognized bionic layouts.

mod anon_name;
mod area;
mod patch;
mod relabel;
mod synth;

use std::ffi::CString;

use anyhow::{Result, bail};

use crate::{
    config::PropOverride,
    pif_debug, pif_info, pif_warn,
    prop_backend::PropBackend,
    prop_context::PropertyContext,
    sys::system_property_find,
};

use self::{
    area::{CowState, PropAreaMapping, collect_prop_area_mappings, is_build_area},
    patch::{cow_insert_new, cow_patch_existing},
    synth::apply_unreadable_ctx_synth,
};

#[derive(Clone, Copy, Debug, Default)]
pub struct CowStats {
    pub patched: usize,
    pub inserted: usize,
    pub synthesized: usize,
    pub skipped: usize,
}

impl CowStats {
    #[cfg(feature = "verbose-log")]
    pub fn applied(&self) -> usize {
        self.patched + self.inserted + self.synthesized
    }
}

/// Applies per-process COW property spoofing for all resolved entries.
pub fn apply_cow_spoof(props: &[PropOverride]) -> Result<CowStats> {
    if props.is_empty() {
        return Ok(CowStats::default());
    }

    let Some(find_fn) = system_property_find() else {
        bail!("__system_property_find unavailable (dlsym failed)");
    };

    // Load property context routing (Serialized on Android 9+, Split on Android 8).
    let prop_ctx = match PropertyContext::load_default() {
        Ok(ctx) => Some(ctx),
        Err(e) => {
            pif_warn!("PropertyContext::load_default failed: {e}; using fallback routing");
            None
        }
    };

    // Warm up lazy bionic area mappings before snapshotting /proc/self/maps.
    for entry in props {
        if let Ok(ckey) = CString::new(entry.key.as_str()) {
            unsafe { find_fn(ckey.as_ptr()) };
        }
    }

    let mappings = collect_prop_area_mappings();
    if mappings.is_empty() {
        bail!("no /dev/__properties__/* mappings found");
    }

    let build_areas: Vec<&PropAreaMapping> = mappings
        .iter()
        .filter(|m| is_build_area(&m.path) && m.size() >= 128)
        .collect();

    let expected_contexts = prop_ctx.as_ref().and_then(PropertyContext::serialized_num_contexts);
    let backend = match PropBackend::resolve_cached(expected_contexts) {
        Ok(b) => Some(b),
        Err(e) => {
            pif_warn!(
                "prop backend resolve failed ({e:#}); falling back to in-place COW + mprotect(RO)"
            );
            None
        }
    };

    let mut serial_area = CowState::prepare_serial_area(&mappings)?;
    let mut state = CowState::default();
    let mut stats = CowStats::default();

    for entry in props {
        // Skip unmapped contexts for non-explicit properties (unobservable to the app).
        if !entry.explicit
            && let Some(ctx) = prop_ctx.as_ref()
        {
            let routed = ctx.area_path(&entry.key);
            if !mappings.iter().any(|m| m.path == routed) {
                pif_debug!(
                    "COW skip '{}': routed area {routed} unmapped in process",
                    entry.key
                );
                stats.skipped += 1;
                continue;
            }
        }

        match cow_patch_existing(
            &mut state,
            find_fn,
            &entry.key,
            &entry.value,
            &mappings,
            &build_areas,
            serial_area.view_mut(),
            backend,
        ) {
            Ok(true) => stats.patched += 1,
            Ok(false) => {
                if !entry.explicit {
                    // Auto-generated defaults & partition copies are strictly patch-only:
                    // never insert ghost properties absent on this ROM.
                    pif_debug!("COW skip '{}': absent on ROM (patch-only)", entry.key);
                    stats.skipped += 1;
                } else {
                    match cow_insert_new(
                        &mut state,
                        &entry.key,
                        &entry.value,
                        &mappings,
                        prop_ctx.as_ref(),
                        backend,
                    ) {
                        Ok(true) => stats.inserted += 1,
                        Ok(false) => stats.skipped += 1,
                        Err(e) => {
                            pif_warn!("COW insert '{}' failed: {e:#}", entry.key);
                            stats.skipped += 1;
                        }
                    }
                }
            }
            Err(e) => {
                pif_warn!("COW patch '{}' failed: {e:#}", entry.key);
                stats.skipped += 1;
            }
        }
    }

    state.seal_all();

    // Synthesize private areas for explicit custom props whose context is app-unreadable.
    stats.synthesized = apply_unreadable_ctx_synth(props, prop_ctx.as_ref(), backend);

    pif_info!(
        "COW spoof done: {} patched, {} inserted, {} synthesized, {} skipped ({} total)",
        stats.patched,
        stats.inserted,
        stats.synthesized,
        stats.skipped,
        props.len()
    );

    Ok(stats)
}

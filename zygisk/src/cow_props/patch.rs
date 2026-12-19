// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2025-2026 Seyud
// Copyright (c) 2026 KOWX712 (PlayIntegrityFix adaptations)
// Adapted from Device Faker: https://github.com/Seyud/device_faker

//! Existing property COW patching (Phase 1 primary + Phase 2 cross-area) and
//! explicit new property trie insertion.

use std::ffi::CString;

use anyhow::Result;

use crate::{
    pif_debug, pif_info, pif_warn,
    procmaps::PROP_AREA_PREFIX,
    prop_area::{PROP_INFO_LONG_FLAG, PROP_VALUE_MAX, PropAreaView},
    prop_backend::PropBackend,
    prop_context::PropertyContext,
    sys::FnSystemPropertyFind,
};

use super::area::{CowState, PropAreaMapping};

const SIBLING_PROBES: &[(&str, &[&str])] = &[
    (
        "ro.product",
        &["ro.product.model", "ro.product.device", "ro.product.brand"],
    ),
    ("ro.build", &["ro.build.display.id", "ro.build.fingerprint"]),
    ("ro.vendor", &["ro.vendor.build.fingerprint"]),
    ("ro.hardware", &["ro.hardware"]),
    ("persist", &["persist.sys.timezone"]),
    ("ro", &["ro.build.id", "ro.product.model"]),
];

/// Patches an existing property across its primary routed area and any other
/// build-related areas holding a duplicate entry.
#[allow(clippy::too_many_arguments)]
pub fn cow_patch_existing(
    state: &mut CowState,
    find_fn: FnSystemPropertyFind,
    key: &str,
    value: &str,
    mappings: &[PropAreaMapping],
    build_areas: &[&PropAreaMapping],
    serial_pa: &mut PropAreaView,
    backend: Option<&PropBackend>,
) -> Result<bool> {
    let ckey = CString::new(key).map_err(|_| anyhow::anyhow!("invalid property name: {key}"))?;
    let prop_ptr = unsafe { find_fn(ckey.as_ptr()) };
    if prop_ptr.is_null() {
        return Ok(false);
    }

    let primary_orig = state.original_area_start(prop_ptr as usize, mappings);
    let Ok((area_addr, area_size)) = state.writable_area_for(prop_ptr as usize, mappings, backend)
    else {
        return Ok(false);
    };

    let mut area = CowState::open_view(area_addr, area_size)?;
    let Some(data_off) = area.find(key)? else {
        pif_debug!(
            "COW phase1: '{key}' not found in area @{area_addr:#x} (prop_ptr={:#x})",
            prop_ptr as usize
        );
        return Ok(false);
    };

    area.update(data_off, value, serial_pa)
        .map_err(|e| anyhow::anyhow!("COW phase1 update '{key}' failed: {e}"))?;
    pif_debug!("COW phase1: patched '{key}' = '{value}'");

    // Phase 2: patch duplicate entries in other build areas (e.g. build_odm_prop / build_prop).
    let mut cross_patched = 0usize;
    for mapping in build_areas {
        if primary_orig == Some(mapping.start) {
            continue;
        }
        let Some(probe) = CowState::readonly_view(mapping) else {
            continue;
        };
        if !matches!(probe.find(key), Ok(Some(_))) {
            continue;
        }
        let Ok((maddr, msize)) = state.writable_area_for_mapping(mapping, backend) else {
            continue;
        };
        let Ok(mut cross_area) = CowState::open_view(maddr, msize) else {
            continue;
        };
        if let Ok(Some(off)) = cross_area.find(key) {
            match cross_area.update(off, value, serial_pa) {
                Ok(()) => {
                    cross_patched += 1;
                    pif_debug!("COW cross-area: patched '{key}' in {}", mapping.path);
                }
                Err(e) => pif_warn!("COW cross-area update '{key}' in {} failed: {e}", mapping.path),
            }
        }
    }
    if cross_patched > 0 {
        pif_debug!("COW cross-area: '{key}' patched in {cross_patched} extra area(s)");
    }

    Ok(true)
}

/// Inserts an explicit custom property that does not yet exist on the ROM into
/// its routed `prop_area`'s private clone.
pub fn cow_insert_new(
    state: &mut CowState,
    key: &str,
    value: &str,
    mappings: &[PropAreaMapping],
    prop_ctx: Option<&PropertyContext>,
    backend: Option<&PropBackend>,
) -> Result<bool> {
    let target_paths: Vec<String> = if let Some(ctx) = prop_ctx {
        let path = ctx.area_path(key);
        if path.starts_with(PROP_AREA_PREFIX) && mappings.iter().any(|m| m.path == path) {
            vec![path]
        } else {
            pif_debug!("COW insert: routed area {path} for '{key}' not mapped");
            return Ok(false);
        }
    } else {
        resolve_fallback_paths(state, key, mappings)
    };

    if target_paths.is_empty() {
        return Ok(false);
    }

    let mut any_inserted = false;
    for path in &target_paths {
        let Some(mapping) = mappings.iter().find(|m| &m.path == path) else {
            continue;
        };
        let Ok((addr, size)) = state.writable_area_for_mapping(mapping, backend) else {
            continue;
        };
        let Ok(mut area) = CowState::open_view(addr, size) else {
            continue;
        };
        if matches!(area.find(key), Ok(Some(_))) {
            continue;
        }
        match area.emplace(key, value.as_bytes()) {
            Ok(()) => {
                if let Ok(Some(off)) = area.find(key)
                    && let Ok(serial) = area.read_serial(off)
                {
                    let ok = if (serial & PROP_INFO_LONG_FLAG) != 0 {
                        value.len() >= PROP_VALUE_MAX
                    } else {
                        (serial >> 24) as usize == value.len()
                    };
                    if ok {
                        pif_info!(
                            "COW insert: emplaced '{key}' (len={}) into {}",
                            value.len(),
                            mapping.path
                        );
                        any_inserted = true;
                    }
                }
            }
            Err(e) => pif_warn!("COW insert: emplace '{key}' in {} failed: {e}", mapping.path),
        }
    }

    Ok(any_inserted)
}

fn resolve_fallback_paths(
    state: &mut CowState,
    key: &str,
    mappings: &[PropAreaMapping],
) -> Vec<String> {
    let prefix = match key.rfind('.') {
        Some(idx) => &key[..idx],
        None => key,
    };
    if let Some(cached) = state.prefix_area_cache.get(prefix) {
        return cached.clone();
    }

    let probes: &[&str] = SIBLING_PROBES
        .iter()
        .find(|(pfx, _)| {
            prefix == *pfx
                || (prefix.len() > pfx.len()
                    && prefix.starts_with(pfx)
                    && prefix.as_bytes()[pfx.len()] == b'.')
        })
        .map(|(_, p)| *p)
        .unwrap_or(&["ro.product.model", "ro.build.id"]);

    let mut found = Vec::new();
    for mapping in mappings {
        if !mapping.path.starts_with(PROP_AREA_PREFIX)
            || mapping.size() < 128
            || !(mapping.path.contains("build_prop")
                || mapping.path.contains("build_odm_prop")
                || mapping.path.contains("build_vendor_prop")
                || mapping.path.contains("default_prop"))
        {
            continue;
        }
        let Some(area) = CowState::readonly_view(mapping) else {
            continue;
        };
        if probes.iter().any(|p| matches!(area.find(p), Ok(Some(_)))) {
            found.push(mapping.path.clone());
        }
    }
    state
        .prefix_area_cache
        .insert(prefix.to_string(), found.clone());
    found
}

// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2025-2026 Seyud
// Copyright (c) 2026 KOWX712 (PlayIntegrityFix adaptations)
// Adapted from Device Faker: https://github.com/Seyud/device_faker

//! In-process synthesized anonymous property areas for explicit custom properties
//! whose routed SELinux context is unreadable by the app domain.

use std::{
    collections::BTreeMap,
    ffi::{CString, c_void},
};

use anyhow::{Result, bail};
use rustix::mm::{MprotectFlags, mprotect};

use crate::{
    config::PropOverride,
    pif_info, pif_warn,
    procmaps::PROP_AREA_PREFIX,
    prop_area::{AnonPropArea, PropAreaView},
    prop_backend::PropBackend,
    prop_context::PropertyContext,
    sys::{FnSystemPropertyFind, system_property_find},
};

use super::{
    anon_name::name_anon_vma,
    area::{CowState, PropAreaMapping, collect_prop_area_mappings},
    relabel::readable_context_label,
};

/// For explicit `<target>.PROP.<key>=<val>` properties whose routed SELinux context
/// is not mapped in the process (`ContextNode::pa_ == NULL`), synthesizes a private
/// anonymous `prop_area`, emplaces the entries, attaches it to the matching NULL
/// `ContextNode`, and relabels `ContextNode::context_` so post-specialize `ResetAccess`
/// preserves it.
pub fn apply_unreadable_ctx_synth(
    props: &[PropOverride],
    prop_ctx: Option<&PropertyContext>,
    backend: Option<&PropBackend>,
) -> usize {
    let Some(ctx) = prop_ctx else {
        return 0;
    };
    let Some(backend) = backend else {
        return 0;
    };
    let Some(find_fn) = system_property_find() else {
        return 0;
    };

    let mut candidates: Vec<(&str, &str)> = Vec::new();
    for entry in props {
        if !entry.explicit {
            continue;
        }
        if find_key(find_fn, &entry.key).is_some() {
            continue;
        }
        candidates.push((&entry.key, &entry.value));
    }
    if candidates.is_empty() {
        return 0;
    }

    let mappings = collect_prop_area_mappings();
    let mut groups: BTreeMap<String, Vec<(&str, &str)>> = BTreeMap::new();
    for (key, value) in candidates {
        let path = ctx.area_path(key);
        if !path.starts_with(PROP_AREA_PREFIX) {
            continue;
        }
        if mappings.iter().any(|m| m.path == path) {
            continue;
        }
        groups.entry(path).or_default().push((key, value));
    }
    if groups.is_empty() {
        return 0;
    }

    let Some(template) = pick_synth_template(&mappings) else {
        pif_warn!("unreadable-ctx synth: no usable template prop area mapped");
        return 0;
    };
    let Some(template_view) = CowState::readonly_view(template) else {
        pif_warn!("unreadable-ctx synth: template area header invalid");
        return 0;
    };

    let mut total = 0usize;
    for (path, items) in &groups {
        match synth_and_attach(find_fn, backend, &template_view, path, items) {
            Ok(n) => total += n,
            Err(e) => pif_warn!("unreadable-ctx synth failed for {path}: {e:#}"),
        }
    }
    total
}

fn find_key(find_fn: FnSystemPropertyFind, key: &str) -> Option<usize> {
    let ckey = CString::new(key).ok()?;
    let ptr = unsafe { find_fn(ckey.as_ptr()) } as usize;
    (ptr != 0).then_some(ptr)
}

fn pick_synth_template(mappings: &[PropAreaMapping]) -> Option<&PropAreaMapping> {
    mappings
        .iter()
        .filter(|m| m.size() >= 0x1000)
        .filter(|m| !m.path.ends_with("/properties_serial"))
        .filter(|m| !m.path.ends_with("/property_info"))
        .max_by_key(|m| m.size())
}

fn synth_and_attach(
    find_fn: FnSystemPropertyFind,
    backend: &PropBackend,
    template: &PropAreaView,
    path: &str,
    items: &[(&str, &str)],
) -> Result<usize> {
    let mut area = AnonPropArea::new_like(template)?;
    let start = area.start();
    let size = area.size();

    let mut inserted = Vec::new();
    for &(key, value) in items {
        match area.view_mut().emplace(key, value.as_bytes()) {
            Ok(()) => {
                if matches!(area.view_mut().find(key), Ok(Some(_))) {
                    inserted.push(key);
                }
            }
            Err(e) => pif_warn!("unreadable-ctx synth: emplace '{key}' failed: {e}"),
        }
    }
    if inserted.is_empty() {
        bail!("no property could be emplaced into synthesized area");
    }

    let probe = CString::new(inserted[0])?;
    let mut attached: Option<usize> = None;
    for idx in 0..backend.node_count() {
        if backend.node_area(idx) != 0 {
            continue;
        }
        backend.set_node_area(idx, start);
        let got = unsafe { find_fn(probe.as_ptr()) } as usize;
        if got >= start && got < start + size {
            attached = Some(idx);
            break;
        }
        backend.set_node_area(idx, 0);
    }

    let Some(idx) = attached else {
        bail!("no NULL context node routes '{}' ({path})", inserted[0]);
    };

    backend.set_node_context(idx, readable_context_label());

    let (leaked_start, leaked_size) = area.into_raw_leaked();
    name_anon_vma(leaked_start as *mut c_void, leaked_size);
    let _ = unsafe { mprotect(leaked_start as *mut c_void, leaked_size, MprotectFlags::READ) };

    pif_info!(
        "unreadable-ctx synth: {} prop(s) -> node #{idx} @{leaked_start:#x} ({path})",
        inserted.len()
    );
    Ok(inserted.len())
}

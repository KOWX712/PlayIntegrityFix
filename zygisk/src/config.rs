// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2023-2026 chiteroman, KOWX712

//! New `pif.prop` parser and per-target spoof configuration resolver.
//!
//! Uses `BTreeMap` / `BTreeSet` exclusively (no `HashMap` `RandomState` TLS) so
//! target app processes never allocate `pthread_key_t` slots before `dlclose`.

use std::collections::{BTreeMap, BTreeSet};

/// Primary global keys updated by WebUI fetch / autopif.
const PRIMARY_GLOBAL_KEYS: &[&str] = &[
    "FINGERPRINT",
    "MANUFACTURER",
    "MODEL",
    "SECURITY_PATCH",
    "DEVICE_INITIAL_SDK_INT",
];

/// Optional global keys derived from `FINGERPRINT` (`BRAND/PRODUCT/DEVICE:RELEASE/ID/INCREMENTAL:TYPE/TAGS`).
const FINGERPRINT_DERIVED_KEYS: &[&str; 8] = &[
    "BRAND",
    "PRODUCT",
    "DEVICE",
    "RELEASE",
    "ID",
    "INCREMENTAL",
    "TYPE",
    "TAGS",
];

const PRODUCT_PARTITIONS: &[&str] = &[
    "system",
    "system_ext",
    "product",
    "vendor",
    "odm",
    "bootimage",
    "system_dlkm",
    "vendor_dlkm",
    "odm_dlkm",
];

const BUILD_PARTITIONS: &[&str] = &[
    "system",
    "system_ext",
    "product",
    "vendor",
    "odm",
    "bootimage",
    "system_dlkm",
    "vendor_dlkm",
    "odm_dlkm",
];

/// State of a configurable global or per-target Build field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FieldSetting {
    /// Explicitly opted out (`=false`).
    OptOut,
    /// Set to a concrete non-empty value.
    Value(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TargetRule {
    pub spoof_build: bool,
    pub spoof_prop: bool,
    pub spoof_provider: bool,
    pub spoof_signature: bool,
    pub build_overrides: BTreeMap<String, FieldSetting>,
    pub prop_overrides: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PifConfig {
    /// Effective global Build field values after parsing `pif.prop` (`FINGERPRINT` derivation)
    /// and applying explicit global `BUILD.<field>` overrides/opt-outs from `pif.config.prop`.
    pub globals: BTreeMap<String, String>,
    /// Global `PROP.<key>=<val>` overrides from `pif.config.prop` applied to all
    /// configured targets with `PROP=true` (after deriving default props from `globals`,
    /// before per-target `<target>.PROP.<key>` overrides).
    pub global_prop_overrides: BTreeMap<String, String>,
    /// Per-target rules keyed by process/package name (e.g. `com.google.android.gms.unstable`).
    pub targets: BTreeMap<String, TargetRule>,
}

/// A single resolved system property spoof instruction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PropOverride {
    pub key: String,
    pub value: String,
    /// `true` for properties explicitly written as `PROP.<key>=<val>` or `<target>.PROP.<key>=<val>`
    /// (allowed to insert new trie nodes / synthesize unreadable context areas).
    /// `false` for auto-generated default & partition-copy properties (patch-only:
    /// patched only when already present on the ROM, never creating ghost props).
    pub explicit: bool,
}

/// Fully resolved per-process spoof payload sent from companion to a matched target.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ResolvedTarget {
    pub spoof_build: bool,
    pub spoof_prop: bool,
    pub spoof_provider: bool,
    pub spoof_signature: bool,
    pub build_fields: BTreeMap<String, String>,
    pub props: Vec<PropOverride>,
}

impl ResolvedTarget {
    pub fn needs_dex(&self) -> bool {
        self.spoof_provider || self.spoof_signature
    }

    pub fn has_work(&self) -> bool {
        self.spoof_build || self.spoof_prop || self.needs_dex()
    }
}

impl PifConfig {
    /// Parses a combined test string containing both `pif.prop` bare globals and
    /// `pif.config.prop` rules (convenience wrapper over [`Self::parse_layered`]).
    #[cfg(test)]
    pub fn parse(content: &str) -> Self {
        Self::parse_layered(content, content)
    }

    /// Parses `pif.prop` (base fetched globals) and overlays `pif.config.prop` (global `BUILD.*` /
    /// `PROP.*` overrides and per-app rules). Empty values (`KEY=`) are ignored as misconfiguration;
    /// `=false` explicitly opts out of a global or per-target Build field, while `PROP` values
    /// (including literal `"false"`) are always applied verbatim.
    pub fn parse_layered(pif_prop: &str, config_prop: &str) -> Self {
        let mut raw_globals: BTreeMap<String, String> = BTreeMap::new();
        let mut global_prop_overrides: BTreeMap<String, String> = BTreeMap::new();
        let mut targets: BTreeMap<String, TargetRule> = BTreeMap::new();

        parse_pif_prop(pif_prop, &mut raw_globals);
        parse_config_prop(
            config_prop,
            &mut raw_globals,
            &mut global_prop_overrides,
            &mut targets,
        );

        let globals = resolve_globals(&raw_globals);
        Self {
            globals,
            global_prop_overrides,
            targets,
        }
    }

    /// Resolves the effective spoof payload for `nice_name`.
    ///
    /// Matches exact `nice_name` first (e.g. `com.google.android.gms.unstable`),
    /// then falls back to the prefix before `:` if `nice_name` is a colon-scoped
    /// subprocess (e.g. `com.example.app:service` -> `com.example.app`).
    /// Returns `None` if no rule matches or all four toggles are disabled.
    pub fn resolve_target(&self, nice_name: &str) -> Option<ResolvedTarget> {
        let rule = self.targets.get(nice_name).or_else(|| {
            nice_name
                .split_once(':')
                .and_then(|(base, _)| self.targets.get(base))
        })?;

        if !rule.spoof_build && !rule.spoof_prop && !rule.spoof_provider && !rule.spoof_signature {
            return None;
        }

        let build_fields = if rule.spoof_build {
            build_resolved_build_fields(&self.globals, &rule.build_overrides)
        } else {
            BTreeMap::new()
        };

        let props = if rule.spoof_prop {
            build_resolved_props(
                &self.globals,
                &self.global_prop_overrides,
                &rule.prop_overrides,
            )
        } else {
            Vec::new()
        };

        Some(ResolvedTarget {
            spoof_build: rule.spoof_build,
            spoof_prop: rule.spoof_prop,
            spoof_provider: rule.spoof_provider,
            spoof_signature: rule.spoof_signature,
            build_fields,
            props,
        })
    }
}

fn iter_key_values(content: &str) -> impl Iterator<Item = (&str, &str)> {
    content.lines().filter_map(|raw_line| {
        let line = match raw_line.find('#') {
            Some(idx) => &raw_line[..idx],
            None => raw_line,
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return None;
        }
        let (raw_key, raw_val) = trimmed.split_once('=')?;
        let key = raw_key.trim();
        let val = raw_val.trim();
        // Treat empty values (`KEY=`) as misconfiguration and ignore them so they
        // never erase inherited values or spoof empty strings.
        if key.is_empty() || val.is_empty() {
            return None;
        }
        Some((key, val))
    })
}

fn parse_pif_prop(content: &str, raw_globals: &mut BTreeMap<String, String>) {
    for (key, val) in iter_key_values(content) {
        if is_global_key(key) {
            raw_globals.insert(key.to_string(), val.to_string());
        }
    }
}

fn parse_config_prop(
    content: &str,
    raw_globals: &mut BTreeMap<String, String>,
    global_prop_overrides: &mut BTreeMap<String, String>,
    targets: &mut BTreeMap<String, TargetRule>,
) {
    for (key, val) in iter_key_values(content) {
        if let Some(field) = key.strip_prefix("BUILD.") {
            if !field.is_empty() {
                raw_globals.insert(field.to_string(), val.to_string());
            }
            continue;
        }

        if let Some(prop_key) = key.strip_prefix("PROP.") {
            if !prop_key.is_empty() {
                global_prop_overrides.insert(prop_key.to_string(), val.to_string());
            }
            continue;
        }

        if let Some((target, field)) = key.split_once(".BUILD.") {
            if !target.is_empty() && !field.is_empty() {
                let rule = targets.entry(target.to_string()).or_default();
                let setting = if is_opt_out(val) {
                    FieldSetting::OptOut
                } else {
                    FieldSetting::Value(val.to_string())
                };
                rule.build_overrides.insert(field.to_string(), setting);
            }
            continue;
        }

        if let Some((target, prop_key)) = key.split_once(".PROP.") {
            if !target.is_empty() && !prop_key.is_empty() {
                let rule = targets.entry(target.to_string()).or_default();
                rule.prop_overrides
                    .insert(prop_key.to_string(), val.to_string());
            }
            continue;
        }

        if let Some(target) = key.strip_suffix(".BUILD") {
            if !target.is_empty() {
                targets.entry(target.to_string()).or_default().spoof_build = parse_bool(val);
            }
            continue;
        }
        if let Some(target) = key.strip_suffix(".PROP") {
            if !target.is_empty() {
                targets.entry(target.to_string()).or_default().spoof_prop = parse_bool(val);
            }
            continue;
        }
        if let Some(target) = key.strip_suffix(".PROVIDER") {
            if !target.is_empty() {
                targets
                    .entry(target.to_string())
                    .or_default()
                    .spoof_provider = parse_bool(val);
            }
            continue;
        }
        if let Some(target) = key.strip_suffix(".SIGNATURE")
            && !target.is_empty()
        {
            targets
                .entry(target.to_string())
                .or_default()
                .spoof_signature = parse_bool(val);
        }
    }
}

fn is_global_key(key: &str) -> bool {
    PRIMARY_GLOBAL_KEYS.contains(&key) || FINGERPRINT_DERIVED_KEYS.contains(&key)
}

fn parse_bool(val: &str) -> bool {
    val.eq_ignore_ascii_case("true") || val == "1"
}

fn is_opt_out(val: &str) -> bool {
    val.eq_ignore_ascii_case("false")
}

fn split_fingerprint(fp: &str) -> Vec<&str> {
    fp.split(['/', ':']).collect()
}

fn resolve_globals(raw: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();

    // 1. Seed derived fields from FINGERPRINT (if valid and not opted out).
    if let Some(fp) = raw.get("FINGERPRINT")
        && !fp.is_empty()
        && !is_opt_out(fp)
    {
        out.insert("FINGERPRINT".to_string(), fp.clone());
        let parts = split_fingerprint(fp);
        for (idx, &key) in FINGERPRINT_DERIVED_KEYS.iter().enumerate() {
            if let Some(&part) = parts.get(idx)
                && !part.is_empty()
            {
                out.insert(key.to_string(), part.to_string());
            }
        }
    }

    // 2. Apply primary globals (except FINGERPRINT already handled).
    for &key in PRIMARY_GLOBAL_KEYS {
        if key == "FINGERPRINT" {
            continue;
        }
        if let Some(val) = raw.get(key)
            && !val.is_empty()
            && !is_opt_out(val)
        {
            out.insert(key.to_string(), val.clone());
        }
    }

    // 3. Apply explicit overrides or opt-outs for fingerprint-derived globals.
    for &key in FINGERPRINT_DERIVED_KEYS {
        if let Some(val) = raw.get(key) {
            if val.is_empty() {
                // Empty keeps auto-parsed value from FINGERPRINT.
                continue;
            }
            if is_opt_out(val) {
                out.remove(key);
            } else {
                out.insert(key.to_string(), val.clone());
            }
        }
    }

    // 4. Apply any additional global BUILD overrides (e.g. SDK_INT, BOARD, HARDWARE, CODENAME).
    for (key, val) in raw {
        if is_global_key(key) {
            continue;
        }
        if !val.is_empty() && !is_opt_out(val) {
            out.insert(key.clone(), val.clone());
        }
    }

    out
}

fn build_resolved_build_fields(
    globals: &BTreeMap<String, String>,
    overrides: &BTreeMap<String, FieldSetting>,
) -> BTreeMap<String, String> {
    let mut fields = globals.clone();

    for (key, setting) in overrides {
        match setting {
            FieldSetting::OptOut => {
                fields.remove(key);
            }
            FieldSetting::Value(val) => {
                fields.insert(key.clone(), val.clone());
            }
        }
    }

    fields
}

fn build_resolved_props(
    globals: &BTreeMap<String, String>,
    global_overrides: &BTreeMap<String, String>,
    target_overrides: &BTreeMap<String, String>,
) -> Vec<PropOverride> {
    let mut prop_map: BTreeMap<String, String> = BTreeMap::new();
    let mut explicit_keys: BTreeSet<String> = BTreeSet::new();

    // Default core PIF properties + partition copies (patch-only unless explicitly overridden).
    prop_map.insert("init.svc.adbd".to_string(), "stopped".to_string());
    prop_map.insert("sys.usb.state".to_string(), "mtp".to_string());

    if let Some(fp) = globals.get("FINGERPRINT") {
        insert_build_family(&mut prop_map, "fingerprint", fp);
    }
    if let Some(id) = globals.get("ID") {
        insert_build_family(&mut prop_map, "id", id);
    }
    if let Some(brand) = globals.get("BRAND") {
        insert_product_family(&mut prop_map, "brand", brand);
    }
    if let Some(device) = globals.get("DEVICE") {
        insert_product_family(&mut prop_map, "device", device);
    }
    if let Some(model) = globals.get("MODEL") {
        insert_product_family(&mut prop_map, "model", model);
    }
    if let Some(product) = globals.get("PRODUCT") {
        insert_product_family(&mut prop_map, "name", product);
    }
    if let Some(manufacturer) = globals.get("MANUFACTURER") {
        insert_product_family(&mut prop_map, "manufacturer", manufacturer);
    }
    if let Some(sec_patch) = globals.get("SECURITY_PATCH") {
        insert_build_family(&mut prop_map, "version.security_patch", sec_patch);
        prop_map.insert(
            "ro.vendor.build.security_patch".to_string(),
            sec_patch.clone(),
        );
    }
    if let Some(first_api) = globals.get("DEVICE_INITIAL_SDK_INT") {
        prop_map.insert("ro.product.first_api_level".to_string(), first_api.clone());
        let board_api = first_api
            .parse::<u32>()
            .map(|v| v.min(32).to_string())
            .unwrap_or_else(|_| "32".to_string());
        prop_map.insert("ro.board.first_api_level".to_string(), board_api);
    } else {
        prop_map.insert("ro.board.first_api_level".to_string(), "32".to_string());
    }

    // Apply global PROP.<key>=<val> overrides, then per-target <target>.PROP.<key>=<val> overrides.
    apply_prop_overrides(&mut prop_map, &mut explicit_keys, global_overrides);
    apply_prop_overrides(&mut prop_map, &mut explicit_keys, target_overrides);

    prop_map
        .into_iter()
        .map(|(key, value)| {
            let explicit = explicit_keys.contains(&key);
            PropOverride {
                key,
                value,
                explicit,
            }
        })
        .collect()
}

fn apply_prop_overrides(
    prop_map: &mut BTreeMap<String, String>,
    explicit_keys: &mut BTreeSet<String>,
    overrides: &BTreeMap<String, String>,
) {
    if overrides.is_empty() {
        return;
    }

    // Pass 1: family expansions (so exact keys in pass 2 win).
    for (key, val) in overrides {
        expand_known_family(prop_map, key, val);
    }

    // Pass 2: exact overrides/custom props (highest precedence; literal "false" is preserved).
    for (key, val) in overrides {
        prop_map.insert(key.clone(), val.clone());
        explicit_keys.insert(key.clone());
    }
}

fn insert_product_family(map: &mut BTreeMap<String, String>, suffix: &str, value: &str) {
    map.insert(format!("ro.product.{suffix}"), value.to_string());
    for part in PRODUCT_PARTITIONS {
        map.insert(format!("ro.product.{part}.{suffix}"), value.to_string());
    }
}

fn insert_build_family(map: &mut BTreeMap<String, String>, suffix: &str, value: &str) {
    map.insert(format!("ro.build.{suffix}"), value.to_string());
    for part in BUILD_PARTITIONS {
        map.insert(format!("ro.{part}.build.{suffix}"), value.to_string());
    }
}

fn expand_known_family(map: &mut BTreeMap<String, String>, key: &str, val: &str) {
    match key {
        "ro.product.manufacturer" => insert_product_family(map, "manufacturer", val),
        "ro.product.brand" => insert_product_family(map, "brand", val),
        "ro.product.model" => insert_product_family(map, "model", val),
        "ro.product.name" => insert_product_family(map, "name", val),
        "ro.product.device" => insert_product_family(map, "device", val),
        "ro.build.fingerprint" => insert_build_family(map, "fingerprint", val),
        "ro.build.id" => insert_build_family(map, "id", val),
        "ro.build.version.security_patch" => {
            insert_build_family(map, "version.security_patch", val);
            map.insert("ro.vendor.build.security_patch".to_string(), val.to_string());
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_PROP: &str = r#"
# Global value (pif.prop)
FINGERPRINT=google/panther_beta/panther:CANARY/ZP11.261120.006/17159518:user/release-keys
MANUFACTURER=Google
MODEL=Pixel 7
SECURITY_PATCH=2026-12-05
DEVICE_INITIAL_SDK_INT=33

# Global BUILD overrides (pif.config.prop)
BUILD.BRAND=
BUILD.PRODUCT=
BUILD.DEVICE=
BUILD.RELEASE=
BUILD.ID=
BUILD.INCREMENTAL=
BUILD.TYPE=
BUILD.TAGS=false

# DroidGuard
com.google.android.gms.unstable.BUILD=true
com.google.android.gms.unstable.PROP=true
com.google.android.gms.unstable.PROVIDER=false
com.google.android.gms.unstable.SIGNATURE=false

# Play Store
com.android.vending.BUILD=true                  # inline comment
com.android.vending.BUILD.MODEL=Pixel 6         # override global
com.android.vending.BUILD.MANUFACTURER=false    # opt-out per process
com.android.vending.BUILD.SDK_INT=32
com.android.vending.PROP=true
com.android.vending.PROP.ro.debuggable=0
com.android.vending.PROP.ro.custom.flag=false
com.android.vending.PROP.init.svc.adbd=false

# Disabled build/prop should ignore child overrides
com.example.disabled.BUILD=false
com.example.disabled.BUILD.MODEL=Ignored
com.example.disabled.PROP=false
com.example.disabled.PROP.ro.debuggable=0

# Other package
io.github.vvb2060.keyattestation.BUILD=true
"#;

    #[test]
    fn parses_fingerprint_globals_and_opt_out() {
        let cfg = PifConfig::parse(SAMPLE_PROP);
        assert_eq!(cfg.globals.get("BRAND").map(String::as_str), Some("google"));
        assert_eq!(
            cfg.globals.get("PRODUCT").map(String::as_str),
            Some("panther_beta")
        );
        assert_eq!(
            cfg.globals.get("DEVICE").map(String::as_str),
            Some("panther")
        );
        assert_eq!(
            cfg.globals.get("RELEASE").map(String::as_str),
            Some("CANARY")
        );
        assert_eq!(
            cfg.globals.get("ID").map(String::as_str),
            Some("ZP11.261120.006")
        );
        assert_eq!(
            cfg.globals.get("INCREMENTAL").map(String::as_str),
            Some("17159518")
        );
        assert_eq!(cfg.globals.get("TYPE").map(String::as_str), Some("user"));
        // BUILD.TAGS=false opts out globally
        assert!(!cfg.globals.contains_key("TAGS"));
    }

    #[test]
    fn resolves_vending_overrides_and_opt_outs() {
        let cfg = PifConfig::parse(SAMPLE_PROP);
        let vending = cfg.resolve_target("com.android.vending").unwrap();
        assert!(vending.spoof_build && vending.spoof_prop);
        assert!(!vending.needs_dex());
        assert_eq!(
            vending.build_fields.get("MODEL").map(String::as_str),
            Some("Pixel 6")
        );
        assert!(!vending.build_fields.contains_key("MANUFACTURER"));
        assert_eq!(
            vending.build_fields.get("SDK_INT").map(String::as_str),
            Some("32")
        );

        let find_prop = |k: &str| vending.props.iter().find(|p| p.key == k);
        // Custom prop with 0 value is preserved and explicit
        let dbg = find_prop("ro.debuggable").unwrap();
        assert_eq!(dbg.value, "0");
        assert!(dbg.explicit);
        // Custom prop with literal "false" value is preserved and explicit
        let flag = find_prop("ro.custom.flag").unwrap();
        assert_eq!(flag.value, "false");
        assert!(flag.explicit);
        let adbd = find_prop("init.svc.adbd").unwrap();
        assert_eq!(adbd.value, "false");
        assert!(adbd.explicit);
        // Default core prop is non-explicit (patch-only)
        let model_prop = find_prop("ro.product.model").unwrap();
        assert_eq!(model_prop.value, "Pixel 7");
        assert!(!model_prop.explicit);
        // board first_api_level clamped to 32
        assert_eq!(find_prop("ro.board.first_api_level").unwrap().value, "32");
        assert_eq!(find_prop("ro.product.first_api_level").unwrap().value, "33");
    }

    #[test]
    fn isolates_gms_main_from_unstable_and_handles_disabled() {
        let cfg = PifConfig::parse(SAMPLE_PROP);
        assert!(cfg.resolve_target("com.google.android.gms.unstable").is_some());
        assert!(cfg.resolve_target("com.google.android.gms").is_none());
        assert!(cfg.resolve_target("com.example.disabled").is_none());
        // Colon subprocess falls back to base package
        let ka_sub = cfg
            .resolve_target("io.github.vvb2060.keyattestation:remote")
            .unwrap();
        assert!(ka_sub.spoof_build && !ka_sub.spoof_prop);
    }

    #[test]
    fn layered_config_overrides_globals_and_ignores_empty_values() {
        let pif_prop = r#"
FINGERPRINT=google/panther_beta/panther:CANARY/ZP11.261120.006/17159518:user/release-keys
MANUFACTURER=Google
MODEL=Pixel 7
SECURITY_PATCH=2026-12-05
DEVICE_INITIAL_SDK_INT=33
"#;
        let config_prop = r#"
# Bare keys in pif.config.prop are ignored (must use BUILD. or PROP. prefix)
MODEL=IgnoredBare

# Empty values are ignored (never erase pif.prop or inject empty prop)
BUILD.MODEL=
BUILD.BRAND=
BUILD.MANUFACTURER=CustomOEM
BUILD.TAGS=false
BUILD.SECURITY_PATCH=false
BUILD.SDK_INT=34
BUILD.BOARD=panther
PROP.ro.empty.global=

com.google.android.gms.unstable.BUILD=true
com.google.android.gms.unstable.PROP=true
com.google.android.gms.unstable.PROP.ro.empty.ignored=
com.google.android.gms.unstable.BUILD.DEVICE=
"#;
        let cfg = PifConfig::parse_layered(pif_prop, config_prop);
        // Bare MODEL=IgnoredBare and empty BUILD.MODEL= did NOT change pif.prop's Pixel 7
        assert_eq!(cfg.globals.get("MODEL").map(String::as_str), Some("Pixel 7"));
        // Empty BUILD.BRAND= kept FINGERPRINT-derived google
        assert_eq!(cfg.globals.get("BRAND").map(String::as_str), Some("google"));
        // Non-empty BUILD.MANUFACTURER won over pif.prop
        assert_eq!(
            cfg.globals.get("MANUFACTURER").map(String::as_str),
            Some("CustomOEM")
        );
        // Extra global BUILD fields are preserved
        assert_eq!(cfg.globals.get("SDK_INT").map(String::as_str), Some("34"));
        assert_eq!(
            cfg.globals.get("BOARD").map(String::as_str),
            Some("panther")
        );
        // Explicit opt-outs removed both derived (TAGS) and primary (SECURITY_PATCH) globals
        assert!(!cfg.globals.contains_key("TAGS"));
        assert!(!cfg.globals.contains_key("SECURITY_PATCH"));

        let gms = cfg
            .resolve_target("com.google.android.gms.unstable")
            .unwrap();
        // Empty BUILD.DEVICE= did not clobber derived DEVICE
        assert_eq!(
            gms.build_fields.get("DEVICE").map(String::as_str),
            Some("panther")
        );
        assert_eq!(
            gms.build_fields.get("SDK_INT").map(String::as_str),
            Some("34")
        );
        // Default props derive from global BUILD overrides
        let mfr_prop = gms
            .props
            .iter()
            .find(|p| p.key == "ro.product.manufacturer")
            .unwrap();
        assert_eq!(mfr_prop.value, "CustomOEM");
        assert!(!mfr_prop.explicit);
        // Opted-out SECURITY_PATCH is absent from default props too
        assert!(
            gms.props
                .iter()
                .all(|p| p.key != "ro.build.version.security_patch")
        );
        // Empty PROP overrides were ignored
        assert!(gms.props.iter().all(|p| p.key != "ro.empty.global"));
        assert!(gms.props.iter().all(|p| p.key != "ro.empty.ignored"));
    }

    #[test]
    fn global_prop_overrides_and_precedence() {
        let pif_prop = r#"
FINGERPRINT=google/panther_beta/panther:CANARY/ZP11.261120.006/17159518:user/release-keys
MANUFACTURER=Google
MODEL=Pixel 7
SECURITY_PATCH=2026-12-05
DEVICE_INITIAL_SDK_INT=33
"#;
        let config_prop = r#"
BUILD.MODEL=Pixel 9
BUILD.MANUFACTURER=false

# Global PROP overrides (literal "false" is preserved, never opts out)
PROP.ro.boot.verifiedbootstate=green
PROP.ro.product.model=Pixel 8
PROP.init.svc.adbd=false
PROP.ro.custom.bool=false

# Target 1: inherits global BUILD and global PROP
com.google.android.gms.unstable.BUILD=true
com.google.android.gms.unstable.PROP=true

# Target 2: overrides global PROP per-target
com.android.vending.BUILD=true
com.android.vending.PROP=true
com.android.vending.PROP.ro.boot.verifiedbootstate=false
com.android.vending.PROP.ro.product.brand=CustomBrand

# Target 3: BUILD only (PROP disabled -> global PROP must not apply)
io.github.vvb2060.keyattestation.BUILD=true
io.github.vvb2060.keyattestation.PROP=false
"#;
        let cfg = PifConfig::parse_layered(pif_prop, config_prop);

        // Target 1
        let gms = cfg
            .resolve_target("com.google.android.gms.unstable")
            .unwrap();
        // PROP never affects BUILD: Build.MODEL stays Pixel 9, Build.BRAND stays google,
        // and BUILD.MANUFACTURER=false still opts out Build.MANUFACTURER (and its derived prop)
        assert_eq!(
            gms.build_fields.get("MODEL").map(String::as_str),
            Some("Pixel 9")
        );
        assert_eq!(
            gms.build_fields.get("BRAND").map(String::as_str),
            Some("google")
        );
        assert!(!gms.build_fields.contains_key("MANUFACTURER"));

        let gms_prop = |k: &str| gms.props.iter().find(|p| p.key == k);
        // Opted-out BUILD.MANUFACTURER does not emit derived ro.product.manufacturer
        assert!(gms_prop("ro.product.manufacturer").is_none());
        // Custom global prop is explicit
        let vbs = gms_prop("ro.boot.verifiedbootstate").unwrap();
        assert_eq!(vbs.value, "green");
        assert!(vbs.explicit);
        // Overlapping global PROP overrides derived prop (and expands partition family)
        let model = gms_prop("ro.product.model").unwrap();
        assert_eq!(model.value, "Pixel 8");
        assert!(model.explicit);
        let sys_model = gms_prop("ro.product.system.model").unwrap();
        assert_eq!(sys_model.value, "Pixel 8");
        assert!(!sys_model.explicit);
        // Global PROP with literal "false" is applied verbatim even for default props
        let adbd = gms_prop("init.svc.adbd").unwrap();
        assert_eq!(adbd.value, "false");
        assert!(adbd.explicit);
        let custom_bool = gms_prop("ro.custom.bool").unwrap();
        assert_eq!(custom_bool.value, "false");
        assert!(custom_bool.explicit);

        // Target 2: per-target PROP beats global PROP
        let vending = cfg.resolve_target("com.android.vending").unwrap();
        let vending_prop = |k: &str| vending.props.iter().find(|p| p.key == k);
        // Per-target =false overrides inherited global prop with literal "false"
        let v_vbs = vending_prop("ro.boot.verifiedbootstate").unwrap();
        assert_eq!(v_vbs.value, "false");
        assert!(v_vbs.explicit);
        // Per-target expands known family without affecting Build.BRAND
        let v_brand = vending_prop("ro.product.brand").unwrap();
        assert_eq!(v_brand.value, "CustomBrand");
        assert!(v_brand.explicit);
        assert_eq!(
            vending_prop("ro.product.system.brand").unwrap().value,
            "CustomBrand"
        );
        assert_eq!(
            vending.build_fields.get("BRAND").map(String::as_str),
            Some("google")
        );

        // Target 3: PROP=false ignores global PROP completely
        let ka = cfg
            .resolve_target("io.github.vvb2060.keyattestation")
            .unwrap();
        assert!(ka.props.is_empty());
        assert_eq!(
            ka.build_fields.get("MODEL").map(String::as_str),
            Some("Pixel 9")
        );
    }
}

// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2023-2026 chiteroman, KOWX712
// Copyright (c) 2025-2026 Seyud (attestation field spoofing reference from Device Faker)

//! JNI `android.os.Build` / `android.os.Build$VERSION` field spoofing and
//! in-memory `classes.dex` (`EntryPoint.init`) injection.

use std::collections::BTreeMap;

use anyhow::Result;
use jni::{
    Env, EnvUnowned,
    errors::ThrowRuntimeExAndDefault,
    jni_sig, jni_str,
    objects::{JClass, JObject, JString, JValue},
    strings::JNIString,
};

use crate::{config::ResolvedTarget, logging::VERBOSE_LOG, pif_debug, pif_error, pif_info};

const ATTESTATION_FIELD_MAP: &[(&str, &str)] = &[
    ("MANUFACTURER", "MANUFACTURER_FOR_ATTESTATION"),
    ("BRAND", "BRAND_FOR_ATTESTATION"),
    ("DEVICE", "DEVICE_FOR_ATTESTATION"),
    ("MODEL", "MODEL_FOR_ATTESTATION"),
    ("PRODUCT", "PRODUCT_FOR_ATTESTATION"),
];

/// Safely extracts `args.nice_name` as a UTF-8 `String` (returns `None` if null or empty).
pub fn extract_nice_name(env: &mut EnvUnowned<'_>, nice_name: &JString<'_>) -> Option<String> {
    if nice_name.is_null() {
        return None;
    }
    env.with_env(|jenv| -> Result<Option<String>, jni::errors::Error> {
        match nice_name.try_to_string(jenv) {
            Ok(s) if !s.is_empty() => Ok(Some(s)),
            _ => Ok(None),
        }
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

/// Spoofs all resolved `android.os.Build` and `android.os.Build$VERSION` static fields
/// (supporting `String`, `int`, `long`, and `boolean` fields, plus Android 15+
/// `Build.*_FOR_ATTESTATION` fields when present).
pub fn spoof_build_fields(
    env: &mut EnvUnowned<'_>,
    build_fields: &BTreeMap<String, String>,
) -> Result<usize> {
    if build_fields.is_empty() {
        return Ok(0);
    }

    let mut applied = 0usize;
    let mut failed = false;

    env.with_env(|jenv| -> Result<(), jni::errors::Error> {
        let Ok(build_cls) = jenv.find_class(jni_str!("android/os/Build")) else {
            pif_error!("android/os/Build class not found");
            failed = true;
            return Ok(());
        };
        let Ok(version_cls) = jenv.find_class(jni_str!("android/os/Build$VERSION")) else {
            pif_error!("android/os/Build$VERSION class not found");
            failed = true;
            return Ok(());
        };

        for (key, value) in build_fields {
            let jkey = JNIString::new(key.as_str());
            if try_set_static_field(jenv, &build_cls, &jkey, key, value)
                || try_set_static_field(jenv, &version_cls, &jkey, key, value)
            {
                applied += 1;
            } else {
                pif_debug!("Build field '{key}' not found on Build or Build.VERSION; skipped");
            }
        }

        // Sync Android 15+ Build.*_FOR_ATTESTATION fields when present on this ROM.
        for &(base_key, att_field) in ATTESTATION_FIELD_MAP {
            if let Some(value) = build_fields.get(base_key) {
                let jatt = JNIString::new(att_field);
                if try_set_string_field(jenv, &build_cls, &jatt, att_field, value) {
                    applied += 1;
                }
            }
        }

        Ok(())
    })
    .resolve::<ThrowRuntimeExAndDefault>();

    if failed {
        anyhow::bail!("failed to resolve android.os.Build classes");
    }
    pif_info!("spoofed {applied} Build / Build.VERSION field(s)");
    Ok(applied)
}

fn try_set_static_field(
    env: &mut Env<'_>,
    cls: &JClass<'_>,
    jname: &JNIString,
    name: &str,
    value: &str,
) -> bool {
    if try_set_string_field(env, cls, jname, name, value) {
        return true;
    }
    if let Ok(int_val) = value.parse::<i32>()
        && env
            .get_static_field_id(cls, jname, jni_sig!("I"))
            .is_ok()
        && env
            .set_static_field(cls, jname, jni_sig!("I"), JValue::Int(int_val))
            .is_ok()
    {
        pif_info!("Set Build int '{name}' = {int_val}");
        return true;
    }
    if let Ok(long_val) = value.parse::<i64>()
        && env
            .get_static_field_id(cls, jname, jni_sig!("J"))
            .is_ok()
        && env
            .set_static_field(cls, jname, jni_sig!("J"), JValue::Long(long_val))
            .is_ok()
    {
        pif_info!("Set Build long '{name}' = {long_val}");
        return true;
    }
    if let Ok(bool_val) = value.parse::<bool>()
        && env
            .get_static_field_id(cls, jname, jni_sig!("Z"))
            .is_ok()
        && env
            .set_static_field(cls, jname, jni_sig!("Z"), JValue::Bool(bool_val))
            .is_ok()
    {
        pif_info!("Set Build bool '{name}' = {bool_val}");
        return true;
    }
    false
}

fn try_set_string_field(
    env: &mut Env<'_>,
    cls: &JClass<'_>,
    jname: &JNIString,
    name: &str,
    value: &str,
) -> bool {
    if env
        .get_static_field_id(cls, jname, jni_sig!("Ljava/lang/String;"))
        .is_err()
    {
        return false;
    }
    let Ok(jval) = env.new_string(value) else {
        pif_error!("failed to allocate JString for '{name}'");
        return false;
    };
    if env
        .set_static_field(
            cls,
            jname,
            jni_sig!("Ljava/lang/String;"),
            JValue::Object(&jval),
        )
        .is_ok()
    {
        pif_info!("Set Build string '{name}' = '{value}'");
        true
    } else {
        false
    }
}

/// Loads `classes.dex` via `InMemoryDexClassLoader` and invokes `EntryPoint.init(...)`.
pub fn inject_dex(env: &mut EnvUnowned<'_>, target: &ResolvedTarget, mut dex_bytes: Vec<u8>) {
    if dex_bytes.is_empty() {
        pif_info!("[DEX] empty dex payload; skipped");
        return;
    }

    let json = build_fields_to_json(&target.build_fields);

    env.with_env(|jenv| -> Result<(), jni::errors::Error> {
        let result = (|| -> Result<(), jni::errors::Error> {
            let cl_cls = jenv.find_class(jni_str!("java/lang/ClassLoader"))?;
            let sys_cl = jenv
                .call_static_method(
                    &cl_cls,
                    jni_str!("getSystemClassLoader"),
                    jni_sig!("()Ljava/lang/ClassLoader;"),
                    &[],
                )?
                .l()?;

            let dex_buf =
                unsafe { jenv.new_direct_byte_buffer(dex_bytes.as_mut_ptr(), dex_bytes.len()) }?;
            let in_mem_cls = jenv.find_class(jni_str!("dalvik/system/InMemoryDexClassLoader"))?;
            let dex_cl = jenv.new_object(
                &in_mem_cls,
                jni_sig!("(Ljava/nio/ByteBuffer;Ljava/lang/ClassLoader;)V"),
                &[JValue::Object(&dex_buf), JValue::Object(&sys_cl)],
            )?;

            let entry_name = jenv.new_string("es.chiteroman.playintegrityfix.EntryPoint")?;
            let entry_obj: JObject<'_> = jenv
                .call_method(
                    &dex_cl,
                    jni_str!("loadClass"),
                    jni_sig!("(Ljava/lang/String;)Ljava/lang/Class;"),
                    &[JValue::Object(&entry_name)],
                )?
                .l()?;
            let entry_cls: JClass<'_> = jenv.cast_local::<JClass<'_>>(entry_obj)?;

            let jjson = jenv.new_string(&json)?;
            jenv.call_static_method(
                &entry_cls,
                jni_str!("init"),
                jni_sig!("(Ljava/lang/String;ZZZZ)V"),
                &[
                    JValue::Object(&jjson),
                    JValue::Bool(target.spoof_provider),
                    JValue::Bool(target.spoof_signature),
                    JValue::Bool(target.spoof_build),
                    JValue::Bool(VERBOSE_LOG),
                ],
            )?;
            pif_info!(
                "[DEX] EntryPoint.init completed (provider={}, signature={}, build={})",
                target.spoof_provider,
                target.spoof_signature,
                target.spoof_build
            );
            Ok(())
        })();

        if let Err(e) = result {
            pif_error!("[DEX] injection failed: {e:?}");
            jenv.exception_clear();
        }
        Ok(())
    })
    .resolve::<ThrowRuntimeExAndDefault>();
}

pub fn build_fields_to_json(fields: &BTreeMap<String, String>) -> String {
    let mut out = String::from("{");
    for (idx, (k, v)) in fields.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        push_json_str(&mut out, k);
        out.push(':');
        push_json_str(&mut out, v);
    }
    out.push('}');
    out
}

fn push_json_str(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                use std::fmt::Write as _;
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_escapes_special_chars() {
        let mut map = BTreeMap::new();
        map.insert("MODEL".to_string(), "Pixel \"7\"\n\\test".to_string());
        assert_eq!(
            build_fields_to_json(&map),
            r#"{"MODEL":"Pixel \"7\"\n\\test"}"#
        );
    }
}

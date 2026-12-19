// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2026 KOWX712

//! PlayIntegrityFix Zygisk module entrypoint (Zygisk API v4).

mod companion;
mod config;
mod cow_props;
mod ipc;
mod jni_spoof;
mod logging;
mod procmaps;
mod prop_area;
mod prop_backend;
mod prop_context;
mod sys;

use std::sync::Mutex;

use jni::EnvUnowned;
use zygisk_api::{
    ZygiskModule,
    api::{V4, ZygiskApi, v4::ZygiskOption},
    raw::ZygiskRaw,
};

use crate::{
    config::ResolvedTarget,
    ipc::{
        Command, InjectResult, configure_stream_timeouts, read_bool, read_payload, write_str,
        write_u8, write_u32,
    },
};

struct PendingDex {
    target: ResolvedTarget,
    dex_bytes: Vec<u8>,
}

static PENDING_DEX: Mutex<Option<PendingDex>> = Mutex::new(None);

#[derive(Default)]
struct PlayIntegrityFix;

impl ZygiskModule for PlayIntegrityFix {
    type Api = V4;

    fn on_load(&self, _api: ZygiskApi<'_, V4>, _env: EnvUnowned<'_>) {
        logging::init();
    }

    fn pre_server_specialize<'a>(
        &self,
        mut api: ZygiskApi<'a, V4>,
        _env: EnvUnowned<'a>,
        _args: &'a mut <V4 as ZygiskRaw<'_>>::ServerSpecializeArgs,
    ) {
        logging::log_banner("system_server");
        let _ = api.with_companion(|stream| {
            configure_stream_timeouts(stream);
            if write_u8(stream, Command::BootInit as u8).is_ok() {
                let _ = read_bool(stream);
            }
        });
        api.set_option(ZygiskOption::DlCloseModuleLibrary);
    }

    fn pre_app_specialize<'a>(
        &self,
        mut api: ZygiskApi<'a, V4>,
        mut env: EnvUnowned<'a>,
        args: &'a mut <V4 as ZygiskRaw<'_>>::AppSpecializeArgs,
    ) {
        if let Ok(mut slot) = PENDING_DEX.lock() {
            *slot = None;
        }

        let Some(nice_name) = jni_spoof::extract_nice_name(&mut env, args.nice_name) else {
            api.set_option(ZygiskOption::DlCloseModuleLibrary);
            return;
        };

        let pid = std::process::id();
        let uid = (*args.uid) as u32;
        let mut matched_target = false;

        let _ = api.with_companion(|stream| {
            configure_stream_timeouts(stream);

            if write_u8(stream, Command::LookupTarget as u8).is_err()
                || write_u32(stream, pid).is_err()
                || write_u32(stream, uid).is_err()
                || write_str(stream, &nice_name).is_err()
            {
                return;
            }

            let Ok(is_target) = read_bool(stream) else {
                return;
            };
            if !is_target {
                return;
            }

            let Ok(payload) = read_payload(stream) else {
                pif_error!("failed to read payload from companion for {nice_name}");
                return;
            };

            matched_target = true;
            logging::log_banner(&nice_name);

            let target = payload.target;
            let mut prop_ok = true;
            if target.spoof_prop {
                match cow_props::apply_cow_spoof(&target.props) {
                    Ok(_stats) => {
                        pif_info!(
                            "COW applied {} prop(s) for {nice_name} (pid={pid})",
                            _stats.applied()
                        );
                    }
                    Err(e) => {
                        pif_error!("COW spoof failed for {nice_name}: {e:#}");
                        prop_ok = false;
                    }
                }
            }

            let mut build_ok = true;
            if target.spoof_build
                && let Err(e) = jni_spoof::spoof_build_fields(&mut env, &target.build_fields)
            {
                pif_error!("Build spoof failed for {nice_name}: {e:#}");
                build_ok = false;
            }

            let result = if !prop_ok || !build_ok {
                InjectResult::Failure
            } else if target.has_work() {
                InjectResult::Success
            } else {
                InjectResult::Skipped
            };

            if target.needs_dex()
                && !payload.dex_bytes.is_empty()
                && let Ok(mut slot) = PENDING_DEX.lock()
            {
                *slot = Some(PendingDex {
                    target,
                    dex_bytes: payload.dex_bytes,
                });
            }

            if write_u8(stream, result as u8).is_ok() {
                let _ = read_bool(stream);
            }
        });

        if matched_target {
            api.set_option(ZygiskOption::ForceDenylistUnmount);
        }

        api.set_option(ZygiskOption::DlCloseModuleLibrary);
    }

    fn post_app_specialize<'a>(
        &self,
        _api: ZygiskApi<'a, V4>,
        mut env: EnvUnowned<'a>,
        _args: &'a <V4 as ZygiskRaw<'_>>::AppSpecializeArgs,
    ) {
        let pending = PENDING_DEX
            .lock()
            .ok()
            .and_then(|mut slot| slot.take());

        if let Some(PendingDex { target, dex_bytes }) = pending {
            jni_spoof::inject_dex(&mut env, &target, dex_bytes);
        }
    }
}

zygisk_api::register_module!(PlayIntegrityFix);
zygisk_api::register_companion!(companion::handle_request);

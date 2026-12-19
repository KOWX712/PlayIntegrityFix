// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (c) 2023-2026 chiteroman, KOWX712

mod dex;
mod zip_pack;

use std::{
    collections::BTreeSet,
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand, ValueEnum};

const ANDROID_PLATFORM: &str = "26";
const VERSION_PLACEHOLDER: &str = "{VERSION}";
const VERSION_CODE_BASE: u64 = 50_000;
const VERSION_CODE_PLACEHOLDER: &str = "{VERSIONCODE}";

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum Abi {
    #[value(name = "arm64-v8a")]
    Arm64V8a,
    #[value(name = "armeabi-v7a")]
    ArmeabiV7a,
    #[value(name = "x86_64")]
    X86_64,
}

impl Abi {
    const ALL: &'static [Abi] = &[Abi::Arm64V8a, Abi::ArmeabiV7a, Abi::X86_64];

    fn abi_name(self) -> &'static str {
        match self {
            Abi::Arm64V8a => "arm64-v8a",
            Abi::ArmeabiV7a => "armeabi-v7a",
            Abi::X86_64 => "x86_64",
        }
    }

    fn rust_target(self) -> &'static str {
        match self {
            Abi::Arm64V8a => "aarch64-linux-android",
            Abi::ArmeabiV7a => "armv7-linux-androideabi",
            Abi::X86_64 => "x86_64-linux-android",
        }
    }

    fn is_64bit(self) -> bool {
        matches!(self, Abi::Arm64V8a | Abi::X86_64)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum Variant {
    /// Standard release build (verbose logs stripped at compile time).
    Release,
    /// Release build with verbose logcat logging enabled (`-log`).
    #[value(name = "release-log")]
    ReleaseLog,
    /// Build both `release` and `release-log` packages.
    All,
}

#[derive(Parser)]
#[command(about = "PlayIntegrityFix build and verification tool")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Build native Zygisk libraries, classes.dex, optional WebUI, and module ZIP(s)
    Build {
        /// Build variant: release, release-log, or all
        #[arg(long, value_enum, default_value_t = Variant::Release)]
        variant: Variant,

        /// Shorthand for `--variant release-log`
        #[arg(long, conflicts_with_all = ["variant", "all"])]
        log: bool,

        /// Shorthand for `--variant all` (builds both release and release-log)
        #[arg(long, conflicts_with_all = ["variant", "log"])]
        all: bool,

        /// Target ABI(s) to build (default: all three)
        #[arg(long = "abi", value_enum, value_delimiter = ',')]
        abis: Vec<Abi>,

        /// Skip building the WebUI (useful during native backend development)
        #[arg(long)]
        skip_webui: bool,

        /// Skip compiling classes.dex
        #[arg(long)]
        skip_dex: bool,

        /// Skip ELF symbol & alignment verification
        #[arg(long)]
        skip_verify: bool,

        /// Pass --verbose / --info to cargo and gradle
        #[arg(short, long)]
        verbose: bool,
    },

    /// Type-check zygisk across all Android targets (and host)
    Check {
        /// Check with verbose-log feature enabled
        #[arg(long)]
        log: bool,
    },

    /// Run clippy across all Android targets and xtask
    Lint {
        /// Check with verbose-log feature enabled
        #[arg(long)]
        log: bool,
    },

    /// Run host unit tests
    Test {
        /// Test with verbose-log feature enabled
        #[arg(long)]
        log: bool,
    },

    /// Clean build artifacts (target/ and out/)
    Clean,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let root = workspace_root()?;

    match cli.command {
        Commands::Build {
            variant,
            log,
            all,
            abis,
            skip_webui,
            skip_dex,
            skip_verify,
            verbose,
        } => {
            let effective_variant = if all {
                Variant::All
            } else if log {
                Variant::ReleaseLog
            } else {
                variant
            };
            let abis = if abis.is_empty() {
                Abi::ALL.to_vec()
            } else {
                abis
            };
            cmd_build(
                &root,
                effective_variant,
                &abis,
                skip_webui,
                skip_dex,
                skip_verify,
                verbose,
            )?;
        }
        Commands::Check { log } => cmd_check(&root, log)?,
        Commands::Lint { log } => cmd_lint(&root, log)?,
        Commands::Test { log } => cmd_test(&root, log)?,
        Commands::Clean => cmd_clean(&root)?,
    }

    Ok(())
}

struct ModuleVersion {
    version: String,
    code: u64,
    commit_count: u64,
}

fn cmd_build(
    root: &Path,
    variant: Variant,
    abis: &[Abi],
    skip_webui: bool,
    skip_dex: bool,
    skip_verify: bool,
    verbose: bool,
) -> Result<()> {
    let sdk_dir = detect_android_sdk()?;
    let ndk_dir = detect_android_ndk(&sdk_dir)?;
    let mod_ver = resolve_module_version(root)?;

    println!("==> Android SDK: {}", sdk_dir.display());
    println!("==> Android NDK: {}", ndk_dir.display());
    println!(
        "==> Version: {} (code {} = {VERSION_CODE_BASE} + {})",
        mod_ver.version, mod_ver.code, mod_ver.commit_count
    );

    zip_pack::check_shell_scripts_lf(&root.join("module"))?;

    if !skip_webui {
        build_webui(root)?;
    }

    let dex_path = root.join("module/classes.dex");
    if !skip_dex {
        dex::build_dex(root, &sdk_dir, &dex_path, verbose)?;
    } else if !dex_path.is_file() {
        println!(
            "==> Warning: --skip-dex set and {} does not exist",
            dex_path.display()
        );
    }

    let out_dir = root.join("out");
    if out_dir.exists() {
        fs::remove_dir_all(&out_dir)
            .with_context(|| format!("failed to clean {}", out_dir.display()))?;
    }

    let variants: &[bool] = match variant {
        Variant::Release => &[false],
        Variant::ReleaseLog => &[true],
        Variant::All => &[false, true],
    };

    for &verbose_log in variants {
        build_and_package_variant(
            root,
            &ndk_dir,
            abis,
            &mod_ver,
            verbose_log,
            skip_verify,
            verbose,
        )?;
    }

    Ok(())
}

fn build_and_package_variant(
    root: &Path,
    ndk_dir: &Path,
    abis: &[Abi],
    mod_ver: &ModuleVersion,
    verbose_log: bool,
    skip_verify: bool,
    verbose: bool,
) -> Result<()> {
    let label = if verbose_log { "release-log" } else { "release" };
    println!("\n==================== Building {label} ====================");

    let version_code_str = mod_ver.code.to_string();
    let mut cargo = Command::new("cargo");
    cargo.current_dir(root);
    cargo.env("ANDROID_NDK_HOME", ndk_dir);
    cargo.env("PIF_VERSION", &mod_ver.version);
    cargo.env("PIF_VERSION_CODE", &version_code_str);
    cargo.env("RUSTFLAGS", "-C default-linker-libraries");
    cargo.args(["ndk", "--platform", ANDROID_PLATFORM]);
    for abi in abis {
        cargo.args(["-t", abi.abi_name()]);
    }
    cargo.args(["build", "-p", "pif-zygisk", "--release"]);
    if verbose_log {
        cargo.args(["--features", "verbose-log"]);
    }
    if verbose {
        cargo.arg("--verbose");
    }
    run_checked(&mut cargo, &format!("cargo ndk build ({label})"))?;

    let stage_dir = root.join("target/xtask-stage").join(label);
    let _ = fs::remove_dir_all(&stage_dir);
    zip_pack::copy_dir_recursive(&root.join("module"), &stage_dir)?;
    stamp_module_prop(
        &stage_dir.join("module.prop"),
        &mod_ver.version,
        &version_code_str,
    )?;

    let stage_zygisk = stage_dir.join("zygisk");
    fs::create_dir_all(&stage_zygisk)?;

    // Also keep module/zygisk updated with the release build (or single requested variant)
    let module_zygisk = root.join("module/zygisk");
    fs::create_dir_all(&module_zygisk)?;

    for &abi in abis {
        let built_so = root
            .join("target")
            .join(abi.rust_target())
            .join("release/libzygisk.so");
        if !built_so.is_file() {
            bail!("expected output {} was not produced", built_so.display());
        }

        if !skip_verify {
            verify_so(ndk_dir, &built_so, abi, verbose_log)?;
        }

        let dest_name = format!("{}.so", abi.abi_name());
        fs::copy(&built_so, stage_zygisk.join(&dest_name))?;
        if !verbose_log {
            fs::copy(&built_so, module_zygisk.join(&dest_name))?;
        }
    }

    let zip_name = if verbose_log {
        format!("PlayIntegrityFix_{}-{}-log.zip", mod_ver.version, mod_ver.code)
    } else {
        format!("PlayIntegrityFix_{}-{}.zip", mod_ver.version, mod_ver.code)
    };
    let zip_path = root.join("out").join(zip_name);
    zip_pack::zip_directory(&stage_dir, &zip_path)?;
    println!("==> Packaged {}", zip_path.display());

    Ok(())
}

fn verify_so(ndk_dir: &Path, so_path: &Path, abi: Abi, verbose_log: bool) -> Result<()> {
    let llvm_bin = ndk_llvm_bin_dir(ndk_dir)?;
    let llvm_nm = llvm_bin.join("llvm-nm");
    let llvm_readelf = llvm_bin.join("llvm-readelf");

    // Check exported dynamic symbols: ONLY zygisk_module_entry & zygisk_companion_entry
    let defined = Command::new(&llvm_nm)
        .args(["-D", "--defined-only"])
        .arg(so_path)
        .output()
        .context("failed to run llvm-nm -D --defined-only")?;
    if !defined.status.success() {
        bail!("llvm-nm failed on {}", so_path.display());
    }
    let defined_str = String::from_utf8_lossy(&defined.stdout);
    let mut exported = BTreeSet::new();
    for line in defined_str.lines() {
        if let Some(sym) = line.split_whitespace().last() {
            exported.insert(sym.to_string());
        }
    }
    let expected: BTreeSet<String> = [
        "zygisk_module_entry".to_string(),
        "zygisk_companion_entry".to_string(),
    ]
    .into_iter()
    .collect();
    if exported != expected {
        bail!(
            "{} exported unexpected dynamic symbols: got {:?}, expected {:?}",
            so_path.display(),
            exported,
            expected
        );
    }

    // Check 16 KiB LOAD segment alignment on 64-bit ABIs
    if abi.is_64bit() {
        let phdrs = Command::new(&llvm_readelf)
            .arg("-lW")
            .arg(so_path)
            .output()
            .context("failed to run llvm-readelf -lW")?;
        if !phdrs.status.success() {
            bail!("llvm-readelf failed on {}", so_path.display());
        }
        let phdrs_str = String::from_utf8_lossy(&phdrs.stdout);
        for line in phdrs_str.lines() {
            let trimmed = line.trim_start();
            if trimmed.starts_with("LOAD") {
                let align = trimmed.split_whitespace().last().unwrap_or_default();
                let align_val = usize::from_str_radix(align.trim_start_matches("0x"), 16)
                    .unwrap_or(0);
                if align_val < 0x4000 {
                    bail!(
                        "{} LOAD segment has alignment {align} (< 0x4000 / 16 KiB)",
                        so_path.display()
                    );
                }
            }
        }
    }

    // Verify verbose-log sentinel string is stripped in standard release build
    let bytes = fs::read(so_path)?;
    let has_verbose_marker = bytes
        .windows(b"PIF_VERBOSE_LOG_ENABLED".len())
        .any(|w| w == b"PIF_VERBOSE_LOG_ENABLED");
    if !verbose_log && has_verbose_marker {
        bail!(
            "{} (release) unexpectedly contains verbose-log marker string",
            so_path.display()
        );
    }
    if verbose_log && !has_verbose_marker {
        bail!(
            "{} (release-log) is missing expected verbose-log marker string",
            so_path.display()
        );
    }

    let size_kib = bytes.len() as f64 / 1024.0;
    println!(
        "  [ok] {} ({:.1} KiB): exports=2, 16K-aligned={}, verbose_log={verbose_log}",
        abi.abi_name(),
        size_kib,
        abi.is_64bit()
    );

    Ok(())
}

fn cmd_check(root: &Path, log: bool) -> Result<()> {
    for &abi in Abi::ALL {
        let mut cmd = Command::new("cargo");
        cmd.current_dir(root)
            .args(["check", "-p", "pif-zygisk", "--target", abi.rust_target()]);
        if log {
            cmd.args(["--features", "verbose-log"]);
        }
        run_checked(&mut cmd, &format!("cargo check ({})", abi.abi_name()))?;
    }
    let mut host = Command::new("cargo");
    host.current_dir(root).args(["check", "--workspace"]);
    if log {
        host.args(["--features", "pif-zygisk/verbose-log"]);
    }
    run_checked(&mut host, "cargo check (host workspace)")?;
    Ok(())
}

fn cmd_lint(root: &Path, log: bool) -> Result<()> {
    for &abi in Abi::ALL {
        let mut cmd = Command::new("cargo");
        cmd.current_dir(root)
            .args(["clippy", "-p", "pif-zygisk", "--target", abi.rust_target()]);
        if log {
            cmd.args(["--features", "verbose-log"]);
        }
        cmd.args(["--", "-D", "warnings"]);
        run_checked(&mut cmd, &format!("cargo clippy ({})", abi.abi_name()))?;
    }
    let mut xtask = Command::new("cargo");
    xtask.current_dir(root).args([
        "clippy",
        "-p",
        "xtask",
        "--",
        "-D",
        "warnings",
    ]);
    run_checked(&mut xtask, "cargo clippy (xtask)")?;
    Ok(())
}

fn cmd_test(root: &Path, log: bool) -> Result<()> {
    let mut cmd = Command::new("cargo");
    cmd.current_dir(root)
        .args(["test", "-p", "pif-zygisk", "--lib"]);
    if log {
        cmd.args(["--features", "verbose-log"]);
    }
    run_checked(&mut cmd, "cargo test (pif-zygisk)")?;
    Ok(())
}

fn cmd_clean(root: &Path) -> Result<()> {
    let _ = fs::remove_dir_all(root.join("out"));
    let _ = fs::remove_dir_all(root.join("dex/build"));
    let _ = fs::remove_dir_all(root.join("build"));
    run_checked(
        Command::new("cargo").current_dir(root).arg("clean"),
        "cargo clean",
    )?;
    Ok(())
}

fn build_webui(root: &Path) -> Result<()> {
    let webui_dir = root.join("webui");
    if !webui_dir.is_dir() {
        return Ok(());
    }
    let pnpm = if cfg!(windows) { "pnpm.cmd" } else { "pnpm" };
    println!("==> Building WebUI");
    run_checked(
        Command::new(pnpm)
            .current_dir(&webui_dir)
            .args(["install", "--frozen-lockfile"]),
        "pnpm install",
    )?;
    run_checked(
        Command::new(pnpm)
            .current_dir(&webui_dir)
            .args(["run", "build"]),
        "pnpm run build",
    )?;
    Ok(())
}

fn resolve_module_version(root: &Path) -> Result<ModuleVersion> {
    let tag_out = Command::new("git")
        .current_dir(root)
        .args(["describe", "--tags", "--abbrev=0"])
        .output()
        .context("failed to run git describe --tags --abbrev=0")?;
    if !tag_out.status.success() {
        bail!(
            "git describe --tags --abbrev=0 failed: {}",
            String::from_utf8_lossy(&tag_out.stderr).trim()
        );
    }
    let version = String::from_utf8_lossy(&tag_out.stdout).trim().to_string();
    if version.is_empty() {
        bail!("git describe --tags --abbrev=0 returned empty tag");
    }

    let count_out = Command::new("git")
        .current_dir(root)
        .args(["rev-list", "--count", "HEAD"])
        .output()
        .context("failed to run git rev-list --count HEAD")?;
    if !count_out.status.success() {
        bail!(
            "git rev-list --count HEAD failed: {}",
            String::from_utf8_lossy(&count_out.stderr).trim()
        );
    }
    let count_str = String::from_utf8_lossy(&count_out.stdout);
    let commit_count: u64 = count_str
        .trim()
        .parse()
        .with_context(|| format!("invalid git commit count: '{}'", count_str.trim()))?;

    Ok(ModuleVersion {
        version,
        code: VERSION_CODE_BASE + commit_count,
        commit_count,
    })
}

fn stamp_module_prop(prop_path: &Path, version: &str, version_code: &str) -> Result<()> {
    let content = fs::read_to_string(prop_path)
        .with_context(|| format!("failed to read {}", prop_path.display()))?;
    let stamped = content
        .replace(VERSION_PLACEHOLDER, version)
        .replace(VERSION_CODE_PLACEHOLDER, version_code);
    fs::write(prop_path, stamped)
        .with_context(|| format!("failed to write {}", prop_path.display()))?;
    Ok(())
}

fn workspace_root() -> Result<PathBuf> {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest_dir
        .parent()
        .map(Path::to_path_buf)
        .context("failed to determine workspace root")
}

fn detect_android_sdk() -> Result<PathBuf> {
    for var in ["ANDROID_HOME", "ANDROID_SDK_ROOT"] {
        if let Ok(val) = env::var(var) {
            let p = PathBuf::from(val);
            if p.is_dir() {
                return Ok(p);
            }
        }
    }
    let mut candidates = vec![PathBuf::from("/opt/android-sdk")];
    if let Ok(home) = env::var("HOME") {
        candidates.push(PathBuf::from(home).join("Android/Sdk"));
    }
    for c in candidates {
        if c.is_dir() {
            return Ok(c);
        }
    }
    bail!("Android SDK not found; set ANDROID_HOME or ANDROID_SDK_ROOT")
}

fn detect_android_ndk(sdk_dir: &Path) -> Result<PathBuf> {
    for var in ["ANDROID_NDK_HOME", "ANDROID_NDK_ROOT", "NDK_HOME"] {
        if let Ok(val) = env::var(var) {
            let p = PathBuf::from(val);
            if p.is_dir() {
                return Ok(p);
            }
        }
    }
    let ndk_root = sdk_dir.join("ndk");
    let mut candidates: Vec<(Vec<u32>, PathBuf)> = Vec::new();
    if ndk_root.is_dir() {
        for entry in fs::read_dir(&ndk_root)? {
            let path = entry?.path();
            if path.is_dir() && path.join("toolchains/llvm/prebuilt").is_dir() {
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or_default();
                candidates.push((parse_version_tuple(name), path));
            }
        }
    }
    candidates.sort_by(|a, b| a.0.cmp(&b.0));
    candidates
        .pop()
        .map(|(_, p)| p)
        .context("Android NDK not found; set ANDROID_NDK_HOME or install an NDK under $ANDROID_HOME/ndk")
}

fn parse_version_tuple(s: &str) -> Vec<u32> {
    s.split(|c: char| !c.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .filter_map(|part| part.parse::<u32>().ok())
        .collect()
}

fn ndk_llvm_bin_dir(ndk_dir: &Path) -> Result<PathBuf> {
    let prebuilt = ndk_dir.join("toolchains/llvm/prebuilt");
    for entry in fs::read_dir(&prebuilt)
        .with_context(|| format!("failed to read {}", prebuilt.display()))?
    {
        let bin = entry?.path().join("bin");
        if bin.is_dir() {
            return Ok(bin);
        }
    }
    bail!("NDK LLVM bin directory not found under {}", prebuilt.display())
}

fn run_checked(cmd: &mut Command, label: &str) -> Result<()> {
    let status = cmd
        .status()
        .with_context(|| format!("failed to spawn {label}"))?;
    if !status.success() {
        bail!("{label} failed ({status})");
    }
    Ok(())
}

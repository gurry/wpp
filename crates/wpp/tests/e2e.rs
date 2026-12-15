// Copyright (c) Microsoft Corporation
// License: MIT OR Apache-2.0

//! End-to-end WPP tracing tests backed by `tests/fixtures/test-app`.
//!
//! These tests build the standalone nightly fixture crate, extract `.tmf` and
//! `.mof` artifacts from its PDB with `tracepdb.exe`, capture live ETW traces
//! with `logman.exe`, decode them with `tracefmt.exe`, and verify both the
//! extracted PDB annotations and the decoded trace messages.
//!
//! Run from an Administrator or `Performance Log Users` shell with:
//!
//! ```text
//! cargo test -p wpp --test e2e -- --ignored --nocapture
//! ```
//!
//! Optional environment variables:
//! - `WDK_BIN_PATH`: Directory containing `tracepdb.exe` and `tracefmt.exe`.
//! - `WPP_E2E_TOOLCHAIN`: Rustup toolchain used to build `test-app` (default:
//!   `nightly`).
//! - `WPP_E2E_KEEP_ARTIFACTS`: Set to `1` to keep per-test `.etl`/`.txt` temp
//!   directories.

use std::{
    env,
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::{
        Mutex,
        MutexGuard,
        OnceLock,
        atomic::{AtomicU64, Ordering},
    },
};

const PRIMARY_GUID: &str = "7f4c9a12-8b3d-4e56-9a01-2c3d4e5f6071";
const SECONDARY_GUID: &str = "9a8b7c6d-5e4f-4123-89ab-cdef01234567";

const ALL_KEYWORDS: u64 = 0xFFFF_FFFF;
const KW_ENUMS: u64 = 1 << 3;

const LEVEL_INFO: u8 = 4;
const LEVEL_VERBOSE: u8 = 5;

const IGNORE_REASON: &str =
    "requires Windows, nightly Rust, WDK (tracepdb/tracefmt), and ETW session privileges";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum BuildProfile {
    Debug,
    Release,
}

impl BuildProfile {
    fn dir_name(self) -> &'static str {
        match self {
            Self::Debug => "debug",
            Self::Release => "release",
        }
    }
}

struct ToolPaths {
    logman: PathBuf,
    tracepdb: PathBuf,
    tracefmt: PathBuf,
}

struct BuiltFixture {
    exe_path: PathBuf,
    tmf_dir: PathBuf,
    mof_path: PathBuf,
}

#[derive(Clone, Copy)]
struct ProviderSpec {
    guid: &'static str,
    keywords: u64,
    level: u8,
}

#[derive(Debug, Eq, PartialEq)]
struct ParsedTraceLine {
    pid: u32,
    provider: String,
    message: String,
}

impl ParsedTraceLine {
    fn formatted(&self) -> String {
        format!("[{}]{}", self.provider, self.message)
    }
}

// Serialize ETW capture sessions across test threads so concurrent tests
// targeting the same control GUID cannot union each other's enablement masks.
static ETW_SESSION_LOCK: Mutex<()> = Mutex::new(());
static SESSION_SEQ: AtomicU64 = AtomicU64::new(1);

static TOOLS: OnceLock<ToolPaths> = OnceLock::new();
static DEBUG_FIXTURE: OnceLock<BuiltFixture> = OnceLock::new();
static RELEASE_FIXTURE: OnceLock<BuiltFixture> = OnceLock::new();

fn tools() -> &'static ToolPaths {
    TOOLS.get_or_init(|| ToolPaths {
        logman: find_system_tool("logman.exe"),
        tracepdb: find_wdk_tool("tracepdb.exe"),
        tracefmt: find_wdk_tool("tracefmt.exe"),
    })
}

fn fixture_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("test-app")
}

fn fixture_target_dir() -> PathBuf {
    let base_target = env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("..")
                .join("..")
                .join("target")
        });
    std::path::absolute(base_target)
        .expect("failed to resolve E2E target directory")
        .join("e2e-test-app")
}

fn built_fixture(profile: BuildProfile) -> &'static BuiltFixture {
    let cell = match profile {
        BuildProfile::Debug => &DEBUG_FIXTURE,
        BuildProfile::Release => &RELEASE_FIXTURE,
    };
    cell.get_or_init(|| build_and_extract_tmf(profile))
}

fn build_and_extract_tmf(profile: BuildProfile) -> BuiltFixture {
    let toolchain = env::var("WPP_E2E_TOOLCHAIN").unwrap_or_else(|_| String::from("nightly"));
    let manifest_path = fixture_dir().join("Cargo.toml");
    let target_dir = fixture_target_dir();

    let mut cargo = Command::new("cargo");
    cargo
        .arg(format!("+{toolchain}"))
        .arg("build")
        .arg("--locked")
        .arg("--manifest-path")
        .arg(&manifest_path)
        .arg("--target-dir")
        .arg(&target_dir);
    if profile == BuildProfile::Release {
        cargo.arg("--release");
    }

    run_checked(&mut cargo, "cargo build for E2E test-app fixture");

    let build_dir = target_dir.join(profile.dir_name());
    let exe_path = build_dir.join("test-app.exe");
    let pdb_path = build_dir.join("test_app.pdb");
    assert!(
        exe_path.is_file(),
        "expected built executable at '{}'",
        exe_path.display()
    );
    assert!(
        pdb_path.is_file(),
        "expected PDB with WPP annotations at '{}'",
        pdb_path.display()
    );

    let tmf_dir = target_dir.join(format!("tmf-{}", profile.dir_name()));
    if tmf_dir.exists() {
        fs::remove_dir_all(&tmf_dir).unwrap_or_else(|err| {
            panic!(
                "failed to clean previous TMF directory '{}': {err}",
                tmf_dir.display()
            )
        });
    }
    fs::create_dir_all(&tmf_dir).unwrap_or_else(|err| {
        panic!(
            "failed to create TMF directory '{}': {err}",
            tmf_dir.display()
        )
    });

    let mut tracepdb = Command::new(&tools().tracepdb);
    tracepdb
        .current_dir(&tmf_dir)
        .arg("-f")
        .arg(&pdb_path)
        .arg("-p")
        .arg(&tmf_dir);
    run_checked(&mut tracepdb, "tracepdb.exe");

    let tmf_files = list_files_with_ext(&tmf_dir, "tmf");
    assert!(
        !tmf_files.is_empty(),
        "tracepdb.exe produced no .tmf files in '{}' from '{}'",
        tmf_dir.display(),
        pdb_path.display()
    );

    let mof_path = tmf_dir.join("test_app.mof");
    assert!(
        mof_path.is_file(),
        "tracepdb.exe did not produce expected MOF file '{}'",
        mof_path.display()
    );

    BuiltFixture {
        exe_path,
        tmf_dir,
        mof_path,
    }
}

struct EtwSession<'a> {
    _lock: MutexGuard<'a, ()>,
    session_name: String,
    artifacts_dir: PathBuf,
    etl_path: PathBuf,
    active: bool,
}

impl<'a> EtwSession<'a> {
    fn start(test_name: &str, providers: &[ProviderSpec]) -> Self {
        assert!(!providers.is_empty(), "at least one provider is required");

        let lock = ETW_SESSION_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        let seq = SESSION_SEQ.fetch_add(1, Ordering::Relaxed);
        let session_name = format!("wpp-e2e-{}-{seq}-{test_name}", std::process::id());
        let artifacts_dir = env::temp_dir().join(&session_name);
        fs::create_dir_all(&artifacts_dir).unwrap_or_else(|err| {
            panic!(
                "failed to create temp artifacts directory '{}': {err}",
                artifacts_dir.display()
            )
        });
        let etl_path = artifacts_dir.join("trace.etl");

        let first = providers[0];
        let mut start_cmd = Command::new(&tools().logman);
        start_cmd
            .arg("start")
            .arg(&session_name)
            .arg("-p")
            .arg(format!("{{{}}}", first.guid))
            .arg(format!("0x{:x}", first.keywords))
            .arg(first.level.to_string())
            .arg("-o")
            .arg(&etl_path)
            .arg("-ets");

        let start_output = start_cmd
            .output()
            .unwrap_or_else(|err| panic!("failed to invoke '{}': {err}", tools().logman.display()));
        if !start_output.status.success() {
            let _ = fs::remove_dir_all(&artifacts_dir);
            panic!(
                "logman start failed (exit {:?}). Ensure you are running from an Administrator or \
                 Performance Log Users terminal.\nstdout:\n{}\nstderr:\n{}",
                start_output.status.code(),
                String::from_utf8_lossy(&start_output.stdout),
                String::from_utf8_lossy(&start_output.stderr),
            );
        }

        let session = Self {
            _lock: lock,
            session_name,
            artifacts_dir,
            etl_path,
            active: true,
        };

        for provider in &providers[1..] {
            let mut update_cmd = Command::new(&tools().logman);
            update_cmd
                .arg("update")
                .arg("trace")
                .arg(&session.session_name)
                .arg("-p")
                .arg(format!("{{{}}}", provider.guid))
                .arg(format!("0x{:x}", provider.keywords))
                .arg(provider.level.to_string())
                .arg("-ets");
            run_checked(&mut update_cmd, "logman update trace");
        }

        session
    }

    fn stop(&mut self) {
        if !self.active {
            return;
        }
        self.active = false;
        let mut stop_cmd = Command::new(&tools().logman);
        stop_cmd.arg("stop").arg(&self.session_name).arg("-ets");
        run_checked(&mut stop_cmd, "logman stop");
    }

    fn decode(&mut self, tmf_dir: &Path) -> String {
        self.stop();
        assert!(
            self.etl_path.is_file(),
            "logman did not produce expected ETL capture '{}'",
            self.etl_path.display()
        );

        let txt_path = self.artifacts_dir.join("decoded.txt");
        let mut tracefmt = Command::new(&tools().tracefmt);
        tracefmt
            .current_dir(&self.artifacts_dir)
            .arg(&self.etl_path)
            .arg("-p")
            .arg(tmf_dir)
            .arg("-o")
            .arg(&txt_path)
            .arg("-cp")
            .arg("utf8")
            .arg("-nosummary");

        let output = run_checked(&mut tracefmt, "tracefmt.exe");
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_no_decode_errors(&stdout, "tracefmt stdout");
        assert_no_decode_errors(&stderr, "tracefmt stderr");

        let decoded = fs::read_to_string(&txt_path).unwrap_or_else(|err| {
            panic!(
                "failed to read decoded trace output '{}': {err}",
                txt_path.display()
            )
        });
        assert_no_decode_errors(&decoded, "tracefmt decoded output");
        decoded
    }
}

impl Drop for EtwSession<'_> {
    fn drop(&mut self) {
        if self.active {
            self.active = false;
            let _ = Command::new(&tools().logman)
                .arg("stop")
                .arg(&self.session_name)
                .arg("-ets")
                .output();
        }
        if env::var("WPP_E2E_KEEP_ARTIFACTS").as_deref() != Ok("1") {
            let _ = fs::remove_dir_all(&self.artifacts_dir);
        }
    }
}

fn capture_traces(
    test_name: &str,
    profile: BuildProfile,
    providers: &[ProviderSpec],
) -> (u32, Vec<String>) {
    let fixture = built_fixture(profile);
    let mut session = EtwSession::start(test_name, providers);

    let child = Command::new(&fixture.exe_path)
        .spawn()
        .unwrap_or_else(|err| panic!("failed to launch '{}': {err}", fixture.exe_path.display()));
    let child_pid = child.id();
    let output = child.wait_with_output().unwrap_or_else(|err| {
        panic!(
            "failed while waiting for '{}': {err}",
            fixture.exe_path.display()
        )
    });
    assert!(
        output.status.success(),
        "fixture exited with {:?}\nstdout:\n{}\nstderr:\n{}",
        output.status.code(),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );

    let decoded = session.decode(&fixture.tmf_dir);
    let lines = parse_decoded_traces(&decoded, child_pid);
    (child_pid, lines)
}

fn expected_primary_info_and_above(pid: u32) -> Vec<String> {
    vec![
        format!("[ProviderA]E2E app started, pid={pid}"),
        String::from("[ProviderA]Plain message with no arguments"),
        String::from("[ProviderA]Critical alert code=999"),
        String::from("[ProviderA]Error occurred status=-1"),
        String::from("[ProviderA]Warning threshold=80"),
        String::from(
            // tracefmt.exe formats an empty null-terminated ItemString as
            // `<NULL>`.
            "[ProviderA]Flags and strings: ok=0x00000001(true), fail=0x00000000(false), \
             cstr=c-lit, cstring=c-owned, str=str-slice, owned=owned-str, empty=[<NULL>]",
        ),
        String::from(
            "[ProviderA]Signed literals: i8=65, i16=-1600, i32=-320000, i64=-64000000000, \
             isize=-42",
        ),
        String::from(
            "[ProviderA]Unsigned literals: u8=130, u16=60000, u32=4000000000, \
             u64=18000000000000000000, usize=40960",
        ),
        String::from(
            "[ProviderA]Signed variables and ref: v1=66, v2=-1600, v3=-320000, v4=-64000000000, \
             v5=-42, ref_v3=-320000",
        ),
        String::from(
            "[ProviderA]Unsigned variables and custom: u1=255, u2=60000, u3=4000000000, \
             u4=18000000000000000000, u5=40960, custom=0xdeadbeef",
        ),
        String::from("[ProviderA]Box fields: value=42, text=boxed"),
        String::from("[ProviderA]Rc fields: value=-42, text=rc-shared"),
        String::from("[ProviderA]Arc fields: state=0x00000002(Ready), text=arc-shared"),
        String::from(
            "[ProviderA]Custom enums: byte=0x00000002(Ready), short=0x0000000a(Warning), \
             long=0x00000002(Recovering), implicit=0x00000002(Ready), mixed=0x0000000b(Failed)",
        ),
        String::from("[ProviderA]Submodule trace: module=submod, count=42"),
    ]
}

fn expected_secondary_traces() -> Vec<String> {
    vec![
        String::from("[ProviderB]Generic values: first=123, second=generic-str"),
        String::from("[ProviderB]Generic values: first=2147483647, second=32767"),
        String::from("[ProviderB]Generic values: first=4294967295, second=65535"),
        String::from("[ProviderB]Secondary extra message: tag=done"),
    ]
}

fn expected_all_traces(pid: u32) -> Vec<String> {
    let mut lines = expected_primary_info_and_above(pid);
    // Insert the 5 Verbose Work loop iterations right before the submodule
    // trace.
    let submod_line = lines.pop().expect("submodule line");
    lines.extend([
        String::from("[ProviderA]Processed item=1, running total=1"),
        String::from("[ProviderA]Processed item=2, running total=3"),
        String::from("[ProviderA]Processed item=3, running total=6"),
        String::from("[ProviderA]Processed item=4, running total=10"),
        String::from("[ProviderA]Processed item=5, running total=15"),
    ]);
    lines.push(submod_line);
    lines.extend(expected_secondary_traces());
    lines
}

fn verify_pdb_annotations_for_profile(profile: BuildProfile) {
    let fixture = built_fixture(profile);

    // 1. Verify TMC: control-GUID annotations extracted into test_app.mof.
    let mof = fs::read_to_string(&fixture.mof_path)
        .unwrap_or_else(|err| panic!("failed to read MOF '{}': {err}", fixture.mof_path.display()));

    for expected in [
        "class test_appProviderA : EventTrace",
        &format!("guid(\"{{{PRIMARY_GUID}}}\")"),
        "\"General\"",
        "\"Literals\"",
        "\"Variables\"",
        "\"Enums\"",
        "\"Work\"",
        "\"Submod\"",
        "\"0x00000001\"",
        "\"0x00000002\"",
        "\"0x00000004\"",
        "\"0x00000008\"",
        "\"0x00000010\"",
        "\"0x00000020\"",
        "class test_appProviderB : EventTrace",
        &format!("guid(\"{{{SECONDARY_GUID}}}\")"),
        "\"Generics\"",
        "\"Extra\"",
    ] {
        assert!(
            mof.contains(expected),
            "[{profile:?}] MOF missing expected TMC entry `{expected}`:\n{mof}"
        );
    }

    // 2. Verify TMF: per-module decode GUIDs and message metadata.
    let tmf_files = list_files_with_ext(&fixture.tmf_dir, "tmf");
    // Expect at least 3 TMF files: ProviderA (main.rs), ProviderA (submod.rs),
    // and ProviderB (main.rs).
    assert!(
        tmf_files.len() >= 3,
        "[{profile:?}] expected at least 3 per-module TMF files, found {}: {tmf_files:?}",
        tmf_files.len()
    );

    let mut primary_tmf_count = 0;
    let mut secondary_tmf_count = 0;
    let mut combined_tmf = String::new();

    for path in &tmf_files {
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .expect("UTF-8 TMF filename")
            .to_ascii_lowercase();
        assert_ne!(
            stem, PRIMARY_GUID,
            "[{profile:?}] TMF decode GUID must be distinct from ProviderA control GUID"
        );
        assert_ne!(
            stem, SECONDARY_GUID,
            "[{profile:?}] TMF decode GUID must be distinct from ProviderB control GUID"
        );

        let content = fs::read_to_string(path)
            .unwrap_or_else(|err| panic!("failed to read TMF '{}': {err}", path.display()));
        if content.contains(&format!("{stem} ProviderA")) {
            primary_tmf_count += 1;
        }
        if content.contains(&format!("{stem} ProviderB")) {
            secondary_tmf_count += 1;
        }
        combined_tmf.push_str(&content);
        combined_tmf.push('\n');
    }

    assert!(
        primary_tmf_count >= 2,
        "[{profile:?}] expected ProviderA traces to split across main.rs and submod.rs TMFs, \
         found {primary_tmf_count}"
    );
    assert!(
        secondary_tmf_count >= 1,
        "[{profile:?}] expected at least 1 TMF for ProviderB, found {secondary_tmf_count}"
    );

    for expected in [
        "LEVEL=TRACE_LEVEL_CRITICAL",
        "LEVEL=TRACE_LEVEL_ERROR",
        "LEVEL=TRACE_LEVEL_WARNING",
        "LEVEL=TRACE_LEVEL_INFORMATION",
        "LEVEL=TRACE_LEVEL_VERBOSE",
        "FLAGS=General",
        "FLAGS=Literals",
        "FLAGS=Variables",
        "FLAGS=Enums",
        "FLAGS=Work",
        "FLAGS=Submod",
        "FLAGS=Generics",
        "FLAGS=Extra",
        "FUNC=",
        "ItemUChar",
        "ItemShort",
        "ItemLong",
        "ItemLongLong",
        "ItemULongLong",
        "ItemString",
        "ItemListByte(false,true)",
        "ItemListByte(Unknown,Starting,Ready)",
        "ItemListShort(Unknown,Warning=10,Failed=100)",
        "ItemListLong(Offline,Online,Recovering)",
        "ItemListShort(Unknown,Warning=10,Failed)",
        "Signed literals: i8=%10!u!, i16=%11!hd!",
        "Unsigned literals: u8=%10!u!, u16=%11!hu!",
        "Box fields: value=%10!lu!, text=%11!s!",
        "Rc fields: value=%10!ld!, text=%11!s!",
        "Arc fields: state=%10!s!, text=%11!s!",
    ] {
        assert!(
            combined_tmf.contains(expected),
            "[{profile:?}] extracted TMFs missing expected annotation \
             `{expected}`:\n{combined_tmf}"
        );
    }

    let profile_func_checks: &[&str] = match profile {
        BuildProfile::Debug => &[
            "FUNC=test_app::main",
            "emit_submodule_trace",
            "trace_generic_values",
        ],
        BuildProfile::Release => &[
            // In release builds, LLVM may inline small helpers into `main`, so
            // `FUNC=` resolves to the enclosing function (`test_app::main`).
            "FUNC=test_app::main",
        ],
    };
    for expected in profile_func_checks {
        assert!(
            combined_tmf.contains(expected),
            "[{profile:?}] extracted TMFs missing expected FUNC annotation \
             `{expected}`:\n{combined_tmf}"
        );
    }
}

// ── E2E tests (opt-in via `-- --ignored`) ───────────────────────────────────

#[test]
#[ignore = "requires Windows, nightly Rust, WDK (tracepdb/tracefmt), and ETW session privileges"]
fn e2e_debug_pdb_annotations() {
    verify_pdb_annotations_for_profile(BuildProfile::Debug);
}

#[test]
#[ignore = "requires Windows, nightly Rust, WDK (tracepdb/tracefmt), and ETW session privileges"]
fn e2e_release_pdb_annotations() {
    verify_pdb_annotations_for_profile(BuildProfile::Release);
}

#[test]
#[ignore = "requires Windows, nightly Rust, WDK (tracepdb/tracefmt), and ETW session privileges"]
fn e2e_debug_all_traces() {
    let (pid, actual) = capture_traces(
        "debug-all",
        BuildProfile::Debug,
        &[
            ProviderSpec {
                guid: PRIMARY_GUID,
                keywords: ALL_KEYWORDS,
                level: LEVEL_VERBOSE,
            },
            ProviderSpec {
                guid: SECONDARY_GUID,
                keywords: ALL_KEYWORDS,
                level: LEVEL_VERBOSE,
            },
        ],
    );
    assert_eq!(actual, expected_all_traces(pid));
}

#[test]
#[ignore = "requires Windows, nightly Rust, WDK (tracepdb/tracefmt), and ETW session privileges"]
fn e2e_level_filtering() {
    let (pid, actual) = capture_traces(
        "level-filter",
        BuildProfile::Debug,
        &[ProviderSpec {
            guid: PRIMARY_GUID,
            keywords: ALL_KEYWORDS,
            level: LEVEL_INFO,
        }],
    );
    assert_eq!(actual, expected_primary_info_and_above(pid));
}

#[test]
#[ignore = "requires Windows, nightly Rust, WDK (tracepdb/tracefmt), and ETW session privileges"]
fn e2e_keyword_filtering() {
    let (_pid, actual) = capture_traces(
        "keyword-filter",
        BuildProfile::Debug,
        &[ProviderSpec {
            guid: PRIMARY_GUID,
            keywords: KW_ENUMS,
            level: LEVEL_VERBOSE,
        }],
    );
    assert_eq!(
        actual,
        vec![String::from(
            "[ProviderA]Custom enums: byte=0x00000002(Ready), short=0x0000000a(Warning), \
             long=0x00000002(Recovering), implicit=0x00000002(Ready), mixed=0x0000000b(Failed)",
        )]
    );
}

#[test]
#[ignore = "requires Windows, nightly Rust, WDK (tracepdb/tracefmt), and ETW session privileges"]
fn e2e_provider_isolation() {
    let (_pid, actual) = capture_traces(
        "provider-iso",
        BuildProfile::Debug,
        &[ProviderSpec {
            guid: SECONDARY_GUID,
            keywords: ALL_KEYWORDS,
            level: LEVEL_VERBOSE,
        }],
    );
    assert_eq!(actual, expected_secondary_traces());
}

#[test]
#[ignore = "requires Windows, nightly Rust, WDK (tracepdb/tracefmt), and ETW session privileges"]
fn e2e_release_all_traces() {
    let (pid, actual) = capture_traces(
        "release-all",
        BuildProfile::Release,
        &[
            ProviderSpec {
                guid: PRIMARY_GUID,
                keywords: ALL_KEYWORDS,
                level: LEVEL_VERBOSE,
            },
            ProviderSpec {
                guid: SECONDARY_GUID,
                keywords: ALL_KEYWORDS,
                level: LEVEL_VERBOSE,
            },
        ],
    );
    assert_eq!(actual, expected_all_traces(pid));
}

// ── Helpers & non-ignored unit tests ────────────────────────────────────────

fn run_checked(cmd: &mut Command, label: &str) -> Output {
    let output = cmd
        .output()
        .unwrap_or_else(|err| panic!("failed to execute {label}: {err}"));
    assert!(
        output.status.success(),
        "{label} failed with exit code {:?}\nstdout:\n{}\nstderr:\n{}",
        output.status.code(),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    output
}

fn list_files_with_ext(dir: &Path, ext: &str) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in fs::read_dir(dir)
        .unwrap_or_else(|err| panic!("failed to read directory '{}': {err}", dir.display()))
    {
        let path = entry.expect("directory entry").path();
        if path.is_file()
            && path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case(ext))
        {
            files.push(path);
        }
    }
    files.sort();
    files
}

fn find_on_path(name: &str) -> Option<PathBuf> {
    let path_var = env::var_os("PATH")?;
    for dir in env::split_paths(&path_var) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn find_system_tool(name: &str) -> PathBuf {
    if let Some(found) = find_on_path(name) {
        return found;
    }
    if let Some(system_root) = env::var_os("SystemRoot") {
        let candidate = PathBuf::from(system_root).join("System32").join(name);
        if candidate.is_file() {
            return candidate;
        }
    }
    panic!("cannot find {name} on PATH or in System32 ({IGNORE_REASON})");
}

fn find_wdk_tool(name: &str) -> PathBuf {
    if let Ok(wdk_bin) = env::var("WDK_BIN_PATH") {
        let candidate = PathBuf::from(&wdk_bin).join(name);
        assert!(
            candidate.is_file(),
            "cannot find {name} in WDK_BIN_PATH='{wdk_bin}'"
        );
        return candidate;
    }

    if let Some(found) = find_on_path(name) {
        return found;
    }

    if let Some(pf86) = env::var_os("ProgramFiles(x86)") {
        let kits_bin = PathBuf::from(pf86)
            .join("Windows Kits")
            .join("10")
            .join("bin");
        if kits_bin.is_dir() {
            let mut versioned_dirs: Vec<((u32, u32, u32, u32), PathBuf)> = fs::read_dir(&kits_bin)
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|entry| {
                    let path = entry.path();
                    if !path.is_dir() {
                        return None;
                    }
                    let ver = parse_kit_version(entry.file_name().to_str()?)?;
                    Some((ver, path))
                })
                .collect();
            versioned_dirs.sort_by_key(|a| std::cmp::Reverse(a.0));

            let mut search_roots: Vec<PathBuf> =
                versioned_dirs.into_iter().map(|(_, p)| p).collect();
            search_roots.push(kits_bin);

            let arches: &[&str] = if cfg!(target_arch = "aarch64") {
                &["arm64", "x64", "x86"]
            } else {
                &["x64", "x86", "arm64"]
            };

            for root in search_roots {
                for arch in arches {
                    let candidate = root.join(arch).join(name);
                    if candidate.is_file() {
                        return candidate;
                    }
                }
            }
        }
    }

    panic!(
        "cannot find {name}. Install the Windows Driver Kit (WDK) or set WDK_BIN_PATH \
         ({IGNORE_REASON})"
    );
}

fn parse_kit_version(name: &str) -> Option<(u32, u32, u32, u32)> {
    let mut parts = name.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let build = parts.next()?.parse().ok()?;
    let revision = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, build, revision))
}

fn assert_no_decode_errors(text: &str, context: &str) {
    for marker in ["No Format Information", "Unknown("] {
        assert!(
            !text.contains(marker),
            "{context} contains WPP decode failure marker `{marker}`:\n{text}"
        );
    }
}

/// Parses a single `tracefmt.exe` line of the form:
/// `[<cpu>]<pid_hex>.<tid_hex>::<date>-<time> [<Provider>]<message>`
fn parse_tracefmt_line(line: &str) -> Result<ParsedTraceLine, String> {
    let after_cpu = line
        .strip_prefix('[')
        .and_then(|rest| rest.split_once(']'))
        .map(|(_, rest)| rest)
        .ok_or_else(|| format!("missing [cpu] prefix in tracefmt line: {line:?}"))?;

    let (pid_hex, rest) = after_cpu
        .split_once('.')
        .ok_or_else(|| format!("missing hex PID separator in tracefmt line: {line:?}"))?;
    let pid = u32::from_str_radix(pid_hex, 16)
        .map_err(|err| format!("invalid hex PID {pid_hex:?} in tracefmt line {line:?}: {err}"))?;

    let (_, after_prefix) = rest
        .split_once(' ')
        .ok_or_else(|| format!("missing message separator in tracefmt line: {line:?}"))?;

    let (provider, message) = after_prefix
        .strip_prefix('[')
        .and_then(|s| s.split_once(']'))
        .ok_or_else(|| format!("missing [Provider] prefix in tracefmt line: {line:?}"))?;

    Ok(ParsedTraceLine {
        pid,
        provider: provider.to_string(),
        message: message.to_string(),
    })
}

fn parse_decoded_traces(decoded: &str, expected_pid: u32) -> Vec<String> {
    // `tracefmt -cp utf8` writes a leading UTF-8 BOM.
    let decoded = decoded.strip_prefix('\u{feff}').unwrap_or(decoded);
    let mut lines = Vec::new();
    for raw in decoded.lines() {
        let trimmed = raw.trim_end_matches('\r');
        if trimmed.is_empty() {
            continue;
        }
        let parsed = parse_tracefmt_line(trimmed).unwrap_or_else(|err| panic!("{err}"));
        if parsed.pid == expected_pid {
            lines.push(parsed.formatted());
        }
    }
    lines
}

#[test]
fn parse_tracefmt_line_extracts_pid_provider_and_message() {
    let line = "[0]546C.A040::12/02/2026-07:08:32.717 [ProviderA]E2E app started, pid=21612";
    let parsed = parse_tracefmt_line(line).expect("valid tracefmt line");
    assert_eq!(parsed.pid, 0x546C);
    assert_eq!(parsed.provider, "ProviderA");
    assert_eq!(parsed.message, "E2E app started, pid=21612");
    assert_eq!(parsed.formatted(), "[ProviderA]E2E app started, pid=21612");
}

#[test]
fn parse_decoded_traces_filters_by_pid_and_handles_crlf() {
    let decoded = "\
[0]0064.0001::12/02/2026-07:08:32.717 [ProviderA]keep me\r\n[1]0065.0002::12/02/2026-07:08:32.718 \
                   [ProviderA]other process\r\n\r\n[0]0064.0001::12/02/2026-07:08:32.719 \
                   [ProviderB]keep me too\r\n";

    let lines = parse_decoded_traces(decoded, 100);
    assert_eq!(lines, vec!["[ProviderA]keep me", "[ProviderB]keep me too",]);
}

#[test]
#[should_panic(expected = "WPP decode failure marker")]
fn assert_no_decode_errors_rejects_missing_format_info() {
    assert_no_decode_errors(
        "[0]0064.0001::12/02/2026-07:08:32.717 No Format Information found for GUID",
        "test",
    );
}

#[test]
fn parse_decoded_traces_strips_leading_utf8_bom() {
    let decoded =
        "\u{feff}[1]0F38.1B8C::12/11/2026-05:10:25.827 [ProviderA]E2E app started, pid=3896\r\n";
    let lines = parse_decoded_traces(decoded, 0x0F38);
    assert_eq!(lines, vec!["[ProviderA]E2E app started, pid=3896"]);
}

#[test]
fn parse_kit_version_parses_and_orders_correctly() {
    assert_eq!(parse_kit_version("10.0.26100.0"), Some((10, 0, 26100, 0)));
    assert!(parse_kit_version("10.0.26100.0") > parse_kit_version("10.0.22621.0"));
    assert_eq!(parse_kit_version("x64"), None);
    assert_eq!(parse_kit_version("10.0.26100"), None);
}

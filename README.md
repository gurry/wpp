# wpp

WPP software tracing for Rust Windows drivers.

## Crates

* [wpp](./crates/wpp): `no_std` tracing runtime, ETW bindings, field encoding, and
  kernel-mode Inflight Trace Recorder (IFR) support. Re-exports the tracing macros.
* [wpp-macros](./crates/wpp-macros): `wpp_control_guids!`, `WppField`, and the
  implementation of the generated `trace!` macro.

The `kernel_mode` feature selects kernel ETW APIs and IFR support. Without this
feature, the runtime uses user-mode ETW APIs from `onecore_apiset`, and the
generated tracing code omits IFR, which is only available in kernel mode.

Applications expanding tracing macros that emit PDB annotations currently require
nightly Rust and `#![feature(codeview_annotation)]`. Building and testing the
crates themselves does not require that feature gate. Linking a kernel-mode
driver still requires its usual WDK build environment.

Control GUIDs passed to `wpp_control_guids!` must be quoted string literals,
for example `MyProvider "84bdb2e9-829e-41b3-b891-02f454bc2bd7" { GENERAL }`.

## Examples

Each example is built separately from its own directory with `cargo +nightly build`.

* [kmdf-driver](./examples/kmdf-driver): KMDF driver tracing through ETW and IFR.
* [umdf-driver](./examples/umdf-driver): UMDF driver tracing through ETW and IFR.
* [test-app](./examples/test-app): Rust console application tracing
  through ETW.

## End-to-End Tests

`crates/wpp/tests/e2e.rs` builds a dedicated standalone nightly fixture
([test-app](./crates/wpp/tests/fixtures/test-app)), verifies the `TMC:` and
`TMF:` PDB annotations extracted by `tracepdb.exe`, captures live ETW traces
with `logman.exe`, and checks decoded messages from `tracefmt.exe`.

These tests are marked `#[ignore]` because they require Windows, nightly Rust,
the Windows Driver Kit (`tracepdb.exe` and `tracefmt.exe`), and Administrator
or `Performance Log Users` privileges. Run them with:

```powershell
cargo test -p wpp --test e2e -- --ignored --nocapture
```

Optional environment variables:

* `WDK_BIN_PATH`: Directory containing `tracepdb.exe` and `tracefmt.exe`
  (otherwise discovered from `PATH` or `Windows Kits\10\bin`).
* `WPP_E2E_TOOLCHAIN`: Rustup toolchain used to build the fixture (default:
  `nightly`).
* `WPP_E2E_KEEP_ARTIFACTS=1`: Keep per-test `.etl`/`.txt` temp directories
  after the test finishes.

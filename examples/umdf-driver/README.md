# UMDF Driver

A skeleton UMDF driver based on
[`windows-drivers-rs`](https://github.com/microsoft/windows-drivers-rs/tree/main/examples/sample-umdf-driver)
demonstrating WPP tracing for both ETW and IFR.

It creates a WDF driver and device and traces driver entry, device creation,
errors, and unload.

## Build

### Prerequisites

* WDK environment (either via eWDK or an installed WDK and Visual Studio C++ build tools)
* LLVM / `libclang` (set `LIBCLANG_PATH` if not on `PATH`)
* Nightly Rust toolchain (required for `#![feature(codeview_annotation)]`)
* (Optional) [`cargo-wdk`](https://crates.io/crates/cargo-wdk) for building and packaging

To compile only, run `cargo +nightly build` in this directory.

To build and package the driver and test certificate, run:

```powershell
cargo +nightly wdk build --sample
```

The driver package is emitted at `target\<profile>\umdf_driver_package`.

## Install

1. Copy the packaged driver directory (`target\<profile>\umdf_driver_package`)
   and `devgen.exe` from the WDK Developer Tools to the device under test (DUT).
2. Install `WDRLocalTestCert.cer` from the package directory on the DUT into
   both **Trusted Root Certification Authorities** and **Trusted Publishers**
   (Local Machine).
3. Install the driver:
   * In the package directory, run: `pnputil.exe /add-driver umdf_driver.inf /install`
4. Create a software device:
   * Run: `devgen.exe /add /hardwareid "root\UMDF_DRIVER_HW_ID"`

## Capturing Traces

Run from an elevated prompt on the DUT to capture ETW traces:

```powershell
logman start umdf-wpp -p "{584ff3b7-6c1d-4fe5-8d54-c089f8c120b8}" 0xffffffff 5 -o umdf-wpp.etl -ets
# Load/exercise/unload the driver
logman stop umdf-wpp -ets
```

Extract TMF files from the matching PDB and decode the capture using the WDK
tools:

```powershell
tracepdb.exe -f .\target\debug\umdf_driver.pdb -p .\tmf
tracefmt.exe umdf-wpp.etl -p .\tmf -o umdf-wpp.txt -nosummary
```

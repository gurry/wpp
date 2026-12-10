# KMDF Driver

A skeleton KMDF driver based on
[`windows-drivers-rs`](https://github.com/microsoft/windows-drivers-rs/tree/main/examples/sample-kmdf-driver)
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

The driver package is emitted at `target\<profile>\kmdf_driver_package`.

## Install

1. Copy the packaged driver directory (`target\<profile>\kmdf_driver_package`)
   and `devgen.exe` from the WDK Developer Tools to the device under test (DUT).
2. Install `WDRLocalTestCert.cer` from the package directory on the DUT into
   both **Trusted Root Certification Authorities** and **Trusted Publishers**
   (Local Machine).
3. Install the driver:
   * In the package directory, run: `pnputil.exe /add-driver kmdf_driver.inf /install`
4. Create a software device:
   * Run: `devgen.exe /add /hardwareid "root\KMDF_DRIVER_HW_ID"`

## Capturing Traces

Run from an elevated prompt on the DUT to capture ETW traces:

```powershell
logman start kmdf-wpp -p "{f6912289-953b-48fa-b213-44bf82ae9623}" 0xffffffff 5 -o kmdf-wpp.etl -ets
# Load/exercise/unload the driver
logman stop kmdf-wpp -ets
```

Extract TMF files from the matching PDB and decode the capture using the WDK
tools:

```powershell
tracepdb.exe -f .\target\debug\kmdf_driver.pdb -p .\tmf
tracefmt.exe kmdf-wpp.etl -p .\tmf -o kmdf-wpp.txt -nosummary
```


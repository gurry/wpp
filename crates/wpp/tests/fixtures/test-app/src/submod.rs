// Copyright (c) Microsoft Corporation
// License: MIT OR Apache-2.0

//! Submodule emitting a trace to verify per-module decode GUID generation.

// Keep out-of-line in release builds to avoid an upstream LLVM CodeView bug:
// `trace!` is defined in `main.rs`, so inlining a submodule function into
// `main` emits `ChangeFile` inside `S_INLINESITE` with `DEBUG_S_INLINEELINES`
// `sig=0`, causing `dbghelp.dll` / `tracepdb.exe` to skip annotations in `main`.
#[inline(never)]
pub fn emit_submodule_trace() {
    trace!(
        INFO,
        SUBMOD,
        "Submodule trace: module={}, count={}",
        "submod",
        42_u32
    );
}

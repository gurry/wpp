// Copyright (c) Microsoft Corporation
// License: MIT OR Apache-2.0

use wpp::{Level::Info, trace};

use crate::ProviderA::Keyword::Submod;

// Emitting in a separate submodule to exercise
// per-module decode GUID generation and SRC location tracking
pub fn emit_submodule_trace() {
    trace!(
        Info,
        Submod, "Submodule trace: module={}, count={}", "submod", 42_u32
    );
}

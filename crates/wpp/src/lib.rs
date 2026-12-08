// Copyright (c) Microsoft Corporation
// License: MIT OR Apache-2.0

//! WPP software tracing runtime for Rust drivers.
//!
//! Provides the runtime types and ETW bindings needed by the code generated
//! by `wpp_control_guids!` and `trace!` macros.
//! Uses user-mode APIs unless the `kernel_mode` feature is enabled.

#![no_std]

extern crate alloc;

pub mod etw;
pub mod field;
pub mod ifr;
pub mod provider;

pub use field::{IntoWppField, WppField};
pub use ifr::IfrState;
#[doc(hidden)]
pub use provider::{Keyword, KeywordInfo, assert_keyword};
pub use provider::{Level, ProviderState};
pub use wpp_macros::{WppField, trace, wpp_control_guids};

/// GUID layout matching the Windows GUID structure.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GUID {
    pub data1: u32,
    pub data2: u16,
    pub data3: u16,
    pub data4: [u8; 8],
}

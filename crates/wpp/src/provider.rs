// Copyright (c) Microsoft Corporation
// License: MIT OR Apache-2.0

//! Runtime state for ETW providers.

use core::sync::atomic::{AtomicU8, AtomicU64, Ordering};

use crate::GUID;

pub const UNINITIALIZED: u8 = 0;
pub const INITIALIZING: u8 = 1;
pub const INITIALIZED: u8 = 2;

/// The verbosity level of a trace message
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Level {
    Critical = 1,
    Error = 2,
    Warning = 3,
    Info = 4,
    Verbose = 5,
}

#[doc(hidden)]
impl Level {
    pub const fn as_u8(self) -> u8 {
        self as u8
    }

    pub const fn as_trace_level_str(self) -> &'static str {
        match self {
            Self::Critical => "TRACE_LEVEL_CRITICAL",
            Self::Error => "TRACE_LEVEL_ERROR",
            Self::Warning => "TRACE_LEVEL_WARNING",
            Self::Info => "TRACE_LEVEL_INFORMATION",
            Self::Verbose => "TRACE_LEVEL_VERBOSE",
        }
    }
}

/// Struct used to smuggle various kinds of info into
/// the expansion of the `trace!()` macro via the keyword
/// enum arg passed to it
#[doc(hidden)]
#[derive(Clone, Copy)]
pub struct KeywordInfo {
    pub name: &'static str,
    pub bit_pos: u32,
    pub provider_name: &'static str,
    pub control_guid: GUID,
    pub etw_state: &'static ProviderState,
    #[cfg(feature = "ifr")]
    pub ifr_state: &'static crate::IfrState,
}

/// A marker trait for a keyword.
/// Used only for its custom diagnostic
#[doc(hidden)]
#[diagnostic::on_unimplemented(
    message = "expected keyword, found `{Self}`",
    label = "not a keyword",
    note = "keywords are declared using the macro `wpp::wpp_control_guids!`"
)]
pub trait Keyword {}

/// Asserts that a type implements the `Keyword` trait.
///
/// Used to check that keyword arg passed to the `trace!`
/// macro is an actual keyword
#[doc(hidden)]
pub const fn assert_keyword<K: Keyword>(_: &K) {}

/// Runtime state for a single ETW provider.
///
/// Holds the registration handle and the currently-enabled level/keywords,
/// updated atomically by the ETW enable callback.
///
/// The `init_state` field tracks the lifecycle:
/// UNINITIALIZED → INITIALIZING → INITIALIZED.
/// This prevents double-registration and ensures safe concurrent access
/// between `init()`, `clean_up()`, and `trace!` calls.
// TODO: Check if this is really necessary
#[doc(hidden)]
pub struct ProviderState {
    pub reg_handle: AtomicU64,
    pub enabled_level: AtomicU8,
    pub enabled_keywords: AtomicU64,
    pub init_state: AtomicU8,
}

impl ProviderState {
    pub const fn new() -> Self {
        Self {
            reg_handle: AtomicU64::new(0),
            enabled_level: AtomicU8::new(0),
            enabled_keywords: AtomicU64::new(0), // TODO: This should be 32 bits size, confirm this
            init_state: AtomicU8::new(UNINITIALIZED),
        }
    }

    /// Fast-path check: returns `true` only if the provider is currently
    /// enabled at the given level and keyword by a trace controller.
    #[inline]
    pub fn is_enabled(&self, level: u8, keyword: u64) -> bool {
        let cur_level = self.enabled_level.load(Ordering::Relaxed);
        if level > cur_level {
            return false;
        }
        let cur_kw = self.enabled_keywords.load(Ordering::Relaxed);
        keyword == 0 || (keyword & cur_kw) != 0
    }

    #[inline]
    pub fn reg_handle(&self) -> u64 {
        self.reg_handle.load(Ordering::Relaxed)
    }
}

// Implemented only to please clippy
impl Default for ProviderState {
    fn default() -> Self {
        Self::new()
    }
}

/// ETW enable callback invoked by the kernel when a trace controller
/// enables or disables this provider.
///
/// # Safety
///
/// Must only be passed to `EtwRegister` as the enable callback.
/// `callback_context` must point to a valid `ProviderState`.
pub unsafe extern "system" fn enable_callback(
    _source_id: *const GUID,
    control_code: u32,
    level: u8,
    match_any_keyword: u64,
    _match_all_keyword: u64,
    _filter_data: *const core::ffi::c_void,
    callback_context: *mut core::ffi::c_void,
) {
    if callback_context.is_null() {
        return;
    }
    let state = unsafe { &*(callback_context as *const ProviderState) };

    const DISABLE: u32 = 0;
    const ENABLE: u32 = 1;

    match control_code {
        DISABLE => {
            state.enabled_level.store(0, Ordering::Relaxed);
            state.enabled_keywords.store(0, Ordering::Relaxed);
        }
        ENABLE => {
            state.enabled_level.store(level, Ordering::Relaxed);
            state
                .enabled_keywords
                .store(match_any_keyword, Ordering::Relaxed);
        }
        _ => {}
    }
}

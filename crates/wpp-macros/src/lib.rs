// Copyright (c) Microsoft Corporation
// License: MIT OR Apache-2.0

//! Proc macros for WPP software tracing.
//! Generates user-mode APIs unless the `kernel_mode` feature is enabled.

mod control_guids;
mod field;
mod trace;

use proc_macro::TokenStream;

/// Declare WPP trace providers with control GUIDs and keywords.
///
/// # Example
///
/// ```ignore
/// wpp_control_guids!(
///     MyProvider "84bdb2e9-829e-41b3-b891-02f454bc2bd7" {
///         General,
///         Io,
///         Config,
///     }
///     OtherProvider "34746ee9-2982-4967-aac1-fece7a3dfc3c" {
///         Network,
///     }
/// );
/// ```
#[proc_macro]
pub fn wpp_control_guids(input: TokenStream) -> TokenStream {
    match control_guids::generate(input.into()) {
        Ok(tokens) => tokens.into(),
        Err(err) => err.to_compile_error().into(),
    }
}

/// Macro for emitting WPP traces
/// 
/// # Example
///
/// ```ignore
/// use wpp::Level::Info;
/// use MyProvider::Keyword::Io;
/// trace!(Info, Io, "Bytes = {}", bytes_copied);
/// ```
#[proc_macro]
pub fn trace(input: TokenStream) -> TokenStream {
    match trace::generate(input.into()) {
        Ok(tokens) => tokens.into(),
        Err(err) => err.to_compile_error().into(),
    }
}

/// Derive WPP list-enum decoding for a fieldless `u8`, `u16`, or `u32` enum.
#[proc_macro_derive(WppField)]
pub fn derive_wpp_field(input: TokenStream) -> TokenStream {
    match field::generate(input.into()) {
        Ok(tokens) => tokens.into(),
        Err(err) => err.to_compile_error().into(),
    }
}

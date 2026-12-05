// Copyright (c) Microsoft Corporation
// License: MIT OR Apache-2.0

//! Implementation of `trace!` proc macro.
//!
//! Parses Rust-style placeholders from the format string, then emits a wppv1
//! `TMF:` annotation into the PDB via `codeview_annotation`.

use proc_macro2::TokenStream;
use quote::{format_ident, quote, quote_spanned};
use syn::{
    Expr, Ident, Lit, LitStr, Result, Token, parse::{ParseStream, Parser}, punctuated::Punctuated,
};

use crate::control_guids::{Guid, parse_control_guid};

struct TraceInput {
    level: Path,
    keyword: Path,
    format_string: String,
    /// Span of the format-string literal — used to recover the source file
    /// and line number for the per-module decode GUID and `#typev` record.
    format_span: proc_macro2::Span,
    args: Vec<Expr>,
}

fn parse_inputs(input: ParseStream) -> Result<TraceInput> {
    let level: Path = parse_trace_arg(input, "expected enum value `wpp::Level`")?;
    let keyword: Path = parse_trace_arg(input, "expected WPP keyword ")?;

    let fmt_lit: LitStr = input.parse()?;
    let format_span = fmt_lit.span();

    let args = if input.peek(Token![,]) {
        input.parse::<Token![,]>()?;
        Punctuated::<Expr, Token![,]>::parse_terminated(input)?
            .into_iter()
            .collect()
    } else if !input.is_empty() {
        return Err(input.error("expected `,` after format string"));
    } else {
        Vec::new()
    };

    Ok(TraceInput {
        level,
        keyword,
        format_string: fmt_lit.value(),
        format_span,
        args,
    })
}


fn parse_trace_arg<T: syn::parse::Parse>(input: ParseStream, message: &str) -> Result<T> {
    let value = input
        .parse()
        .map_err(|err| syn::Error::new(err.span(), message))?;
    input.parse::<Token![,]>()?;
    Ok(value)
}

fn parse_path_tokens(input: ParseStream) -> Result<TokenStream> {
    let mut tokens = TokenStream::new();
    while !input.is_empty() && !input.peek(Token![,]) {
        let tt: proc_macro2::TokenTree = input.parse()?;
        tokens.extend(std::iter::once(tt));
    }
    Ok(tokens)
}

// ─── Code generation ────────────────────────────────────────────────────────

pub fn generate(input: TokenStream) -> Result<TokenStream> {
    let parsed: TraceInput = parse_inputs.parse2(input)?;
    let (module_key, line) = call_site_from_span(parsed.format_span);

    let module_key: &str = &module_key;
    let provider_mod = &parsed.provider_mod;
    let ifr_state = &parsed.ifr_state;
    let provider_name = &parsed.provider_name;
    let guid = &parsed.guid;
    let level_expr = &parsed.level_expr;
    let keyword_ident = &parsed.keyword_ident;
    let format_string = &parsed.format_string;
    let format_span = parsed.format_span;
    let args = &parsed.args;
    let field_count = args.len();
    let module_guid = compute_module_decode_guid(module_key, guid);
    let decode_guid_str = &module_guid.guid_str;
    let (dg1, dg2, dg3) = (module_guid.d1, module_guid.d2, module_guid.d3);
    let dg4_tokens: Vec<TokenStream> = module_guid
        .d4
        .iter()
        .map(|b| {
            let b = *b;
            quote!(#b)
        })
        .collect();
    let format_segments = parse_format(format_string)?;
    let placeholder_count = format_segments.len() - 1;
    if placeholder_count != field_count {
        return Err(syn::Error::new(
            proc_macro2::Span::call_site(),
            format!(
                "format string has {} placeholder(s) but {} argument(s)",
                placeholder_count, field_count
            ),
        ));
    }
    let event_id = compute_event_id(format_string);
    let event_id_lit = event_id;
    let source_file = source_file_name(module_key);
    let annotation_lines =
        build_tmf_annotation_header(provider_name, decode_guid_str, source_file);
    let annotation_strings: Vec<TokenStream> =
        annotation_lines.iter().map(|s| quote!(#s)).collect();
    let flags = if keyword_ident == "__WPP_NO_KEYWORD" {
        String::new()
    } else {
        format!(" FLAGS={}", keyword_ident)
    };
    let typev_name = format_typev_name(module_key, line);
    let typev_prefix = format!(
        "#typev {} {} \"{}",
        typev_name, event_id, format_segments[0]
    );
    let typev_suffix = format!(
        "\" //   LEVEL={}{}",
        level_name_to_wpp(&parsed.level_name),
        flags
    );
    let param_names: Vec<Ident> = (0..field_count)
        .map(|i| format_ident!("__f{}", i))
        .collect();
    let bytes_names: Vec<Ident> = (0..field_count)
        .map(|i| format_ident!("__b{}", i))
        .collect();
    let type_names: Vec<Ident> = (0..field_count)
        .map(|i| format_ident!("__WppT{}", i))
        .collect();
    let annotation_const_names: Vec<Ident> = (0..field_count)
        .map(|i| format_ident!("ARG_{}", i))
        .collect();
    let annotation_prefixes: Vec<String> = args
        .iter()
        .map(annotation_argument_prefix)
        .collect();
    let annotation_suffixes: Vec<String> = (0..field_count)
        .map(|i| format!(" -- {}", 10 + i))
        .collect();
    let mut format_parts = Vec::with_capacity(field_count * 2 + 1);
    let first_format_segment = &format_segments[0];
    format_parts.push(quote!(#first_format_segment));
    for (index, type_name) in type_names.iter().enumerate() {
        let segment = &format_segments[index + 1];
        format_parts.push(quote!(#type_name::FORMAT_SPEC));
        format_parts.push(quote!(#segment));
    }
    format_parts.push(quote!(#typev_suffix));
    let annotation_call = if field_count > 0 {
        quote_spanned! { format_span =>
            {
                // Bind inferred field types into a zero-sized `PhantomData` so 
                // `#[inline(always)]` emits the `S_ANNOTATION` inside the
                // caller's PDB procedure (for accurate `FUNC=`) without allocating
                // per-argument stack slots in debug builds.
                let __wpp_tag = core::marker::PhantomData;
                fn __wpp_bind<#(#type_names),*>(
                    _: &core::marker::PhantomData<(#(#type_names,)*)>,
                    #(_: &#type_names),*
                ) {}
                __wpp_bind(&__wpp_tag, #(&#param_names),*);

                #[inline(always)]
                fn __wpp_emit_annotation<#(#type_names: ::wpp::WppField),*>(
                    _: core::marker::PhantomData<(#(#type_names,)*)>,
                ) -> u16 {
                    struct Args<#(#type_names),*>(
                        ::core::marker::PhantomData<(#(#type_names,)*)>
                    );

                    impl<#(#type_names: ::wpp::WppField),*> Args<#(#type_names),*> {
                        const EVENT_ID: u16 = ::wpp::field::compute_event_id(
                            #format_string,
                            &[#(#type_names::TYPE_NAME),*],
                            &[#(#type_names::FORMAT_SPEC),*], // solution 1
                        );

                        const FORMAT_LINE: ::wpp::field::AnnotationString<512> =
                            ::wpp::field::AnnotationString::event_format_line(
                                #typev_name,
                                Self::EVENT_ID,
                                &[#(#format_parts),*],
                            );

                        #(
                            const #annotation_const_names: ::wpp::field::AnnotationString<150> =
                                ::wpp::field::AnnotationString::concat(
                                    #annotation_prefixes,
                                    #type_names::TYPE_NAME,
                                    #annotation_suffixes,
                                );
                        )*
                    }

                    impl<#(#type_names: ::wpp::WppField),*>
                        ::core::os::windows::CodeViewAnnotationArgs for Args<#(#type_names),*>
                    {
                        const ARGS: &'static [&'static str] = &[
                            #(#annotation_strings),*,
                            Self::FORMAT_LINE.as_str(),
                            "{",
                            #(Self::#annotation_const_names.as_str()),*,
                            "}",
                        ];
                    }

                    ::core::os::windows::codeview_annotation::<Args<#(#type_names),*>>();
                    Args::<#(#type_names),*>::EVENT_ID
                }

                __wpp_emit_annotation(__wpp_tag)
            }
        }
    } else {
        let typev_line = format!("{}{}", typev_prefix, typev_suffix);
        quote_spanned! { format_span =>
            {
                struct Args;

                impl ::core::os::windows::CodeViewAnnotationArgs for Args {
                    const ARGS: &'static [&'static str] = &[
                        #(#annotation_strings),*, #typev_line, "{", "}"
                    ];
                }

                ::core::os::windows::codeview_annotation::<Args>();
            }
        }
    };
    let data_descriptors: Vec<TokenStream> = bytes_names
        .iter()
        .map(|b| {
            quote_spanned! { format_span =>
                ::wpp::etw::EVENT_DATA_DESCRIPTOR {
                    Ptr: #b.as_ptr() as usize,
                    Size: #b.len() as u32,
                    Reserved: 0,
                }
            }
        })
        .collect();
    let ifr_arg_pairs: Vec<TokenStream> = bytes_names
        .iter()
        .map(|b| {
            quote_spanned! { format_span => #b.as_ptr() as *const ::core::ffi::c_void, #b.len(), }
        })
        .collect();
    let decode_guid_const = quote_spanned! { format_span =>
        const __WPP_DECODE_GUID: ::wpp::GUID = ::wpp::GUID {
            data1: #dg1, data2: #dg2, data3: #dg3, data4: [#(#dg4_tokens),*],
        };
    };
    let decode_descriptor = quote_spanned! { format_span =>
        ::wpp::etw::EVENT_DATA_DESCRIPTOR {
            Ptr: &__WPP_DECODE_GUID as *const ::wpp::GUID as usize,
            Size: ::core::mem::size_of::<::wpp::GUID>() as u32,
            Reserved: ::wpp::etw::EVENT_DATA_DESCRIPTOR_TYPE_RESERVED1,
        }
    };
    let total_desc_count = (field_count + 1) as u32;
    let ifr_event_id = if field_count > 0 {
        quote_spanned!(format_span => __wpp_event_id)
    } else {
        quote_spanned!(format_span => #event_id_lit)
    };
    let ifr_trace = if cfg!(feature = "ifr") {
        quote_spanned! { format_span =>
            // IFR: gated by IFR state auto_log_context (always records when IFR is initialized)
            {
                let __wpp_auto_ctx = #ifr_state.auto_log_context();
                if !__wpp_auto_ctx.is_null() {
                    // TODO: I think there should be a runtime trace level check for IFR as well.
                    // Double check TMH implementation
                    let mut __wpp_ifr_guid = __WPP_DECODE_GUID;
                    unsafe {
                        ::wpp::ifr::WppAutoLogTrace(
                            __wpp_auto_ctx,
                            #level_expr,
                            (#provider_mod::#keyword_ident & 0xFFFF_FFFF) as u32,
                            &mut __wpp_ifr_guid as *mut ::wpp::GUID
                                as *mut ::core::ffi::c_void,
                            #ifr_event_id,
                            #(#ifr_arg_pairs)*
                            ::core::ptr::null::<::core::ffi::c_void>(),
                        )
                    };
                }
            }
        }
    } else {
        TokenStream::new()
    };
    let output = if field_count > 0 {
        quote_spanned! { format_span => {
            #decode_guid_const

            // TODO: [P2] When ETW/IFR is disabled, we may want to skip the below work
            #(let #param_names = ::wpp::IntoWppField::into_wpp_field(#args);)*
            let __wpp_event_id = #annotation_call;
            #(let #bytes_names = ::wpp::WppField::as_bytes(&#param_names);)*

            // ETW: gated by is_enabled (real-time trace session active)
            {
                let __wpp_kw_val: u64 = #provider_mod::#keyword_ident;
                if #provider_mod::STATE.is_enabled(#level_expr, __wpp_kw_val) {
                    let __wpp_evt_desc = ::wpp::etw::EVENT_DESCRIPTOR {
                        Id: __wpp_event_id, Version: 0, Channel: 0, Level: #level_expr,
                        Opcode: 0, Task: 0, Keyword: #provider_mod::#keyword_ident,
                    };

                    let __wpp_data = [
                        #decode_descriptor,
                        #(#data_descriptors),*
                    ];

                    unsafe {
                        ::wpp::etw::write(
                            #provider_mod::STATE.reg_handle(),
                            &__wpp_evt_desc,
                            #total_desc_count,
                            __wpp_data.as_ptr(),
                        );
                    }
                }
            }

            #ifr_trace
        }}
    } else {
        quote_spanned! { format_span => {
            #annotation_call
            #decode_guid_const

            // ETW: gated by is_enabled (real-time trace session active)
            {
                let __wpp_kw_val: u64 = #provider_mod::#keyword_ident;
                if #provider_mod::STATE.is_enabled(#level_expr, __wpp_kw_val) {
                    let __wpp_evt_desc = ::wpp::etw::EVENT_DESCRIPTOR {
                        Id: #event_id_lit, Version: 0, Channel: 0, Level: #level_expr,
                        Opcode: 0, Task: 0, Keyword: #provider_mod::#keyword_ident,
                    };

                    // Only the leading decode-GUID descriptor is sent (no fields).
                    let __wpp_data = [
                        #decode_descriptor,
                    ];

                    unsafe {
                        ::wpp::etw::write(
                            #provider_mod::STATE.reg_handle(),
                            &__wpp_evt_desc,
                            1,
                            __wpp_data.as_ptr(),
                        );
                    }
                }
            }

            #ifr_trace
        }}
    };
    Ok(output)
}

fn generate_for_module(parsed: TraceInput, module_key: &str, line: usize) -> Result<TokenStream> {
    let provider_mod = &parsed.provider_mod;
    let ifr_state = &parsed.ifr_state;
    let provider_name = &parsed.provider_name;
    let guid = &parsed.guid;
    let level_expr = &parsed.level_expr;
    let keyword_ident = &parsed.keyword_ident;
    let format_string = &parsed.format_string;
    let format_span = parsed.format_span;
    let args = &parsed.args;
    let field_count = args.len();

    // Option B (per-module decode GUID): derive a stable decode GUID from the
    // source file that this trace call lives in. Every trace statement in the
    // same module (file) hashes to the same GUID, so all of a module's TMF
    // annotations — and the decode GUID stamped on each event at runtime — are
    // keyed under one identity that is distinct from the provider control GUID.
    // This avoids the Option A collision where the control GUID doubled as the
    // trace/decode GUID and interleaved with TMC records. `guid` (the control
    // GUID) is retained only for enablement/registration, not for decoding.
    let module_guid = compute_module_decode_guid(module_key, guid);
    let decode_guid_str = &module_guid.guid_str;
    let (dg1, dg2, dg3) = (module_guid.d1, module_guid.d2, module_guid.d3);
    let dg4_tokens: Vec<TokenStream> = module_guid
        .d4
        .iter()
        .map(|b| {
            let b = *b;
            quote!(#b)
        })
        .collect();

    let format_segments = parse_format(format_string)?;
    let placeholder_count = format_segments.len() - 1;
    if placeholder_count != field_count {
        return Err(syn::Error::new(
            proc_macro2::Span::call_site(),
            format!(
                "format string has {} placeholder(s) but {} argument(s)",
                placeholder_count, field_count
            ),
        ));
    }

    let event_id = compute_event_id(format_string);
    let event_id_lit = event_id;

    let source_file = source_file_name(module_key);
    let annotation_lines =
        build_tmf_annotation_header(provider_name, decode_guid_str, source_file);
    let annotation_strings: Vec<TokenStream> =
        annotation_lines.iter().map(|s| quote!(#s)).collect();

    let flags = if keyword_ident == "__WPP_NO_KEYWORD" {
        String::new()
    } else {
        format!(" FLAGS={}", keyword_ident)
    };
    let typev_name = format_typev_name(module_key, line);
    let typev_prefix = format!(
        "#typev {} {} \"{}",
        typev_name, event_id, format_segments[0]
    );
    let typev_suffix = format!(
        "\" //   LEVEL={}{}",
        level_name_to_wpp(&parsed.level_name),
        flags
    );

    // Serialization plumbing (unchanged): argument capture, `IntoWppField`
    // conversion, and raw-byte extraction for ETW / IFR.
    let param_names: Vec<Ident> = (0..field_count)
        .map(|i| format_ident!("__f{}", i))
        .collect();
    let bytes_names: Vec<Ident> = (0..field_count)
        .map(|i| format_ident!("__b{}", i))
        .collect();
    let type_names: Vec<Ident> = (0..field_count)
        .map(|i| format_ident!("__WppT{}", i))
        .collect();
    let annotation_const_names: Vec<Ident> = (0..field_count)
        .map(|i| format_ident!("ARG_{}", i))
        .collect();
    let annotation_prefixes: Vec<String> = args
        .iter()
        .map(annotation_argument_prefix)
        .collect();
    let annotation_suffixes: Vec<String> = (0..field_count)
        .map(|i| format!(" -- {}", 10 + i))
        .collect();
    let mut format_parts = Vec::with_capacity(field_count * 2 + 1);
    let first_format_segment = &format_segments[0];
    format_parts.push(quote!(#first_format_segment));
    for (index, type_name) in type_names.iter().enumerate() {
        let segment = &format_segments[index + 1];
        format_parts.push(quote!(#type_name::FORMAT_SPEC));
        format_parts.push(quote!(#segment));
    }
    format_parts.push(quote!(#typev_suffix));

    let annotation_call = if field_count > 0 {
        quote_spanned! { format_span =>
            {
                // Bind inferred field types into a zero-sized `PhantomData` so 
                // `#[inline(always)]` emits the `S_ANNOTATION` inside the
                // caller's PDB procedure (for accurate `FUNC=`) without allocating
                // per-argument stack slots in debug builds.
                let __wpp_tag = core::marker::PhantomData;
                fn __wpp_bind<#(#type_names),*>(
                    _: &core::marker::PhantomData<(#(#type_names,)*)>,
                    #(_: &#type_names),*
                ) {}
                __wpp_bind(&__wpp_tag, #(&#param_names),*);

                #[inline(always)]
                fn __wpp_emit_annotation<#(#type_names: ::wpp::WppField),*>(
                    _: core::marker::PhantomData<(#(#type_names,)*)>,
                ) -> u16 {
                    struct Args<#(#type_names),*>(
                        ::core::marker::PhantomData<(#(#type_names,)*)>
                    );

                    impl<#(#type_names: ::wpp::WppField),*> Args<#(#type_names),*> {
                        const EVENT_ID: u16 = ::wpp::field::compute_event_id(
                            #format_string,
                            &[#(#type_names::TYPE_NAME),*],
                            &[#(#type_names::FORMAT_SPEC),*], // solution 1
                        );

                        const FORMAT_LINE: ::wpp::field::AnnotationString<512> =
                            ::wpp::field::AnnotationString::event_format_line(
                                #typev_name,
                                Self::EVENT_ID,
                                &[#(#format_parts),*],
                            );

                        #(
                            const #annotation_const_names: ::wpp::field::AnnotationString<150> =
                                ::wpp::field::AnnotationString::concat(
                                    #annotation_prefixes,
                                    #type_names::TYPE_NAME,
                                    #annotation_suffixes,
                                );
                        )*
                    }

                    impl<#(#type_names: ::wpp::WppField),*>
                        ::core::os::windows::CodeViewAnnotationArgs for Args<#(#type_names),*>
                    {
                        const ARGS: &'static [&'static str] = &[
                            #(#annotation_strings),*,
                            Self::FORMAT_LINE.as_str(),
                            "{",
                            #(Self::#annotation_const_names.as_str()),*,
                            "}",
                        ];
                    }

                    ::core::os::windows::codeview_annotation::<Args<#(#type_names),*>>();
                    Args::<#(#type_names),*>::EVENT_ID
                }

                __wpp_emit_annotation(__wpp_tag)
            }
        }
    } else {
        let typev_line = format!("{}{}", typev_prefix, typev_suffix);
        quote_spanned! { format_span =>
            {
                struct Args;

                impl ::core::os::windows::CodeViewAnnotationArgs for Args {
                    const ARGS: &'static [&'static str] = &[
                        #(#annotation_strings),*, #typev_line, "{", "}"
                    ];
                }

                ::core::os::windows::codeview_annotation::<Args>();
            }
        }
    };

    let data_descriptors: Vec<TokenStream> = bytes_names
        .iter()
        .map(|b| {
            quote_spanned! { format_span =>
                ::wpp::etw::EVENT_DATA_DESCRIPTOR {
                    Ptr: #b.as_ptr() as usize,
                    Size: #b.len() as u32,
                    Reserved: 0,
                }
            }
        })
        .collect();

    // IFR: byte pair arguments for WppAutoLogTrace variadic call
    let ifr_arg_pairs: Vec<TokenStream> = bytes_names
        .iter()
        .map(|b| {
            quote_spanned! { format_span => #b.as_ptr() as *const ::core::ffi::c_void, #b.len(), }
        })
        .collect();

    // Per-module decode GUID: a compile-time constant matching the GUID written
    // into the TMF annotation above. It is sent on every event as the leading
    // `EVENT_DATA_DESCRIPTOR` of type `RESERVED1` (a.k.a. the decode-GUID
    // descriptor), so the kernel stamps `EventHeader.ProviderId` with it and the
    // trace decoder looks up the module's TMF under this same GUID.
    let decode_guid_const = quote_spanned! { format_span =>
        const __WPP_DECODE_GUID: ::wpp::GUID = ::wpp::GUID {
            data1: #dg1, data2: #dg2, data3: #dg3, data4: [#(#dg4_tokens),*],
        };
    };
    // Leading decode-GUID descriptor (Type = EVENT_DATA_DESCRIPTOR_TYPE_RESERVED1).
    let decode_descriptor = quote_spanned! { format_span =>
        ::wpp::etw::EVENT_DATA_DESCRIPTOR {
            Ptr: &__WPP_DECODE_GUID as *const ::wpp::GUID as usize,
            Size: ::core::mem::size_of::<::wpp::GUID>() as u32,
            Reserved: ::wpp::etw::EVENT_DATA_DESCRIPTOR_TYPE_RESERVED1,
        }
    };
    // Total descriptors written = decode-GUID descriptor + one per field.
    let total_desc_count = (field_count + 1) as u32;

    let ifr_event_id = if field_count > 0 {
        quote_spanned!(format_span => __wpp_event_id)
    } else {
        quote_spanned!(format_span => #event_id_lit)
    };
    let ifr_trace = if cfg!(feature = "ifr") {
        quote_spanned! { format_span =>
            // IFR: gated by IFR state auto_log_context (always records when IFR is initialized)
            {
                let __wpp_auto_ctx = #ifr_state.auto_log_context();
                if !__wpp_auto_ctx.is_null() {
                    // TODO: I think there should be a runtime trace level check for IFR as well.
                    // Double check TMH implementation
                    let mut __wpp_ifr_guid = __WPP_DECODE_GUID;
                    unsafe {
                        ::wpp::ifr::WppAutoLogTrace(
                            __wpp_auto_ctx,
                            #level_expr,
                            (#provider_mod::#keyword_ident & 0xFFFF_FFFF) as u32,
                            &mut __wpp_ifr_guid as *mut ::wpp::GUID
                                as *mut ::core::ffi::c_void,
                            #ifr_event_id,
                            #(#ifr_arg_pairs)*
                            ::core::ptr::null::<::core::ffi::c_void>(),
                        )
                    };
                }
            }
        }
    } else {
        TokenStream::new()
    };

    let output = if field_count > 0 {
        quote_spanned! { format_span => {
            #decode_guid_const

            // TODO: [P2] When ETW/IFR is disabled, we may want to skip the below work
            #(let #param_names = ::wpp::IntoWppField::into_wpp_field(#args);)*
            let __wpp_event_id = #annotation_call;
            #(let #bytes_names = ::wpp::WppField::as_bytes(&#param_names);)*

            // ETW: gated by is_enabled (real-time trace session active)
            {
                let __wpp_kw_val: u64 = #provider_mod::#keyword_ident;
                if #provider_mod::STATE.is_enabled(#level_expr, __wpp_kw_val) {
                    let __wpp_evt_desc = ::wpp::etw::EVENT_DESCRIPTOR {
                        Id: __wpp_event_id, Version: 0, Channel: 0, Level: #level_expr,
                        Opcode: 0, Task: 0, Keyword: #provider_mod::#keyword_ident,
                    };

                    let __wpp_data = [
                        #decode_descriptor,
                        #(#data_descriptors),*
                    ];

                    unsafe {
                        ::wpp::etw::write(
                            #provider_mod::STATE.reg_handle(),
                            &__wpp_evt_desc,
                            #total_desc_count,
                            __wpp_data.as_ptr(),
                        );
                    }
                }
            }

            #ifr_trace
        }}
    } else {
        quote_spanned! { format_span => {
            #annotation_call
            #decode_guid_const

            // ETW: gated by is_enabled (real-time trace session active)
            {
                let __wpp_kw_val: u64 = #provider_mod::#keyword_ident;
                if #provider_mod::STATE.is_enabled(#level_expr, __wpp_kw_val) {
                    let __wpp_evt_desc = ::wpp::etw::EVENT_DESCRIPTOR {
                        Id: #event_id_lit, Version: 0, Channel: 0, Level: #level_expr,
                        Opcode: 0, Task: 0, Keyword: #provider_mod::#keyword_ident,
                    };

                    // Only the leading decode-GUID descriptor is sent (no fields).
                    let __wpp_data = [
                        #decode_descriptor,
                    ];

                    unsafe {
                        ::wpp::etw::write(
                            #provider_mod::STATE.reg_handle(),
                            &__wpp_evt_desc,
                            1,
                            __wpp_data.as_ptr(),
                        );
                    }
                }
            }

            #ifr_trace
        }}
    };

    Ok(output)
}

// ─── Helpers ────────────────────────────────────────────────────────────────

fn err(msg: &str) -> syn::Error {
    syn::Error::new(proc_macro2::Span::call_site(), msg.to_string())
}

fn annotation_argument_prefix(arg: &Expr) -> String {
    let mut expression = quote!(#arg).to_string();
    if is_c_string_literal(arg) && expression.starts_with('c') {
        expression.remove(0);
    }

    format!("{expression}, ")
}

fn is_c_string_literal(expr: &Expr) -> bool {
    match expr {
        Expr::Group(group) => is_c_string_literal(&group.expr),
        Expr::Paren(paren) => is_c_string_literal(&paren.expr),
        Expr::Lit(expr_lit) => matches!(expr_lit.lit, Lit::CStr(_)),
        _ => false,
    }
}

/// Parses a Rust-style format string and produces:
///
/// Returns static string segments split at each placeholder. Each placeholder's
/// segment ends with its numbered WPP argument reference (`%10`, `%11`, ...),
/// allowing the type-driven `!spec!` to be inserted between adjacent segments.
///
/// Literal braces are written as `{{` / `}}`, and literal `%` is escaped to
/// `%%` so it survives WPP's printf-style rendering.
fn parse_format(fmt: &str) -> Result<Vec<String>> {
    let mut segments = Vec::new();
    let mut out = String::from("%0");
    let mut arg_num = 10u32;
    let mut chars = fmt.chars().peekable();

    while let Some(c) = chars.next() {
        match c {
            '{' => {
                if chars.peek() == Some(&'{') {
                    chars.next();
                    out.push('{');
                    continue;
                }
                let mut inner = String::new();
                let mut closed = false;
                for c2 in chars.by_ref() {
                    if c2 == '}' {
                        closed = true;
                        break;
                    }
                    inner.push(c2);
                }
                if !closed {
                    return Err(err("unclosed '{' in format string"));
                }
                if !inner.is_empty() {
                    return Err(err(&format!(
                        "unsupported format placeholder '{{{}}}'; use '{{}}'",
                        inner
                    )));
                }
                out.push('%');
                out.push_str(&arg_num.to_string());
                arg_num += 1;
                segments.push(out);
                out = String::new();
            }
            '}' => {
                if chars.peek() == Some(&'}') {
                    chars.next();
                    out.push('}');
                } else {
                    return Err(err("unmatched '}' in format string"));
                }
            }
            '%' => out.push_str("%%"),
            other => out.push(other),
        }
    }

    segments.push(out);
    Ok(segments)
}

/// Builds the ordered list of strings that make up a wppv1 `TMF:` annotation.
///
/// Each returned string becomes one line inside the PDB `S_ANNOTATION` record.
fn build_tmf_annotation_header(provider_name: &str, guid: &str, source_file: &str) -> Vec<String> {
    let mut lines = Vec::new();
    lines.push("TMF:".to_string());
    lines.push(format!(
        "{} {} // SRC={} MJ= MN=",
        guid, provider_name, source_file
    ));

    lines
}

fn level_name_to_wpp(name: &str) -> String {
    match name {
        "CRITICAL" => "TRACE_LEVEL_CRITICAL",
        "ERROR" => "TRACE_LEVEL_ERROR",
        "WARNING" => "TRACE_LEVEL_WARNING",
        "INFO" => "TRACE_LEVEL_INFORMATION",
        "VERBOSE" => "TRACE_LEVEL_VERBOSE",
        other => other,
    }
    .into()
}

fn compute_event_id(fmt: &str) -> u16 {
    ((fnv1a_64(fmt.as_bytes()) % 65534) + 1) as u16
}

fn fnv1a_64(data: &[u8]) -> u64 {
    let mut hash: u64 = 0xCBF29CE484222325;
    for &byte in data {
        hash ^= byte as u64;
        hash = hash.wrapping_mul(0x100000001B3);
    }
    hash
}

/// A per-module decode GUID: its canonical string form plus the raw fields used
/// to emit the matching compile-time `::wpp::GUID` constant.
struct ModuleGuid {
    guid_str: String,
    d1: u32,
    d2: u16,
    d3: u16,
    d4: [u8; 8],
}

/// Derives the module key that seeds a module's decode GUID.
///
/// Option B keys the decode GUID on "module path + module name". In Rust's
/// file-based module system the source file path uniquely identifies a module
/// (e.g. `src/device.rs` ⇔ `crate::device`), so the file the trace call lives
/// in is used as the key. Path separators are normalised so the key is stable
/// regardless of host OS conventions. Every trace statement in the same file
/// yields the same key — and therefore the same module decode GUID.
fn call_site_from_span(span: proc_macro2::Span) -> (String, usize) {
    // `Span::unwrap()` yields the underlying `proc_macro::Span`, whose stable
    // `file()` and `line()` accessors return the source path and 1-based line
    // number. This is only ever called from within real proc-macro expansion
    // (never unit tests), where `unwrap()` is valid.
    let raw = span.unwrap();
    (raw.file().replace('\\', "/"), raw.line())
}

fn source_file_name(module_key: &str) -> &str {
    module_key.rsplit('/').next().unwrap_or(module_key)
}

/// Formats `<file_ext><line>` for the `#typev` record, matching `wppfmt`'s
/// `ProcessFileLineInfo` convention (basename with last `.` replaced by `_`,
/// followed immediately by the 1-based line number).
fn format_typev_name(module_key: &str, line: usize) -> String {
    let file_name = source_file_name(module_key);
    match file_name.rsplit_once('.') {
        Some((stem, ext)) => format!("{stem}_{ext}{line}"),
        None => format!("{file_name}{line}"),
    }
}

/// Computes a deterministic v4-shaped decode GUID from a module key.
///
/// The same key always produces the same GUID, so all trace statements in a
/// module share one decode identity. The 128 bits are filled from two FNV-1a
/// passes; the version (4) and variant (RFC 4122) nibbles are then fixed so the
/// value is a well-formed UUID that the trace decoder accepts.
/// TODO: Accept relative path to module root instead of full file path to ensure 
/// reproducible module keys even when the project moved to a different parent path.
fn compute_module_decode_guid(module_key: &str, provider_guid: &Guid) -> ModuleGuid {
    // Extend the module-only scheme above with the provider control GUID:
    // TracePDB groups TMF records by decode GUID and retains one provider label,
    // so providers in the same module need distinct decode GUIDs. The control
    // GUID now also seeds decoding; hash canonical bytes, not GUID spelling.
    let mut key = Vec::with_capacity(16 + module_key.len());
    key.extend_from_slice(&provider_guid.d1.to_le_bytes());
    key.extend_from_slice(&provider_guid.d2.to_le_bytes());
    key.extend_from_slice(&provider_guid.d3.to_le_bytes());
    key.extend_from_slice(&provider_guid.d4);
    key.extend_from_slice(module_key.as_bytes());
    let hash = fnv1a_64(&key);
    let d1 = (hash & 0xFFFF_FFFF) as u32;
    let d2 = ((hash >> 32) & 0xFFFF) as u16;
    // Top nibble of d3 = version 4.
    let d3 = (((hash >> 48) & 0x0FFF) as u16) | 0x4000;

    let hash2 = fnv1a_64(&hash.to_le_bytes());
    let mut d4 = [0u8; 8];
    d4.copy_from_slice(&hash2.to_le_bytes());
    // Two most-significant bits of d4[0] = RFC 4122 variant (10xx).
    d4[0] = (d4[0] & 0x3F) | 0x80;

    let guid_str = format!(
        "{:08x}-{:04x}-{:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        d1, d2, d3, d4[0], d4[1], d4[2], d4[3], d4[4], d4[5], d4[6], d4[7]
    );

    ModuleGuid {
        guid_str,
        d1,
        d2,
        d3,
        d4,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control_guids::parse_guid;

    const SAMPLE_PROVIDER_GUID: &str = "cb94defb-592a-4509-8f2e-54f204929669";
    const PNP_PROVIDER_GUID: &str = "a1b2c3d4-e5f6-7890-abcd-ef1234567890";

    #[test]
    fn ifr_trace_requires_ifr_feature() {
        for message in [quote! { "no fields" }, quote! { "value {}", 42u32 }] {
            let parsed = syn::parse2(quote! {
                @provider_mod crate::App,
                @ifr_state crate::__wpp_ifr::STATE,
                @provider_name "App",
                @guid "cb94defb-592a-4509-8f2e-54f204929669",
                @level 4,
                @level_name INFO,
                @keyword GENERAL,
                @fmt #message
            })
            .unwrap();
            let output = generate_for_module(parsed, "src/lib.rs", 10).unwrap();
            let _: syn::Expr = syn::parse2(output.clone()).unwrap();
            let output = output.to_string();
            assert_eq!(output.contains("__wpp_ifr"), cfg!(feature = "ifr"));
            assert_eq!(output.contains("WppAutoLogTrace"), cfg!(feature = "ifr"));
            assert!(output.contains(":: wpp :: etw :: write"));
        }
    }

    #[test]
    fn format_typev_name_matches_tracepdb_convention() {
        assert_eq!(format_typev_name("src/main.rs", 84), "main_rs84");
        assert_eq!(format_typev_name("src/foo.bar.rs", 12), "foo.bar_rs12");
        assert_eq!(format_typev_name("src/Makefile", 5), "Makefile5");
    }

    #[test]
    fn typev_annotation_uses_source_file_and_line() {
        let no_args = syn::parse2(quote! {
            @provider_mod crate::App,
            @ifr_state crate::__wpp_ifr::STATE,
            @provider_name "App",
            @guid "cb94defb-592a-4509-8f2e-54f204929669",
            @level 4,
            @level_name INFO,
            @keyword GENERAL,
            @fmt "no fields"
        })
        .unwrap();
        let no_args_out = generate_for_module(no_args, "src/device.rs", 42)
            .unwrap()
            .to_string();
        assert!(no_args_out.contains("App // SRC=device.rs MJ= MN="));
        assert!(!no_args_out.contains("SRC=App.rs"));
        assert!(no_args_out.contains("#typev device_rs42 "));
        assert!(!no_args_out.contains("#typev App_"));

        let with_args = syn::parse2(quote! {
            @provider_mod crate::App,
            @ifr_state crate::__wpp_ifr::STATE,
            @provider_name "App",
            @guid "cb94defb-592a-4509-8f2e-54f204929669",
            @level 4,
            @level_name INFO,
            @keyword GENERAL,
            @fmt "value {}", 42u32
        })
        .unwrap();
        let with_args_out = generate_for_module(with_args, "src/device.rs", 99)
            .unwrap()
            .to_string();
        assert!(with_args_out.contains("App // SRC=device.rs MJ= MN="));
        assert!(with_args_out.contains("event_format_line (\"device_rs99\""));
        assert!(with_args_out.contains("# [inline (always)] fn __wpp_emit_annotation"));
    }

    #[test]
    fn parse_simple_placeholders() {
        let segments = parse_format("Int: {}, Str: {}").unwrap();
        assert_eq!(segments, ["%0Int: %10", ", Str: %11", ""]);
    }

    #[test]
    fn parse_escaped_braces() {
        let segments = parse_format("{{literal}} {}").unwrap();
        assert_eq!(segments, ["%0{literal} %10", ""]);
    }

    #[test]
    fn parse_no_args() {
        let segments = parse_format("no args here").unwrap();
        assert_eq!(segments, ["%0no args here"]);
    }

    #[test]
    fn parse_rejects_format_modifiers() {
        assert!(parse_format("value {:x}").is_err());
        assert!(parse_format("value {=u32}").is_err());
    }

    #[test]
    fn annotation_prefix_drops_c_string_literal_prefix() {
        let expression: Expr = syn::parse_str("c\"test\"").unwrap();
        assert_eq!(annotation_argument_prefix(&expression), "\"test\", ");
    }

    #[test]
    fn annotation_prefix_detects_wrapped_c_string_literal() {
        let expression: Expr = syn::parse_str("(c\"test\")").unwrap();
        assert!(is_c_string_literal(&expression));
    }

    #[test]
    fn annotation_prefix_preserves_other_expressions() {
        let expression: Expr = syn::parse_str("value").unwrap();
        assert_eq!(annotation_argument_prefix(&expression), "value, ");
    }

    #[test]
    fn event_id_deterministic() {
        assert_eq!(compute_event_id("test"), compute_event_id("test"));
    }

    #[test]
    fn event_id_differs() {
        assert_ne!(compute_event_id("hello"), compute_event_id("world"));
    }

    #[test]
    fn module_decode_guid_deterministic() {
        let provider = parse_guid(SAMPLE_PROVIDER_GUID).unwrap();
        let a = compute_module_decode_guid("src/device.rs", &provider);
        let b = compute_module_decode_guid("src/device.rs", &provider);
        assert_eq!(a.guid_str, b.guid_str);
        let parts = parse_guid(&a.guid_str).unwrap();
        assert_eq!(
            (a.d1, a.d2, a.d3, a.d4),
            (parts.d1, parts.d2, parts.d3, parts.d4)
        );
        assert_ne!(a.guid_str, SAMPLE_PROVIDER_GUID);
    }

    #[test]
    fn module_decode_guid_differs_per_module() {
        let provider = parse_guid(SAMPLE_PROVIDER_GUID).unwrap();
        let a = compute_module_decode_guid("src/device.rs", &provider);
        let b = compute_module_decode_guid("src/queue.rs", &provider);
        assert_ne!(a.guid_str, b.guid_str);
    }

    #[test]
    fn module_decode_guid_differs_per_provider() {
        let sample = parse_guid(SAMPLE_PROVIDER_GUID).unwrap();
        let pnp = parse_guid(PNP_PROVIDER_GUID).unwrap();
        let a = compute_module_decode_guid("src/lib.rs", &sample);
        let b = compute_module_decode_guid("src/lib.rs", &pnp);
        assert_ne!(a.guid_str, b.guid_str);
    }

    #[test]
    fn module_decode_guid_ignores_provider_guid_case() {
        let lower = parse_guid(SAMPLE_PROVIDER_GUID).unwrap();
        let upper = parse_guid(&SAMPLE_PROVIDER_GUID.to_ascii_uppercase()).unwrap();
        let a = compute_module_decode_guid("src/lib.rs", &lower);
        let b = compute_module_decode_guid("src/lib.rs", &upper);
        assert_eq!(a.guid_str, b.guid_str);
    }

    #[test]
    fn parse_rejects_invalid_provider_guid() {
        let result = syn::parse_str::<TraceInput>(
            r#"@provider_mod crate::SampleDriver,
               @ifr_state crate::__wpp_ifr::STATE,
               @provider_name "SampleDriver",
               @guid "invalid",
               @level 4,
               @level_name INFO,
               @keyword GENERAL,
               @fmt "test""#,
        );
        let error = result.err().expect("invalid provider GUID should be rejected");
        assert!(error.to_string().contains("invalid provider GUID"));
    }

    #[test]
    fn module_decode_guid_is_v4_variant() {
        let provider = parse_guid(SAMPLE_PROVIDER_GUID).unwrap();
        let g = compute_module_decode_guid("src/lib.rs", &provider);
        // Version nibble (top of d3) must be 4.
        assert_eq!(g.d3 & 0xF000, 0x4000);
        // Variant (top two bits of d4[0]) must be 0b10.
        assert_eq!(g.d4[0] & 0xC0, 0x80);
    }
}

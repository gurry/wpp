// Copyright (c) Microsoft Corporation
// License: MIT OR Apache-2.0

//! Implementation of `trace!` proc macro.
//!
//! Parses Rust-style placeholders from the format string, then emits a WPP
//! `TMF:` annotation into the PDB via `codeview_annotation`.

use std::path::{Path as FilePath, PathBuf};

use proc_macro2::TokenStream;
use quote::{format_ident, quote, quote_spanned};
use syn::{
    Expr,
    Lit,
    LitStr,
    Path,
    Result,
    Token,
    parse::{Parse, ParseStream, Parser},
    punctuated::Punctuated,
    spanned::Spanned,
};

pub fn generate(input: TokenStream) -> Result<TokenStream> {
    let (file_path, line) = get_location(proc_macro2::Span::call_site());
    generate_for_location(input, &file_path, line)
}

fn generate_for_location(
    input: TokenStream,
    file_path: &FilePath,
    line: usize,
) -> Result<TokenStream> {
    let (level, keyword, fmt_string, args) = parse_macro_args.parse2(input)?;

    let field_count = args.len();

    let (format_segments, placeholder_count) = parse_format(&fmt_string)?;
    if placeholder_count != field_count {
        return Err(syn::Error::new(
            fmt_string.span(),
            format!(
                "format string has {} placeholder(s) but {} argument(s)",
                placeholder_count, field_count
            ),
        ));
    }

    let source_file_name = file_path
        .file_name()
        .ok_or(syn::Error::new(
            proc_macro2::Span::call_site(),
            "Failed to get source file name",
        ))?
        .to_str()
        .ok_or(syn::Error::new(
            proc_macro2::Span::call_site(),
            "Failed to convert source file name to string",
        ))?;

    let typev_name = format_typev_name(file_path, line).ok_or(syn::Error::new(
        proc_macro2::Span::call_site(),
        "Failed to format typev name",
    ))?;

    let param_names: Vec<_> = (0..field_count)
        .map(|i| format_ident!("__f{}", i))
        .collect();
    let bytes_names: Vec<_> = (0..field_count)
        .map(|i| format_ident!("__b{}", i))
        .collect();
    let type_names: Vec<_> = (0..field_count)
        .map(|i| format_ident!("__WppT{}", i))
        .collect();
    let annotation_const_names: Vec<_> = (0..field_count)
        .map(|i| format_ident!("ARG_{}", i))
        .collect();
    let annotation_prefixes = args.iter().map(annotation_argument_prefix);
    let annotation_suffixes = (0..field_count).map(|i| format!(" -- {}", 10 + i));

    let mut format_parts = Vec::with_capacity(format_segments.len() + placeholder_count);
    for (segment, type_name) in format_segments.iter().zip(&type_names) {
        format_parts.push(quote!(#segment));
        format_parts.push(quote!(#type_name::FORMAT_SPEC));
    }

    if let Some(trailing_segment) = format_segments.get(placeholder_count) {
        format_parts.push(quote!(#trailing_segment));
    }

    let data_descriptors = bytes_names.iter().map(|b| {
        quote! {
            ::wpp::etw::EVENT_DATA_DESCRIPTOR {
                Ptr: #b.as_ptr() as usize,
                Size: #b.len() as u32,
                Reserved: 0,
            }
        }
    });

    let ifr_arg_pairs = bytes_names.iter().map(|b| {
        quote! { #b.as_ptr() as *const ::core::ffi::c_void, #b.len(), }
    });

    let decode_descriptor = quote! {
        ::wpp::etw::EVENT_DATA_DESCRIPTOR {
            Ptr: &__WPP_DECODE_GUID as *const ::wpp::GUID as usize,
            Size: ::core::mem::size_of::<::wpp::GUID>() as u32,
            Reserved: ::wpp::etw::EVENT_DATA_DESCRIPTOR_TYPE_RESERVED1,
        }
    };

    let total_desc_count = (field_count + 1) as u32;

    let level_binding = quote_spanned! { level.span() =>
        const __WPP_LEVEL: ::wpp::Level = #level;
    };

    let keyword_binding = quote_spanned! { keyword.span() =>
        const _: () = ::wpp::assert_keyword(&#keyword);
        const __WPP_KEYWORD: ::wpp::KeywordInfo = #keyword.info();
    };

    let ifr_trace = if cfg!(feature = "ifr") {
        quote! {
            // IFR: gated by IFR state auto_log_context (always records when IFR is initialized)
            {
                let __wpp_auto_ctx = __WPP_KEYWORD.ifr_state.auto_log_context();
                if !__wpp_auto_ctx.is_null() {
                    // TODO: I think there should be a runtime trace level check for IFR as well.
                    // Double check TMH implementation
                    let mut __wpp_ifr_guid = __WPP_DECODE_GUID;
                    unsafe {
                        ::wpp::ifr::WppAutoLogTrace(
                            __wpp_auto_ctx,
                            __WPP_LEVEL_U8,
                            __WPP_KEYWORD_BITMASK as u32,
                            &mut __wpp_ifr_guid as *mut ::wpp::GUID
                                as *mut ::core::ffi::c_void,
                            __wpp_event_id,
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

    let output = quote! {{
        #level_binding
        #keyword_binding

        const __WPP_LEVEL_U8: u8 = ::wpp::Level::as_u8(__WPP_LEVEL);
        const __WPP_LEVEL_NAME: &str = ::wpp::Level::as_trace_level_str(__WPP_LEVEL);
        const __WPP_KEYWORD_BITMASK: u64 = 1u64 << __WPP_KEYWORD.bit_pos;

        const __WPP_DECODE_GUID: ::wpp::GUID = ::wpp::field::compute_decode_guid(
            // Module path is preferred to source file path because
            // it is independent of the project's file system location
            ::core::module_path!(),
            &__WPP_KEYWORD.control_guid,
        );

        const __WPP_HEADER_LINE: ::wpp::field::AnnotationString<256> =
        ::wpp::field::AnnotationString::tmf_header_line(
            &__WPP_DECODE_GUID,
            __WPP_KEYWORD.provider_name,
            #source_file_name,
        );

        // TODO: [P2] When ETW/IFR is disabled, we may want to skip the below work
        #(let #param_names = ::wpp::IntoWppField::into_wpp_field(#args);)*

        let __wpp_event_id = {
            let __wpp_phantom_data = ::core::marker::PhantomData;
            #[allow(clippy::too_many_arguments)]
            fn __wpp_infer_arg_types<#(#type_names),*>(
                _: &::core::marker::PhantomData<(#(#type_names,)*)>,
                #(_: &#type_names),*
            ) {}
            __wpp_infer_arg_types(&__wpp_phantom_data, #(&#param_names),*);

            // This function is always inlined so that the annotation
            // appears in the caller. But inlining causes additional
            // stack allocation for args. That's why we infer arg types
            // above with __wpp_infer_arg_types (which does not have to
            // be inlined) and then pass them here as zero-sized `PhantomData`.
            #[inline(always)]
            fn __wpp_emit_annotation<#(#type_names: ::wpp::WppField),*>(
                _: ::core::marker::PhantomData<(#(#type_names,)*)>,
            ) -> u16 {
                struct Args<#(#type_names),*>(
                    ::core::marker::PhantomData<(#(#type_names,)*)>
                );

                impl<#(#type_names: ::wpp::WppField),*> Args<#(#type_names),*> {
                    const EVENT_ID: u16 = ::wpp::field::compute_event_id(
                        #fmt_string,
                        &[#(#type_names::TYPE_NAME),*],
                        &[#(#type_names::FORMAT_SPEC),*],
                    );

                    const FORMAT_LINE: ::wpp::field::AnnotationString<512> =
                        ::wpp::field::AnnotationString::event_format_line(
                            #typev_name,
                            Self::EVENT_ID,
                             &[
                                #(#format_parts,)*
                                "\" //   LEVEL=",
                                __WPP_LEVEL_NAME,
                                " FLAGS=",
                                __WPP_KEYWORD.name,
                            ],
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
                         "TMF:",
                        __WPP_HEADER_LINE.as_str(),
                        Self::FORMAT_LINE.as_str(),
                        "{",
                        #(Self::#annotation_const_names.as_str(),)*
                        "}",
                    ];
                }

                ::core::os::windows::codeview_annotation::<Args<#(#type_names),*>>();
                Args::<#(#type_names),*>::EVENT_ID
            }

            __wpp_emit_annotation(__wpp_phantom_data)
        };

        #(let #bytes_names = ::wpp::WppField::as_bytes(&#param_names);)*

        // ETW: gated by is_enabled (real-time trace session active)
        {
            if __WPP_KEYWORD.etw_state.is_enabled(__WPP_LEVEL_U8, __WPP_KEYWORD_BITMASK) {
                let __wpp_evt_desc = ::wpp::etw::EVENT_DESCRIPTOR {
                    Id: __wpp_event_id, Version: 0, Channel: 0, Level: __WPP_LEVEL_U8,
                    Opcode: 0, Task: 0, Keyword: __WPP_KEYWORD_BITMASK,
                };

                let __wpp_data = [
                    #decode_descriptor,
                    #(#data_descriptors),*
                ];

                unsafe {
                    ::wpp::etw::write(
                        __WPP_KEYWORD.etw_state.reg_handle(),
                        &__wpp_evt_desc,
                        #total_desc_count,
                        __wpp_data.as_ptr(),
                    );
                }
            }
        }

        #ifr_trace
    }};

    Ok(output)
}

fn parse_macro_args(input: ParseStream) -> Result<(Path, Path, LitStr, Vec<Expr>)> {
    let level: Path = parse_macro_arg(input, "expected enum `wpp::Level`")?;
    let keyword: Path = parse_macro_arg(input, "expected WPP keyword")?;

    let fmt_string: LitStr = input.parse()?;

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

    Ok((level, keyword, fmt_string, args))
}

fn parse_macro_arg<T: Parse>(input: ParseStream, message: &str) -> Result<T> {
    let arg = input
        .parse()
        .map_err(|err| syn::Error::new(err.span(), message))?;

    input.parse::<Token![,]>()?;

    Ok(arg)
}

fn err_span(msg: &str, span: proc_macro2::Span) -> syn::Error {
    syn::Error::new(span, msg.to_string())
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

/// Parses a Rust-style format string and returns the parsed segments and
/// the number of placeholders found.
///
/// The placeholder count is equal to the number of parsed segments when the
/// input string ends in a placeholder (e.g. `"data: {}"`). Otherwise
/// it is one less than the number of parsed segments (e.g. `"data: {} text"`).
///
/// `{{` and `}}` are parsed as literal braces. Occurrences of `%` are escaped
/// to `%%`. Non-empty placeholders (e.g. `{name}`) and unmatched braces are
/// not allowed.
fn parse_format(fmt_string_token: &LitStr) -> Result<(Vec<String>, usize)> {
    let fmt_string = fmt_string_token.value();

    let mut segments = Vec::new();
    let mut out = String::from("%0");
    let mut placeholder_count = 0usize;
    let mut chars = fmt_string.chars().peekable();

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
                    return Err(err_span(
                        "unclosed '{' in format string",
                        fmt_string_token.span(),
                    ));
                }

                if !inner.is_empty() {
                    return Err(err_span(
                        &format!("unsupported format placeholder '{{{}}}'; use '{{}}'", inner),
                        fmt_string_token.span(),
                    ));
                }

                // Push the `%N` token for each placeholder.
                // `N` counts up starting from 10
                out.push('%');
                out.push_str(&(placeholder_count + 10).to_string());

                placeholder_count += 1;

                segments.push(out);

                out = String::new();
            }
            '}' => {
                if chars.peek() == Some(&'}') {
                    chars.next();
                    out.push('}');
                } else {
                    return Err(err_span(
                        "unmatched '}' in format string",
                        fmt_string_token.span(),
                    ));
                }
            }

            '%' => out.push_str("%%"),
            other => out.push(other),
        }
    }

    if !out.is_empty() {
        segments.push(out);
    }

    Ok((segments, placeholder_count))
}

/// Gets a span's file path and line number
fn get_location(span: proc_macro2::Span) -> (PathBuf, usize) {
    // `Span::unwrap()` yields the underlying `proc_macro::Span`, whose stable
    // `file()` and `line()` accessors return the source path and 1-based line
    // number. This is only ever called from within real proc-macro expansion
    // (never unit tests), where `unwrap()` is valid.
    let raw = span.unwrap();
    (PathBuf::from(raw.file().replace('\\', "/")), raw.line())
}

/// Formats `<file_ext><line>` for the `#typev` record, matching `wppfmt`'s
/// `ProcessFileLineInfo` convention (basename with last `.` replaced by `_`,
/// followed immediately by the 1-based line number).
fn format_typev_name(file_path: &std::path::Path, line: usize) -> Option<String> {
    let file_name = file_path.file_name()?.to_str()?;
    Some(match file_name.rsplit_once('.') {
        Some((stem, ext)) => format!("{stem}_{ext}{line}"),
        None => format!("{file_name}{line}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_typev_name_matches_tracepdb_convention() {
        assert_eq!(
            format_typev_name(std::path::Path::new("src/main.rs"), 84).unwrap(),
            "main_rs84"
        );
        assert_eq!(
            format_typev_name(std::path::Path::new("src/foo.bar.rs"), 12).unwrap(),
            "foo.bar_rs12"
        );
        assert_eq!(
            format_typev_name(std::path::Path::new("src/Makefile"), 5).unwrap(),
            "Makefile5"
        );
    }

    #[test]
    fn generate_for_location_returns_correct_output() {
        let input = quote! { Level::Info, App::Keyword::General, " u32_val: {}, str_val: {}", 42u32, "hello" };

        let output = generate_for_location(input, FilePath::new("src/device.rs"), 105)
            .unwrap()
            .to_string();

        let expected_ifr = if cfg!(feature = "ifr") {
            quote! {
                {
                    let __wpp_auto_ctx = __WPP_KEYWORD.ifr_state.auto_log_context();
                    if !__wpp_auto_ctx.is_null() {
                        let mut __wpp_ifr_guid = __WPP_DECODE_GUID;
                        unsafe {
                            ::wpp::ifr::WppAutoLogTrace(
                                __wpp_auto_ctx,
                                __WPP_LEVEL_U8,
                                __WPP_KEYWORD_BITMASK as u32,
                                &mut __wpp_ifr_guid as *mut ::wpp::GUID
                                    as *mut ::core::ffi::c_void,
                                __wpp_event_id,
                                __b0.as_ptr() as *const ::core::ffi::c_void,
                                __b0.len(),
                                __b1.as_ptr() as *const ::core::ffi::c_void,
                                __b1.len(),
                                ::core::ptr::null::<::core::ffi::c_void>(),
                            )
                        };
                    }
                }
            }
        } else {
            TokenStream::new()
        };

        let expected = quote! {
            {
                const __WPP_LEVEL: ::wpp::Level = Level::Info;
                const _: () = ::wpp::assert_keyword(&App::Keyword::General);
                const __WPP_KEYWORD: ::wpp::KeywordInfo = App::Keyword::General.info();
                const __WPP_LEVEL_U8: u8 = ::wpp::Level::as_u8(__WPP_LEVEL);
                const __WPP_LEVEL_NAME: &str = ::wpp::Level::as_trace_level_str(__WPP_LEVEL);
                const __WPP_KEYWORD_BITMASK: u64 = 1u64 << __WPP_KEYWORD.bit_pos;
                const __WPP_DECODE_GUID: ::wpp::GUID = ::wpp::field::compute_decode_guid(
                    ::core::module_path!(),
                    &__WPP_KEYWORD.control_guid,
                );
                const __WPP_HEADER_LINE: ::wpp::field::AnnotationString<256> = ::wpp::field::AnnotationString::tmf_header_line(
                    &__WPP_DECODE_GUID,
                    __WPP_KEYWORD.provider_name,
                    "device.rs",
                );
                let __f0 = ::wpp::IntoWppField::into_wpp_field(42u32);
                let __f1 = ::wpp::IntoWppField::into_wpp_field("hello");
                let __wpp_event_id = {
                    let __wpp_phantom_data = ::core::marker::PhantomData;
                    #[allow(clippy::too_many_arguments)]
                    fn __wpp_infer_arg_types<__WppT0, __WppT1>(
                        _: &::core::marker::PhantomData<(__WppT0, __WppT1,)>,
                        _: &__WppT0,
                        _: &__WppT1
                    ) {}
                    __wpp_infer_arg_types(&__wpp_phantom_data, &__f0, &__f1);
                    #[inline(always)]
                    fn __wpp_emit_annotation<__WppT0: ::wpp::WppField, __WppT1: ::wpp::WppField>(
                        _: ::core::marker::PhantomData<(__WppT0, __WppT1,)>,
                    ) -> u16 {
                        struct Args<__WppT0, __WppT1>(
                            ::core::marker::PhantomData<(__WppT0, __WppT1,)>
                        );
                        impl<
                            __WppT0: ::wpp::WppField,
                            __WppT1: ::wpp::WppField
                        > Args<__WppT0, __WppT1> {
                            const EVENT_ID: u16 = ::wpp::field::compute_event_id(
                                " u32_val: {}, str_val: {}",
                                &[__WppT0::TYPE_NAME, __WppT1::TYPE_NAME],
                                &[__WppT0::FORMAT_SPEC, __WppT1::FORMAT_SPEC],
                            );
                            const FORMAT_LINE: ::wpp::field::AnnotationString<512> = ::wpp::field::AnnotationString::event_format_line(
                                "device_rs105",
                                Self::EVENT_ID,
                                &[
                                    "%0 u32_val: %10",
                                    __WppT0::FORMAT_SPEC,
                                    ", str_val: %11",
                                    __WppT1::FORMAT_SPEC,
                                    "\" //   LEVEL=",
                                    __WPP_LEVEL_NAME,
                                    " FLAGS=",
                                    __WPP_KEYWORD.name,
                                ],
                            );
                            const ARG_0: ::wpp::field::AnnotationString<150> = ::wpp::field::AnnotationString::concat(
                                "42u32, ",
                                __WppT0::TYPE_NAME,
                                " -- 10",
                            );
                            const ARG_1: ::wpp::field::AnnotationString<150> = ::wpp::field::AnnotationString::concat(
                                "\"hello\", ",
                                __WppT1::TYPE_NAME,
                                " -- 11",
                            );
                        }
                        impl<
                            __WppT0: ::wpp::WppField,
                            __WppT1: ::wpp::WppField
                        > ::core::os::windows::CodeViewAnnotationArgs
                        for Args<__WppT0, __WppT1> {
                            const ARGS: &'static [&'static str] = &[
                                "TMF:",
                                __WPP_HEADER_LINE.as_str(),
                                Self::FORMAT_LINE.as_str(),
                                "{",
                                Self::ARG_0.as_str(),
                                Self::ARG_1.as_str(),
                                "}",
                            ];
                        }
                        ::core::os::windows::codeview_annotation::<Args<__WppT0, __WppT1>>();
                        Args::<__WppT0, __WppT1>::EVENT_ID
                    }
                    __wpp_emit_annotation(__wpp_phantom_data)
                };
                let __b0 = ::wpp::WppField::as_bytes(&__f0);
                let __b1 = ::wpp::WppField::as_bytes(&__f1);
                {
                    if __WPP_KEYWORD.etw_state.is_enabled(__WPP_LEVEL_U8, __WPP_KEYWORD_BITMASK) {
                        let __wpp_evt_desc = ::wpp::etw::EVENT_DESCRIPTOR {
                            Id: __wpp_event_id,
                            Version: 0,
                            Channel: 0,
                            Level: __WPP_LEVEL_U8,
                            Opcode: 0,
                            Task: 0,
                            Keyword: __WPP_KEYWORD_BITMASK,
                        };
                        let __wpp_data = [
                            ::wpp::etw::EVENT_DATA_DESCRIPTOR {
                                Ptr: &__WPP_DECODE_GUID as *const ::wpp::GUID as usize,
                                Size: ::core::mem::size_of::<::wpp::GUID>() as u32,
                                Reserved: ::wpp::etw::EVENT_DATA_DESCRIPTOR_TYPE_RESERVED1,
                            },
                            ::wpp::etw::EVENT_DATA_DESCRIPTOR {
                                Ptr: __b0.as_ptr() as usize,
                                Size: __b0.len() as u32,
                                Reserved: 0,
                            },
                            ::wpp::etw::EVENT_DATA_DESCRIPTOR {
                                Ptr: __b1.as_ptr() as usize,
                                Size: __b1.len() as u32,
                                Reserved: 0,
                            }
                        ];
                        unsafe {
                            ::wpp::etw::write(
                                __WPP_KEYWORD.etw_state.reg_handle(),
                                &__wpp_evt_desc,
                                3u32,
                                __wpp_data.as_ptr(),
                            );
                        }
                    }
                }
                #expected_ifr
            }
        }
        .to_string();

        assert_eq!(output, expected);
    }

    fn lit_str(value: &str) -> LitStr {
        LitStr::new(value, proc_macro2::Span::call_site())
    }

    #[test]
    fn parse_simple_placeholders() {
        let (segments, placeholder_count) = parse_format(&lit_str("Int: {}, Str: {}")).unwrap();

        assert_eq!(segments, ["%0Int: %10", ", Str: %11"]);
        assert_eq!(placeholder_count, 2);
    }

    #[test]
    fn parse_trailing_literal() {
        let (segments, placeholder_count) =
            parse_format(&lit_str("Int: {}, Str: {}. Finished")).unwrap();

        assert_eq!(segments, ["%0Int: %10", ", Str: %11", ". Finished"]);
        assert_eq!(placeholder_count, 2);
    }

    #[test]
    fn parse_escaped_braces() {
        let (segments, placeholder_count) = parse_format(&lit_str("{{literal}} {}")).unwrap();

        assert_eq!(segments, ["%0{literal} %10"]);
        assert_eq!(placeholder_count, 1);
    }

    #[test]
    fn parse_escaped_percent() {
        let (segments, placeholder_count) = parse_format(&lit_str("IO % done: {}%")).unwrap();

        assert_eq!(segments, ["%0IO %% done: %10", "%%"]);
        assert_eq!(placeholder_count, 1);
    }

    #[test]
    fn parse_no_args() {
        let (segments, placeholder_count) = parse_format(&lit_str("no args here")).unwrap();

        assert_eq!(segments, ["%0no args here"]);
        assert_eq!(placeholder_count, 0);
    }

    #[test]
    fn parse_empty_format_string() {
        let (segments, placeholder_count) = parse_format(&lit_str("")).unwrap();

        assert_eq!(segments, ["%0"]);
        assert_eq!(placeholder_count, 0);
    }

    #[test]
    fn parse_rejects_format_modifiers() {
        assert!(parse_format(&lit_str("value {:x}")).is_err());
        assert!(parse_format(&lit_str("value {=u32}")).is_err());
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

    fn assert_path_eq(actual: &Path, expected: &str) {
        let expected: Path = syn::parse_str(expected).unwrap();
        assert_eq!(quote!(#actual).to_string(), quote!(#expected).to_string());
    }

    #[test]
    fn parse_macro_args_parses_valid_input_correctly() {
        let (level, keyword, fmt, args) = parse_macro_args
            .parse2(quote! { Level::Info, App::Keyword::General, "x={}", 42u32 })
            .unwrap();

        assert_path_eq(&level, "Level::Info");
        assert_path_eq(&keyword, "App::Keyword::General");
        assert_eq!(fmt.value(), "x={}");
        assert_eq!(args.len(), 1);
    }

    #[test]
    fn parse_macro_args_allows_optional_trailing_comma() {
        let (level, keyword, fmt, args) = parse_macro_args
            .parse2(quote! { Level::Info, App::Keyword::General, "Hello", })
            .unwrap();

        assert_path_eq(&level, "Level::Info");
        assert_path_eq(&keyword, "App::Keyword::General");
        assert_eq!(fmt.value(), "Hello");
        assert!(args.is_empty());

        let (level, keyword, fmt, args) = parse_macro_args
            .parse2(quote! { Level::Info, App::Keyword::General, "x={}", 42u32, })
            .unwrap();

        assert_path_eq(&level, "Level::Info");
        assert_path_eq(&keyword, "App::Keyword::General");
        assert_eq!(fmt.value(), "x={}");
        assert_eq!(args.len(), 1);
    }

    #[test]
    fn parse_macro_args_rejects_keywordless_call() {
        let error = parse_macro_args
            .parse2(quote! { Level::Info, "missing keyword" })
            .err()
            .unwrap();

        assert!(error.to_string().contains("expected WPP keyword"));
    }

    #[test]
    fn parse_macro_args_rejects_non_path_level() {
        let error = parse_macro_args
            .parse2(quote! { 1 + 2, App::Keyword::General, "Hello" })
            .err()
            .unwrap();

        assert!(error.to_string().contains("expected enum `wpp::Level`"));
    }

    #[test]
    fn generate_for_location_rejects_placeholder_count_mismatch() {
        let error = generate_for_location(
            quote! { Level::Info, App::Keyword::General, "a={}, b={}", 1u32 },
            FilePath::new("src/device.rs"),
            10,
        )
        .unwrap_err();

        assert!(
            error
                .to_string()
                .contains("format string has 2 placeholder(s) but 1 argument(s)")
        );
    }
}

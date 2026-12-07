// Copyright (c) Microsoft Corporation
// License: MIT OR Apache-2.0

//! Implementation of `wpp_control_guids!` proc macro.

use std::{collections::HashSet, hash::Hash};

use proc_macro2::TokenStream;
use quote::quote;
use syn::{
    Ident, LitStr, Result, Token, braced, parse::{ParseStream, Parser}, punctuated::Punctuated,
};

struct Provider {
    name: ProviderName,
    control_guid: ControlGuid,
    keywords: Vec<Keyword>,
}

struct ProviderName {
    name_str: String,
    token: Ident,
}

struct ControlGuid {
    guid: Guid,
    token: LitStr,
}

struct Keyword {
    token: Ident,
    bit_pos: u8,
}

#[derive(Hash, Eq, PartialEq)]
struct Guid {
    d1: u32,
    d2: u16,
    d3: u16,
    d4: [u8; 8],
}

impl Guid {
    fn to_canonical_string(&self) -> String {
        let Self { d1, d2, d3, d4 } = self;

        format!(
            "{d1:08x}-{d2:04x}-{d3:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
            d4[0], d4[1],
            d4[2], d4[3], d4[4], d4[5], d4[6], d4[7]
        )
    }
}


fn parse_providers(input: ParseStream) -> Result<Vec<Provider>> {
    let mut providers = Vec::new();

    while !input.is_empty() {
        providers.push(parse_provider(input)?);
    }

    if providers.is_empty() {
        return Err(input.error("expected at least one provider"));
    }

    if let Some(dup_index) = find_duplicate(providers.iter().map(|p| &p.name.name_str)) {
        return Err(syn::Error::new(
            providers[dup_index].name.token.span(),
            "duplicate provider name",
        ));
    };

    if let Some(dup_index) = find_duplicate(providers.iter().map(|p| &p.control_guid.guid)) {
        return Err(syn::Error::new(
            providers[dup_index].control_guid.token.span(),
            "duplicate control GUID",
        ));
    }

    for provider in &providers {
        if let Some(dup_index) = find_duplicate(provider.keywords.iter().map(|kw| &kw.token)) {
            return Err(syn::Error::new(
                provider.keywords[dup_index].token.span(),
                "duplicate keyword",
            ));
        }
    }

    Ok(providers)
}

fn parse_provider(input: ParseStream) -> Result<Provider> {
    let ident: Ident = input.parse()?;
    if ident == "wpp_tracing" || ident == "__wpp_ifr" {
        return Err(syn::Error::new(
            ident.span(),
            "provider name is reserved for WPP lifecycle support",
        ));
    }

    Ok(Provider {
        name: ProviderName {
            name_str: ident.to_string(),
            token: ident,
        },
        control_guid: parse_control_guid(input)?,
        keywords: parse_keywords(input)?,
    })
}

fn parse_keywords(input: ParseStream) -> Result<Vec<Keyword>> {
    let content;
    braced!(content in input);

    if content.is_empty() {
        return Err(content.error("expected at least one keyword"));
    }

    const MAX_KEYWORDS: usize = 32; // TMC records do not accept more than 32 keywords
    Punctuated::<Ident, Token![,]>::parse_terminated(&content)?
        .into_iter()
        .enumerate()
        .map(|(index, ident)| {
            if index >= MAX_KEYWORDS {
                Err(syn::Error::new(
                    ident.span(),
                    format!("more than {} keywords specified", MAX_KEYWORDS),
                ))
            } else {
                Ok(Keyword {
                    token: ident,
                    bit_pos: index as u8,
                })
            }
        })
        .collect()
}

fn parse_control_guid(input: ParseStream) -> Result<ControlGuid> {
    let token: LitStr = input.parse().map_err(|error| {
        syn::Error::new(
            error.span(),
            "expected a quoted GUID, e.g. \"84bdb2e9-829e-41b3-b891-02f454bc2bd7\"",
        )
    })?;

    let guid = parse_guid(&token.value())
        .map_err(|message| syn::Error::new(token.span(), message))?;
    
    Ok(ControlGuid {
        guid,
        token,
    })
}

fn parse_guid(guid_str: &str) -> std::result::Result<Guid, String> {
    let guid_str = guid_str.replace('-', "");

    if guid_str.len() != 32 {
        return Err("GUID must have 32 hex digits".to_string());
    }

    if !guid_str.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("GUID contains non-hex characters".to_string());
    }

    let d1 = u32::from_str_radix(&guid_str[0..8], 16).map_err(|e| e.to_string())?;
    let d2 = u16::from_str_radix(&guid_str[8..12], 16).map_err(|e| e.to_string())?;
    let d3 = u16::from_str_radix(&guid_str[12..16], 16).map_err(|e| e.to_string())?;
    let d4_hi = u16::from_str_radix(&guid_str[16..20], 16).map_err(|e| e.to_string())?;
    let d4_lo = u64::from_str_radix(&guid_str[20..32], 16).map_err(|e| e.to_string())?;

    let mut d4 = [0u8; 8];
    d4[0] = (d4_hi >> 8) as u8;
    d4[1] = d4_hi as u8;
    d4[2] = (d4_lo >> 40) as u8;
    d4[3] = (d4_lo >> 32) as u8;
    d4[4] = (d4_lo >> 24) as u8;
    d4[5] = (d4_lo >> 16) as u8;
    d4[6] = (d4_lo >> 8) as u8;
    d4[7] = d4_lo as u8;

    Ok(Guid { d1, d2, d3, d4 })
}

fn find_duplicate<I>(iter: I) -> Option<usize>
where
    I: IntoIterator,
    I::Item: Eq + Hash,
{
    let iter = iter.into_iter();
    let (lower, _) = iter.size_hint();
    let mut seen = HashSet::with_capacity(lower);

    iter.enumerate()
        .position(|(_, item)| !seen.insert(item))
}

// ─── Code generation ────────────────────────────────────────────────────────

pub fn generate(input: TokenStream) -> Result<TokenStream> {
    let providers = parse_providers.parse2(input)?;

    let mut output = TokenStream::new();

    for provider in &providers {
        output.extend(generate_provider_module(provider));
    }

    output.extend(generate_lifecycle_module(&providers));

    if cfg!(feature = "ifr") {
        output.extend(generate_ifr_module(&providers));
    }

    Ok(output)
}

fn generate_provider_module(p: &Provider) -> TokenStream {
    let provider_name = &p.name.token;
    
    let Guid { d1, d2, d3, d4 } = &p.control_guid.guid;
    let guid_str = p.control_guid.guid.to_canonical_string();

    let keyword_tokens: Vec<_> = p.keywords.iter().map(|kw| &kw.token).collect();
    let keyword_bit_positions = p.keywords.iter().map(|kw| kw.bit_pos as u32);
    let ifr_state_field = cfg!(feature = "ifr").then(|| {
        quote! {
            ifr_state: &super::__wpp_ifr::STATE,
        }
    });

    quote! {
        #[allow(non_snake_case, missing_docs)]
        pub mod #provider_name {
            pub static STATE: ::wpp::ProviderState = ::wpp::ProviderState::new();
            pub const CONTROL_GUID: ::wpp::GUID =
                ::wpp::GUID { data1: #d1, data2: #d2, data3: #d3, data4: [#(#d4),*] };

            #[allow(non_camel_case_types)]
            #[repr(u32)]
            #[derive(Clone, Copy)]
            pub enum Keyword {
                #(
                    #keyword_tokens = #keyword_bit_positions,
                )*
            }

            #[doc(hidden)]
            impl Keyword {
                pub const fn info(self) -> ::wpp::KeywordInfo {
                    ::wpp::KeywordInfo {
                        name: match self {
                            #(Self::#keyword_tokens => ::core::stringify!(#keyword_tokens),)*
                        },
                        bit_pos: self as u32,
                        provider_name: ::core::stringify!(#provider_name),
                        control_guid: CONTROL_GUID,
                        etw_state: &STATE,
                        #ifr_state_field
                    }
                }
            }

            // Needed for the custom diagnostic
            impl ::wpp::Keyword for Keyword {
            }

            /// Initializes this provider: emits PDB annotation and registers
            /// with ETW.
            ///
            /// # Safety
            ///
            /// When the `ifr` feature is enabled, IFR must already have been
            /// initialized through the generated `wpp_tracing` module.
            /// The caller must ensure `clean_up()` is called before the
            /// module containing this provider is unloaded.
            pub unsafe fn init() {
                struct Args;
                impl ::core::os::windows::CodeViewAnnotationArgs for Args {
                    const ARGS: &'static [&'static str] = &[
                        "TMC:", #guid_str, ::core::stringify!(#provider_name),
                        #(::core::stringify!(#keyword_tokens)),*
                    ];
                }
                // Emit this provider's `TMC:` control-GUID annotation (control
                // GUID -> provider name + flag names). It is keyed under the
                // control GUID, which under Option B is distinct from the
                // per-module decode GUIDs that key the TMF records, so TMC and
                // TMF annotations never share a GUID and cannot collide.
                ::core::os::windows::codeview_annotation::<Args>();
                if STATE.init_state.compare_exchange(
                    ::wpp::provider::UNINITIALIZED,
                    ::wpp::provider::INITIALIZING,
                    ::core::sync::atomic::Ordering::Acquire,
                    ::core::sync::atomic::Ordering::Relaxed,
                ).is_err() {
                    return;
                }

                // TODO: [P2] Handle registration error here.
                let (_, handle) = unsafe { ::wpp::etw::register(
                    &CONTROL_GUID,
                    ::core::option::Option::Some(::wpp::provider::enable_callback),
                    &STATE as *const ::wpp::ProviderState as *mut ::core::ffi::c_void,
                ) };
                STATE.reg_handle.store(handle, ::core::sync::atomic::Ordering::Relaxed);
                // ModernWpp (WPPv3): mark this Crimson provider as a WPP
                // trace-message provider so the kernel stamps the WPP header
                // flag and tracks the PDB DebugId for TMF decoding, and opt in
                // to descriptor typing so the per-module decode-GUID descriptor
                // (Option B) is honoured. Best-effort — ignored on kernels
                // without the feature. Enablement stays keyed on this control
                // GUID; each event carries its module's decode GUID separately.
                unsafe { ::wpp::etw::enable_modern_wpp(handle) };
                STATE.init_state.store(
                    ::wpp::provider::INITIALIZED,
                    ::core::sync::atomic::Ordering::Release,
                );
            }

            pub fn clean_up() {
                if STATE.init_state.compare_exchange(
                    ::wpp::provider::INITIALIZED,
                    ::wpp::provider::UNINITIALIZED,
                    ::core::sync::atomic::Ordering::Acquire,
                    ::core::sync::atomic::Ordering::Relaxed,
                ).is_err() {
                    return;
                }
                STATE.enabled_level.store(0, ::core::sync::atomic::Ordering::Relaxed);
                STATE.enabled_keywords.store(0, ::core::sync::atomic::Ordering::Relaxed);
                let handle = STATE.reg_handle.swap(0, ::core::sync::atomic::Ordering::Relaxed);
                if handle != 0 { unsafe { ::wpp::etw::unregister(handle) }; }
            }
        }
    }
}

fn generate_lifecycle_module(providers: &[Provider]) -> TokenStream {
    let init_calls = providers.iter().map(|provider| {
        let name = &provider.name.token;
        quote! { unsafe { super::#name::init(); } }
    });
    let cleanup_calls = providers.iter().rev().map(|provider| {
        let name = &provider.name.token;
        quote! { super::#name::clean_up(); }
    });
    let (ifr_init_driver, ifr_init_app, ifr_cleanup) = if cfg!(feature = "ifr") {
        (
            quote! {
                unsafe { super::__wpp_ifr::init_driver(driver_object, registry_path); }
            },
            quote! {
                unsafe { super::__wpp_ifr::init(); }
            },
            quote! {
                unsafe { super::__wpp_ifr::cleanup(); }
            },
        )
    } else {
        (
            quote! { let _ = (driver_object, registry_path); },
            TokenStream::new(),
            TokenStream::new(),
        )
    };
    let app_init = if !cfg!(feature = "kernel_mode") {
        quote! {
            /// Initializes application tracing and, when enabled, IFR.
            ///
            /// # Safety
            ///
            /// Initialization and cleanup must be externally serialized.
            /// Do not mix application and driver initialization in one active
            /// lifecycle. Call `cleanup` before unloading the tracing code.
            pub unsafe fn init() {
                #ifr_init_app
                unsafe { init_providers(); }
            }
        }
    } else {
        TokenStream::new()
    };

    quote! {
        /// Lifecycle operations for all providers declared by `wpp_control_guids!`.
        pub mod wpp_tracing {
            /// Initializes driver tracing and, when enabled, IFR.
            ///
            /// # Safety
            ///
            /// `driver_object` must be a non-null, valid native driver-object
            /// pointer for the selected mode and remain valid until cleanup.
            /// `registry_path` must be a non-null pointer to a valid native
            /// `UNICODE_STRING` descriptor, with its buffer valid throughout
            /// initialization. Pass native pointers, not framework wrapper
            /// addresses. Initialization and cleanup must be externally
            /// serialized; do not change context during an active lifecycle.
            /// Call `cleanup` before unloading the tracing code.
            pub unsafe fn init_driver(
                driver_object: *mut ::core::ffi::c_void,
                registry_path: *const ::core::ffi::c_void,
            ) {
                #ifr_init_driver
                unsafe { init_providers(); }
            }

            #app_init

            unsafe fn init_providers() {
                #(#init_calls)*
            }

            /// Cleans up all providers in reverse order, then IFR when enabled.
            ///
            /// # Safety
            ///
            /// All tracing callers must have stopped, and no initialization or
            /// other cleanup may run concurrently. The driver object supplied
            /// at initialization must still be valid.
            pub unsafe fn cleanup() {
                #(#cleanup_calls)*
                #ifr_cleanup
            }
        }
    }
}

/// Generates the `__wpp_ifr` module containing all IFR infrastructure:
///
/// - `WPP_GLOBAL_Control` / `WPP_RECORDER_INITIALIZED` (`#[no_mangle]` statics)
/// - Control block array and helper types
/// - `STATE: IFRState` — holds auto-log context for trace calls
/// - `init_driver(driver_object, registry_path)` — starts driver IFR
/// - `init()` — starts application IFR in user mode
/// - `cleanup()` — stops IFR tracing
fn generate_ifr_module(providers: &[Provider]) -> TokenStream {
    let app_init = if !cfg!(feature = "kernel_mode") {
        quote! {
            /// Initializes application IFR without a driver context.
            ///
            /// # Safety
            ///
            /// Initialization and cleanup must be externally serialized.
            /// Do not change context during an active tracing lifecycle.
            #[doc(hidden)]
            pub unsafe fn init() {
                unsafe { init_raw(::core::ptr::null_mut(), ::core::ptr::null()); }
            }
        }
    } else {
        TokenStream::new()
    };

    let num_controls = providers.len();
    let num_controls_lit = proc_macro2::Literal::usize_unsuffixed(num_controls);

    // WPP_FLAG_LEN: max number of 32-bit flag words needed
    let wpp_flag_len: usize = providers
        .iter()
        .map(|p| (p.keywords.len() + 31) / 32)
        .max()
        .unwrap_or(0)
        .max(1);
    let wpp_flag_len_lit = proc_macro2::Literal::usize_unsuffixed(wpp_flag_len);

    // Link Next pointers between control blocks
    let link_statements= (0..num_controls)
        .map(|idx| {
            let idx_lit = proc_macro2::Literal::usize_unsuffixed(idx);
            let next_expr = if idx + 1 < num_controls {
                let next_idx = proc_macro2::Literal::usize_unsuffixed(idx + 1);
                quote! {
                    __wpp_base.add(#next_idx)
                        .cast::<::wpp::ifr::WPP_TRACE_CONTROL_BLOCK>()
                        as *const ::wpp::ifr::WPP_TRACE_CONTROL_BLOCK
                }
            } else {
                quote! { ::core::ptr::null() }
            };
            quote! {
                {
                    let control = unsafe { &mut *__wpp_arr[#idx_lit].Control };
                    control.Next = unsafe { #next_expr };
                }
            }
        });

    let set_guid_statements = providers
        .iter()
        .enumerate()
        .map(|(idx, p)| {
            let idx_lit = proc_macro2::Literal::usize_unsuffixed(idx);
            let provider_name = &p.name.token;
            quote! {
                unsafe {
                    (*get_cb(#idx_lit)).ControlGuid =
                        &super::#provider_name::CONTROL_GUID as *const ::wpp::GUID;
                }
            }
        });

    quote! {
        #[doc(hidden)]
        #[allow(non_snake_case, missing_docs)]
        pub mod __wpp_ifr {
            #[unsafe(no_mangle)]
            static mut WPP_GLOBAL_Control: *mut ::wpp::ifr::WPP_PROJECT_CONTROL_BLOCK =
                ::core::ptr::null_mut();

            const WPP_FLAG_LEN: usize = #wpp_flag_len_lit;
            const CONTROLS_COUNT: usize = #num_controls_lit;

            #[repr(C)]
            union CbType {
                Control: ::core::mem::ManuallyDrop<::wpp::ifr::WPP_TRACE_CONTROL_BLOCK>,
                ReserveSpace: [u8;
                    ::core::mem::size_of::<::wpp::ifr::WPP_TRACE_CONTROL_BLOCK>()
                        + ::core::mem::size_of::<u32>() * (WPP_FLAG_LEN - 1)],
            }

            #[repr(transparent)]
            struct ControlBlockArray(
                ::core::cell::UnsafeCell<[CbType; CONTROLS_COUNT]>,
            );

            unsafe impl ::core::marker::Sync for ControlBlockArray {}

            impl ControlBlockArray {
                const fn new() -> Self {
                    const INIT: CbType = CbType {
                        Control: ::core::mem::ManuallyDrop::new(
                            ::wpp::ifr::WPP_TRACE_CONTROL_BLOCK::new(
                                #wpp_flag_len_lit as u8,
                            ),
                        ),
                    };
                    Self(::core::cell::UnsafeCell::new([INIT; CONTROLS_COUNT]))
                }
                fn as_mut_ptr(&self) -> *mut [CbType; CONTROLS_COUNT] {
                    self.0.get()
                }
            }

            static MAIN_CB: ControlBlockArray = ControlBlockArray::new();
            pub static STATE: ::wpp::ifr::IFRState = ::wpp::ifr::IFRState::new();

            /// Returns a mutable pointer to the control block at `idx`.
            #[inline]
            fn get_cb(idx: usize) -> *mut ::wpp::ifr::WPP_TRACE_CONTROL_BLOCK {
                unsafe {
                    (*MAIN_CB.as_mut_ptr())
                        .as_mut_ptr()
                        .add(idx)
                        .cast::<::wpp::ifr::WPP_TRACE_CONTROL_BLOCK>()
                }
            }

            /// Initializes driver IFR using native context pointers.
            ///
            /// # Safety
            ///
            /// `driver_object` must be a non-null, valid native driver-object
            /// pointer for the selected mode and remain valid through cleanup.
            /// `registry_path` must be a non-null pointer to a valid native
            /// `UNICODE_STRING` descriptor, with its buffer valid throughout
            /// initialization. Pass native pointers, not framework wrapper
            /// addresses.
            /// Initialization and cleanup must be externally serialized.
            /// Do not change context during an active tracing lifecycle.
            #[doc(hidden)]
            pub unsafe fn init_driver(
                driver_object: *mut ::core::ffi::c_void,
                registry_path: *const ::core::ffi::c_void,
            ) {
                unsafe { init_raw(driver_object, registry_path); }
            }

            #app_init

            unsafe fn init_raw(
                driver_obj: *mut ::core::ffi::c_void,
                reg_path: *const ::core::ffi::c_void,
            ) {
                if STATE.init_state.compare_exchange(
                    ::wpp::ifr::UNINITIALIZED,
                    ::wpp::ifr::INITIALIZING,
                    ::core::sync::atomic::Ordering::Acquire,
                    ::core::sync::atomic::Ordering::Relaxed,
                ).is_err() {
                    return;
                }

                // Link control block Next pointers
                let __wpp_arr: &mut [CbType; CONTROLS_COUNT] =
                    unsafe { &mut *MAIN_CB.as_mut_ptr() };
                let __wpp_base: *mut CbType = __wpp_arr.as_mut_ptr();
                #(#link_statements)*

                #(#set_guid_statements)*

                // Start IFR auto-log recording
                let cb_ptr = unsafe {
                    (*MAIN_CB.as_mut_ptr())
                        .as_mut_ptr()
                        .cast::<::wpp::ifr::WPP_PROJECT_CONTROL_BLOCK>()
                };

                // TODO: Handle start error here
                unsafe {
                    ::wpp::ifr::start_ifr(
                        cb_ptr,
                        driver_obj,
                        reg_path,
                        &STATE,
                        &raw mut WPP_GLOBAL_Control,
                    );
                }

                STATE.init_state.store(
                    ::wpp::ifr::INITIALIZED,
                    ::core::sync::atomic::Ordering::Release,
                );
            }

            /// Stops IFR tracing and clears the auto-log context.
            ///
            /// # Safety
            ///
            /// All tracing callers must have stopped. Initialization and
            /// cleanup must be externally serialized, and the driver object
            /// supplied at initialization must still be valid.
            #[doc(hidden)]
            pub unsafe fn cleanup() {
                if STATE.init_state.compare_exchange(
                    ::wpp::ifr::INITIALIZED,
                    ::wpp::ifr::UNINITIALIZED,
                    ::core::sync::atomic::Ordering::Acquire,
                    ::core::sync::atomic::Ordering::Relaxed,
                ).is_err() {
                    return;
                }
                unsafe {
                    ::wpp::ifr::stop_ifr(
                        &STATE,
                        &raw mut WPP_GLOBAL_Control,
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lifecycle_module_initializes_and_cleans_up_in_order() {
        let providers = parse_providers
            .parse2(quote! {
                First "34746ee9-2982-4967-aac1-fece7a3dfc3c" { General }
                Second "c5a04b92-0ed8-45ec-9732-aa27fdc95e45" { Other }
            })
            .unwrap();
        let module: syn::ItemMod = syn::parse2(generate_lifecycle_module(&providers)).unwrap();
        assert_eq!(module.ident, "wpp_tracing");
        let functions: Vec<_> = module
            .content
            .unwrap()
            .1
            .into_iter()
            .map(|item| {
                let syn::Item::Fn(function) = item else {
                    panic!("expected a lifecycle function");
                };
                function
            })
            .collect();
        let find = |name: &str| functions.iter().find(|f| f.sig.ident == name).unwrap();
        let driver_init = find("init_driver");
        assert!(driver_init.sig.unsafety.is_some());
        let parameters = &driver_init.sig.inputs;
        assert_eq!(
            quote!(#parameters).to_string(),
            "driver_object : * mut :: core :: ffi :: c_void , registry_path : * const :: core :: ffi :: c_void ,"
        );
        let driver_body = &driver_init.block;
        let driver_body = quote!(#driver_body).to_string();
        let providers = &find("init_providers").block;
        let providers = quote!(#providers).to_string();
        let cleanup = find("cleanup");
        assert!(cleanup.sig.unsafety.is_some());
        let cleanup = &cleanup.block;
        let cleanup = quote!(#cleanup).to_string();
        assert!(
            providers.find("First :: init").unwrap() < providers.find("Second :: init").unwrap()
        );
        assert!(
            cleanup.find("Second :: clean_up").unwrap()
                < cleanup.find("First :: clean_up").unwrap()
        );
        assert_eq!(driver_body.contains("__wpp_ifr"), cfg!(feature = "ifr"));
        assert_eq!(cleanup.contains("__wpp_ifr"), cfg!(feature = "ifr"));
        if cfg!(feature = "ifr") {
            assert!(
                driver_body.find("__wpp_ifr :: init_driver").unwrap()
                    < driver_body.find("init_providers").unwrap()
            );
            assert!(
                cleanup.find("First :: clean_up").unwrap()
                    < cleanup.find("__wpp_ifr :: cleanup").unwrap()
            );
        }
        let app_init = functions.iter().find(|f| f.sig.ident == "init");
        assert_eq!(app_init.is_some(), !cfg!(feature = "kernel_mode"));
        if let Some(app_init) = app_init {
            assert!(app_init.sig.inputs.is_empty());
            assert!(app_init.sig.unsafety.is_some());
            let body = &app_init.block;
            let body = quote!(#body).to_string();
            assert_eq!(body.contains("__wpp_ifr"), cfg!(feature = "ifr"));
            if cfg!(feature = "ifr") {
                assert!(
                    body.find("__wpp_ifr :: init").unwrap() < body.find("init_providers").unwrap()
                );
            }
        }
    }

    #[test]
    fn ifr_module_requires_ifr_feature() {
        let output = generate(quote! {
            App "34746ee9-2982-4967-aac1-fece7a3dfc3c" { General }
        })
        .unwrap();
        let file: syn::File = syn::parse2(output).unwrap();
        let has_ifr_module = file
            .items
            .iter()
            .any(|item| matches!(item, syn::Item::Mod(module) if module.ident == "__wpp_ifr"));
        assert_eq!(has_ifr_module, cfg!(feature = "ifr"));
        assert!(
            file.items
                .iter()
                .any(|item| { matches!(item, syn::Item::Mod(module) if module.ident == "App") })
        );
        assert!(file.items.iter().any(|item| {
            matches!(item, syn::Item::Mod(module) if module.ident == "wpp_tracing")
        }));
        assert!(!file.items.iter().any(|item| {
            matches!(item, syn::Item::Macro(item) if item.ident.as_ref().is_some_and(
                |name| name == "wpp_init_tracing" || name == "wpp_cleanup"
            ))
        }));
    }

    #[test]
    fn ifr_entry_points_share_raw_initialization() {
        let providers = parse_providers
            .parse2(quote! {
                App "34746ee9-2982-4967-aac1-fece7a3dfc3c" { General }
            })
            .unwrap();
        let module: syn::ItemMod = syn::parse2(generate_ifr_module(&providers)).unwrap();
        let functions: Vec<_> = module
            .content
            .unwrap()
            .1
            .into_iter()
            .filter_map(|item| match item {
                syn::Item::Fn(function) => Some(function),
                _ => None,
            })
            .collect();
        let driver_init = functions
            .iter()
            .find(|f| f.sig.ident == "init_driver")
            .unwrap();
        assert!(driver_init.sig.unsafety.is_some());
        let parameters = &driver_init.sig.inputs;
        assert_eq!(
            quote!(#parameters).to_string(),
            "driver_object : * mut :: core :: ffi :: c_void , registry_path : * const :: core :: ffi :: c_void ,"
        );
        let body = &driver_init.block;
        let body = quote!(#body).to_string();
        assert!(body.contains("init_raw (driver_object , registry_path)"));
        assert!(!body.contains("compare_exchange"));
        let app_init = functions.iter().find(|f| f.sig.ident == "init");
        assert_eq!(app_init.is_some(), !cfg!(feature = "kernel_mode"));
        if let Some(app_init) = app_init {
            assert!(app_init.sig.inputs.is_empty());
            let body = &app_init.block;
            let body = quote!(#body).to_string();
            assert!(
                body.contains(
                    "init_raw (:: core :: ptr :: null_mut () , :: core :: ptr :: null ())"
                )
            );
        }
        let raw_init = functions
            .iter()
            .find(|f| f.sig.ident == "init_raw")
            .unwrap();
        assert!(matches!(raw_init.vis, syn::Visibility::Inherited));
        let body = &raw_init.block;
        assert!(quote!(#body).to_string().contains("compare_exchange"));
    }

    #[test]
    fn lifecycle_module_names_are_reserved() {
        for name in ["wpp_tracing", "__wpp_ifr"] {
            let name = Ident::new(name, proc_macro2::Span::call_site());
            let error = generate(quote! {
                #name "34746ee9-2982-4967-aac1-fece7a3dfc3c" { General }
            })
            .unwrap_err();
            assert!(
                error
                    .to_string()
                    .contains("reserved for WPP lifecycle support")
            );
        }
    }

    #[test]
    fn guid_parsing() {
        let gp = parse_guid("84bdb2e9-829e-41b3-b891-02f454bc2bd7").unwrap();
        assert_eq!(gp.d1, 0x84BDB2E9);
        assert_eq!(gp.d2, 0x829E);
        assert_eq!(gp.d3, 0x41B3);
    }

    #[test]
    fn quoted_guid_accepts_segments_rust_cannot_lex() {
        let input = quote! {
            App "34746ee9-2982-4967-aac1-fece7a3dfc3c" { General }
        };
        let provider = parse_provider.parse2(input).unwrap();
        assert_eq!(
            provider.control_guid.token.value(),
            "34746ee9-2982-4967-aac1-fece7a3dfc3c"
        );
        assert_eq!(provider.control_guid.guid.d1, 0x34746EE9);
    }

    #[test]
    fn unquoted_guid_is_rejected() {
        let input = quote! {
            App cb94defb-592a-4509-8f2e-54f204929669 { General }
        };
        let error = parse_provider.parse2(input).err().unwrap();
        assert!(error.to_string().contains("expected a quoted GUID"));
    }

    #[test]
    fn quoted_guid_with_whitespace_is_rejected() {
        let input = quote! {
            App " 34746ee9-2982-4967-aac1-fece7a3dfc3c" { General }
        };
        let error = parse_provider.parse2(input).err().unwrap();
        assert!(error.to_string().contains("GUID must have 32 hex digits"));
    }

    #[test]
    fn quoted_guid_is_validated() {
        let input = quote! {
            App "34746ee9-2982-4967-aac1" { General }
        };
        let error = parse_provider.parse2(input).err().unwrap();
        assert!(error.to_string().contains("GUID must have 32 hex digits"));
    }

    #[test]
    fn keywords_require_comma_separator() {
        let input = quote! {
            App "34746ee9-2982-4967-aac1-fece7a3dfc3c" { General Other }
        };
        let error = parse_provider.parse2(input).err().unwrap();
        assert!(error.to_string().contains("expected `,`"));
    }

    #[test]
    fn keywords_allow_optional_trailing_comma_and_assign_sequential_bits() {
        let without_trailing = parse_provider
            .parse2(quote! {
                App "34746ee9-2982-4967-aac1-fece7a3dfc3c" { General, Io, Config }
            })
            .unwrap();
        let with_trailing = parse_provider
            .parse2(quote! {
                App "34746ee9-2982-4967-aac1-fece7a3dfc3c" { General, Io, Config, }
            })
            .unwrap();

        for provider in [without_trailing, with_trailing] {
            let pairs: Vec<(String, u8)> = provider
                .keywords
                .iter()
                .map(|kw| (kw.token.to_string(), kw.bit_pos))
                .collect();
            assert_eq!(
                pairs,
                vec![
                    ("General".to_string(), 0),
                    ("Io".to_string(), 1),
                    ("Config".to_string(), 2),
                ]
            );
        }
    }

    #[test]
    fn empty_keyword_list_is_rejected() {
        let input = quote! {
            App "34746ee9-2982-4967-aac1-fece7a3dfc3c" {}
        };

        let error = parse_provider.parse2(input).err().unwrap();
        assert!(error.to_string().contains("expected at least one keyword"));
    }

    #[test]
    fn keywords_reject_more_than_32() {
        let kws: Vec<Ident> = (0..33)
            .map(|i| Ident::new(&format!("Kw{}", i), proc_macro2::Span::call_site()))
            .collect();
        let input = quote! {
            App "34746ee9-2982-4967-aac1-fece7a3dfc3c" { #(#kws),* }
        };
        let error = parse_provider.parse2(input).err().unwrap();
        assert!(error.to_string().contains("more than 32 keywords specified"));
    }

    #[test]
    fn duplicate_provider_names_are_rejected() {
        let error = parse_providers
            .parse2(quote! {
                General "34746ee9-2982-4967-aac1-fece7a3dfc3c" { Core }
                General "c5a04b92-0ed8-45ec-9732-aa27fdc95e45" { Io }
            })
            .err()
            .unwrap();
        assert!(error.to_string().contains("duplicate provider name"));
    }

    #[test]
    fn provider_names_differing_only_in_case_are_allowed() {
        let providers = parse_providers
            .parse2(quote! {
                General "34746ee9-2982-4967-aac1-fece7a3dfc3c" { Core }
                general "c5a04b92-0ed8-45ec-9732-aa27fdc95e45" { Io }
            })
            .unwrap();
        let names: Vec<&str> = providers.iter().map(|p| p.name.name_str.as_str()).collect();
        assert_eq!(names, vec!["General", "general"]);
    }

    #[test]
    fn duplicate_control_guids_are_rejected_regardless_of_case() {
        for second_guid in [
            "34746ee9-2982-4967-aac1-fece7a3dfc3c",
            "34746EE9-2982-4967-AAC1-FECE7A3DFC3C",
            "34746Ee9-2982-4967-AaC1-feCe7a3dFc3c",
        ] {
            let error = parse_providers
                .parse2(quote! {
                    First "34746ee9-2982-4967-aac1-fece7a3dfc3c" { Core }
                    Second #second_guid { Io }
                })
                .err()
                .unwrap();
            assert!(
                error.to_string().contains("duplicate control GUID"),
                "unexpected error for {second_guid}: {error}"
            );
        }
    }

    #[test]
    fn duplicate_keywords_within_provider_are_rejected() {
        let error = parse_providers
            .parse2(quote! {
                General "34746ee9-2982-4967-aac1-fece7a3dfc3c" { Core, Core }
            })
            .err()
            .unwrap();
        assert!(error.to_string().contains("duplicate keyword"));
    }

    #[test]
    fn keywords_differing_only_in_case_are_allowed() {
        let providers = parse_providers
            .parse2(quote! {
                General "34746ee9-2982-4967-aac1-fece7a3dfc3c" { Core, core }
                Perf "c5a04b92-0ed8-45ec-9732-aa27fdc95e45" { CORE }
            })
            .unwrap();
        let kws: Vec<(String, u8)> = providers[0]
            .keywords
            .iter()
            .map(|kw| (kw.token.to_string(), kw.bit_pos))
            .collect();
        assert_eq!(kws, vec![("Core".to_string(), 0), ("core".to_string(), 1)]);
        assert_eq!(providers[1].keywords[0].token.to_string(), "CORE");
    }

    #[test]
    fn generate_returns_correct_output() {
        let input = quote! {
            FirstProvider "34746ee9-2982-4967-aac1-fece7a3dfc3c" { General, Io }
            SecondProvider "c5a04b92-0ed8-45ec-9732-aa27fdc95e45" { Data }
        };

        let output = generate(input).unwrap().to_string();

        let expected_ifr_state_field = if cfg!(feature = "ifr") {
            quote! {
                ifr_state: &super::__wpp_ifr::STATE,
            }
        } else {
            TokenStream::new()
        };

        let expected_ifr_init_driver_call = if cfg!(feature = "ifr") {
            quote! { unsafe { super::__wpp_ifr::init_driver(driver_object, registry_path); } }
        } else {
            quote! { let _ = (driver_object, registry_path); }
        };

        let expected_ifr_init_app_call = if cfg!(feature = "ifr") {
            quote! { unsafe { super::__wpp_ifr::init(); } }
        } else {
            TokenStream::new()
        };

        let expected_ifr_cleanup_call = if cfg!(feature = "ifr") {
            quote! { unsafe { super::__wpp_ifr::cleanup(); } }
        } else {
            TokenStream::new()
        };

        let expected_app_init_func = if !cfg!(feature = "kernel_mode") {
            quote! {
                /// Initializes application tracing and, when enabled, IFR.
                ///
                /// # Safety
                ///
                /// Initialization and cleanup must be externally serialized.
                /// Do not mix application and driver initialization in one active
                /// lifecycle. Call `cleanup` before unloading the tracing code.
                pub unsafe fn init() {
                    #expected_ifr_init_app_call
                    unsafe { init_providers(); }
                }
            }
        } else {
            TokenStream::new()
        };

        let expected_ifr_app_init_func = if !cfg!(feature = "kernel_mode") {
            quote! {
                /// Initializes application IFR without a driver context.
                ///
                /// # Safety
                ///
                /// Initialization and cleanup must be externally serialized.
                /// Do not change context during an active tracing lifecycle.
                #[doc(hidden)]
                pub unsafe fn init() {
                    unsafe { init_raw(::core::ptr::null_mut(), ::core::ptr::null()); }
                }
            }
        } else {
            TokenStream::new()
        };

        let expected_ifr_mod = if cfg!(feature = "ifr") {
            quote! {
                #[doc(hidden)]
                #[allow(non_snake_case, missing_docs)]
                pub mod __wpp_ifr {
                    #[unsafe(no_mangle)]
                    static mut WPP_GLOBAL_Control: *mut ::wpp::ifr::WPP_PROJECT_CONTROL_BLOCK =
                        ::core::ptr::null_mut();

                    const WPP_FLAG_LEN: usize = 1;
                    const CONTROLS_COUNT: usize = 2;

                    #[repr(C)]
                    union CbType {
                        Control: ::core::mem::ManuallyDrop<::wpp::ifr::WPP_TRACE_CONTROL_BLOCK>,
                        ReserveSpace: [u8;
                            ::core::mem::size_of::<::wpp::ifr::WPP_TRACE_CONTROL_BLOCK>()
                                + ::core::mem::size_of::<u32>() * (WPP_FLAG_LEN - 1)],
                    }

                    #[repr(transparent)]
                    struct ControlBlockArray(
                        ::core::cell::UnsafeCell<[CbType; CONTROLS_COUNT]>,
                    );

                    unsafe impl ::core::marker::Sync for ControlBlockArray {}

                    impl ControlBlockArray {
                        const fn new() -> Self {
                            const INIT: CbType = CbType {
                                Control: ::core::mem::ManuallyDrop::new(
                                    ::wpp::ifr::WPP_TRACE_CONTROL_BLOCK::new(
                                        1 as u8,
                                    ),
                                ),
                            };
                            Self(::core::cell::UnsafeCell::new([INIT; CONTROLS_COUNT]))
                        }
                        fn as_mut_ptr(&self) -> *mut [CbType; CONTROLS_COUNT] {
                            self.0.get()
                        }
                    }

                    static MAIN_CB: ControlBlockArray = ControlBlockArray::new();
                    pub static STATE: ::wpp::ifr::IFRState = ::wpp::ifr::IFRState::new();

                    /// Returns a mutable pointer to the control block at `idx`.
                    #[inline]
                    fn get_cb(idx: usize) -> *mut ::wpp::ifr::WPP_TRACE_CONTROL_BLOCK {
                        unsafe {
                            (*MAIN_CB.as_mut_ptr())
                                .as_mut_ptr()
                                .add(idx)
                                .cast::<::wpp::ifr::WPP_TRACE_CONTROL_BLOCK>()
                        }
                    }

                    /// Initializes driver IFR using native context pointers.
                    ///
                    /// # Safety
                    ///
                    /// `driver_object` must be a non-null, valid native driver-object
                    /// pointer for the selected mode and remain valid through cleanup.
                    /// `registry_path` must be a non-null pointer to a valid native
                    /// `UNICODE_STRING` descriptor, with its buffer valid throughout
                    /// initialization. Pass native pointers, not framework wrapper
                    /// addresses.
                    /// Initialization and cleanup must be externally serialized.
                    /// Do not change context during an active tracing lifecycle.
                    #[doc(hidden)]
                    pub unsafe fn init_driver(
                        driver_object: *mut ::core::ffi::c_void,
                        registry_path: *const ::core::ffi::c_void,
                    ) {
                        unsafe { init_raw(driver_object, registry_path); }
                    }

                    #expected_ifr_app_init_func

                    unsafe fn init_raw(
                        driver_obj: *mut ::core::ffi::c_void,
                        reg_path: *const ::core::ffi::c_void,
                    ) {
                        if STATE.init_state.compare_exchange(
                            ::wpp::ifr::UNINITIALIZED,
                            ::wpp::ifr::INITIALIZING,
                            ::core::sync::atomic::Ordering::Acquire,
                            ::core::sync::atomic::Ordering::Relaxed,
                        ).is_err() {
                            return;
                        }

                        let __wpp_arr: &mut [CbType; CONTROLS_COUNT] =
                            unsafe { &mut *MAIN_CB.as_mut_ptr() };
                        let __wpp_base: *mut CbType = __wpp_arr.as_mut_ptr();
                        {
                            let control = unsafe { &mut *__wpp_arr[0].Control };
                            control.Next = unsafe {
                                __wpp_base.add(1)
                                    .cast::<::wpp::ifr::WPP_TRACE_CONTROL_BLOCK>()
                                    as *const ::wpp::ifr::WPP_TRACE_CONTROL_BLOCK
                            };
                        }
                        {
                            let control = unsafe { &mut *__wpp_arr[1].Control };
                            control.Next = unsafe { ::core::ptr::null() };
                        }

                        unsafe {
                            (*get_cb(0)).ControlGuid =
                                &super::FirstProvider::CONTROL_GUID as *const ::wpp::GUID;
                        }
                        unsafe {
                            (*get_cb(1)).ControlGuid =
                                &super::SecondProvider::CONTROL_GUID as *const ::wpp::GUID;
                        }

                        let cb_ptr = unsafe {
                            (*MAIN_CB.as_mut_ptr())
                                .as_mut_ptr()
                                .cast::<::wpp::ifr::WPP_PROJECT_CONTROL_BLOCK>()
                        };

                        unsafe {
                            ::wpp::ifr::start_ifr(
                                cb_ptr,
                                driver_obj,
                                reg_path,
                                &STATE,
                                &raw mut WPP_GLOBAL_Control,
                            );
                        }

                        STATE.init_state.store(
                            ::wpp::ifr::INITIALIZED,
                            ::core::sync::atomic::Ordering::Release,
                        );
                    }

                    /// Stops IFR tracing and clears the auto-log context.
                    ///
                    /// # Safety
                    ///
                    /// All tracing callers must have stopped. Initialization and
                    /// cleanup must be externally serialized, and the driver object
                    /// supplied at initialization must still be valid.
                    #[doc(hidden)]
                    pub unsafe fn cleanup() {
                        if STATE.init_state.compare_exchange(
                            ::wpp::ifr::INITIALIZED,
                            ::wpp::ifr::UNINITIALIZED,
                            ::core::sync::atomic::Ordering::Acquire,
                            ::core::sync::atomic::Ordering::Relaxed,
                        ).is_err() {
                            return;
                        }
                        unsafe {
                            ::wpp::ifr::stop_ifr(
                                &STATE,
                                &raw mut WPP_GLOBAL_Control,
                            );
                        }
                    }
                }
            }
        } else {
            TokenStream::new()
        };

        let expected = quote! {
            #[allow(non_snake_case, missing_docs)]
            pub mod FirstProvider {
                pub static STATE: ::wpp::ProviderState = ::wpp::ProviderState::new();
                pub const CONTROL_GUID: ::wpp::GUID = ::wpp::GUID {
                    data1: 880045801u32,
                    data2: 10626u16,
                    data3: 18791u16,
                    data4: [170u8, 193u8, 254u8, 206u8, 122u8, 61u8, 252u8, 60u8]
                };

                #[allow(non_camel_case_types)]
                #[repr(u32)]
                #[derive(Clone, Copy)]
                pub enum Keyword {
                    General = 0u32,
                    Io = 1u32,
                }

                #[doc(hidden)]
                impl Keyword {
                    pub const fn info(self) -> ::wpp::KeywordInfo {
                        ::wpp::KeywordInfo {
                            name: match self {
                                Self::General => ::core::stringify!(General),
                                Self::Io => ::core::stringify!(Io),
                            },
                            bit_pos: self as u32,
                            provider_name: ::core::stringify!(FirstProvider),
                            control_guid: CONTROL_GUID,
                            etw_state: &STATE,
                            #expected_ifr_state_field
                        }
                    }
                }

                impl ::wpp::Keyword for Keyword {}

                /// Initializes this provider: emits PDB annotation and registers
                /// with ETW.
                ///
                /// # Safety
                ///
                /// When the `ifr` feature is enabled, IFR must already have been
                /// initialized through the generated `wpp_tracing` module.
                /// The caller must ensure `clean_up()` is called before the
                /// module containing this provider is unloaded.
                pub unsafe fn init() {
                    struct Args;
                    impl ::core::os::windows::CodeViewAnnotationArgs for Args {
                        const ARGS: &'static [&'static str] = &[
                            "TMC:", "34746ee9-2982-4967-aac1-fece7a3dfc3c", ::core::stringify!(FirstProvider),
                            ::core::stringify!(General), ::core::stringify!(Io)
                        ];
                    }
                    ::core::os::windows::codeview_annotation::<Args>();
                    if STATE.init_state.compare_exchange(
                        ::wpp::provider::UNINITIALIZED,
                        ::wpp::provider::INITIALIZING,
                        ::core::sync::atomic::Ordering::Acquire,
                        ::core::sync::atomic::Ordering::Relaxed,
                    ).is_err() {
                        return;
                    }
                    let (_, handle) = unsafe { ::wpp::etw::register(
                        &CONTROL_GUID,
                        ::core::option::Option::Some(::wpp::provider::enable_callback),
                        &STATE as *const ::wpp::ProviderState as *mut ::core::ffi::c_void,
                    ) };
                    STATE.reg_handle.store(handle, ::core::sync::atomic::Ordering::Relaxed);
                    unsafe { ::wpp::etw::enable_modern_wpp(handle) };
                    STATE.init_state.store(
                        ::wpp::provider::INITIALIZED,
                        ::core::sync::atomic::Ordering::Release,
                    );
                }

                pub fn clean_up() {
                    if STATE.init_state.compare_exchange(
                        ::wpp::provider::INITIALIZED,
                        ::wpp::provider::UNINITIALIZED,
                        ::core::sync::atomic::Ordering::Acquire,
                        ::core::sync::atomic::Ordering::Relaxed,
                    ).is_err() {
                        return;
                    }
                    STATE.enabled_level.store(0, ::core::sync::atomic::Ordering::Relaxed);
                    STATE.enabled_keywords.store(0, ::core::sync::atomic::Ordering::Relaxed);
                    let handle = STATE.reg_handle.swap(0, ::core::sync::atomic::Ordering::Relaxed);
                    if handle != 0 { unsafe { ::wpp::etw::unregister(handle) }; }
                }
            }

            #[allow(non_snake_case, missing_docs)]
            pub mod SecondProvider {
                pub static STATE: ::wpp::ProviderState = ::wpp::ProviderState::new();
                pub const CONTROL_GUID: ::wpp::GUID = ::wpp::GUID {
                    data1: 3315616658u32,
                    data2: 3800u16,
                    data3: 17900u16,
                    data4: [151u8, 50u8, 170u8, 39u8, 253u8, 201u8, 94u8, 69u8]
                };

                #[allow(non_camel_case_types)]
                #[repr(u32)]
                #[derive(Clone, Copy)]
                pub enum Keyword {
                    Data = 0u32,
                }

                #[doc(hidden)]
                impl Keyword {
                    pub const fn info(self) -> ::wpp::KeywordInfo {
                        ::wpp::KeywordInfo {
                            name: match self {
                                Self::Data => ::core::stringify!(Data),
                            },
                            bit_pos: self as u32,
                            provider_name: ::core::stringify!(SecondProvider),
                            control_guid: CONTROL_GUID,
                            etw_state: &STATE,
                            #expected_ifr_state_field
                        }
                    }
                }

                impl ::wpp::Keyword for Keyword {}

                /// Initializes this provider: emits PDB annotation and registers
                /// with ETW.
                ///
                /// # Safety
                ///
                /// When the `ifr` feature is enabled, IFR must already have been
                /// initialized through the generated `wpp_tracing` module.
                /// The caller must ensure `clean_up()` is called before the
                /// module containing this provider is unloaded.
                pub unsafe fn init() {
                    struct Args;
                    impl ::core::os::windows::CodeViewAnnotationArgs for Args {
                        const ARGS: &'static [&'static str] = &[
                            "TMC:", "c5a04b92-0ed8-45ec-9732-aa27fdc95e45", ::core::stringify!(SecondProvider),
                            ::core::stringify!(Data)
                        ];
                    }
                    ::core::os::windows::codeview_annotation::<Args>();
                    if STATE.init_state.compare_exchange(
                        ::wpp::provider::UNINITIALIZED,
                        ::wpp::provider::INITIALIZING,
                        ::core::sync::atomic::Ordering::Acquire,
                        ::core::sync::atomic::Ordering::Relaxed,
                    ).is_err() {
                        return;
                    }
                    let (_, handle) = unsafe { ::wpp::etw::register(
                        &CONTROL_GUID,
                        ::core::option::Option::Some(::wpp::provider::enable_callback),
                        &STATE as *const ::wpp::ProviderState as *mut ::core::ffi::c_void,
                    ) };
                    STATE.reg_handle.store(handle, ::core::sync::atomic::Ordering::Relaxed);
                    unsafe { ::wpp::etw::enable_modern_wpp(handle) };
                    STATE.init_state.store(
                        ::wpp::provider::INITIALIZED,
                        ::core::sync::atomic::Ordering::Release,
                    );
                }

                pub fn clean_up() {
                    if STATE.init_state.compare_exchange(
                        ::wpp::provider::INITIALIZED,
                        ::wpp::provider::UNINITIALIZED,
                        ::core::sync::atomic::Ordering::Acquire,
                        ::core::sync::atomic::Ordering::Relaxed,
                    ).is_err() {
                        return;
                    }
                    STATE.enabled_level.store(0, ::core::sync::atomic::Ordering::Relaxed);
                    STATE.enabled_keywords.store(0, ::core::sync::atomic::Ordering::Relaxed);
                    let handle = STATE.reg_handle.swap(0, ::core::sync::atomic::Ordering::Relaxed);
                    if handle != 0 { unsafe { ::wpp::etw::unregister(handle) }; }
                }
            }

            /// Lifecycle operations for all providers declared by `wpp_control_guids!`.
            pub mod wpp_tracing {
                /// Initializes driver tracing and, when enabled, IFR.
                ///
                /// # Safety
                ///
                /// `driver_object` must be a non-null, valid native driver-object
                /// pointer for the selected mode and remain valid until cleanup.
                /// `registry_path` must be a non-null pointer to a valid native
                /// `UNICODE_STRING` descriptor, with its buffer valid throughout
                /// initialization. Pass native pointers, not framework wrapper
                /// addresses. Initialization and cleanup must be externally
                /// serialized; do not change context during an active lifecycle.
                /// Call `cleanup` before unloading the tracing code.
                pub unsafe fn init_driver(
                    driver_object: *mut ::core::ffi::c_void,
                    registry_path: *const ::core::ffi::c_void,
                ) {
                    #expected_ifr_init_driver_call
                    unsafe { init_providers(); }
                }

                #expected_app_init_func

                unsafe fn init_providers() {
                    unsafe { super::FirstProvider::init(); }
                    unsafe { super::SecondProvider::init(); }
                }

                /// Cleans up all providers in reverse order, then IFR when enabled.
                ///
                /// # Safety
                ///
                /// All tracing callers must have stopped, and no initialization or
                /// other cleanup may run concurrently. The driver object supplied
                /// at initialization must still be valid.
                pub unsafe fn cleanup() {
                    super::SecondProvider::clean_up();
                    super::FirstProvider::clean_up();
                    #expected_ifr_cleanup_call
                }
            }

            #expected_ifr_mod
        }
        .to_string();

        assert_eq!(output, expected);
    }
}

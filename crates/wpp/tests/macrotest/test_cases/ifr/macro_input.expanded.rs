#![feature(codeview_annotation, core_os)]
use wpp::{Level, trace, wpp_control_guids};
#[repr(u16)]
enum State {
    Unknown = 0,
    Started = 4,
    Done,
    Failed = 32,
}
impl ::wpp::WppField for State {
    const TYPE_NAME: &'static str = "ItemListShort(Unknown,Started=4,Done,Failed=32)";
    const FORMAT_SPEC: &'static str = "!s!";
    #[inline]
    fn as_bytes(&self) -> &[u8] {
        unsafe {
            ::core::slice::from_raw_parts(
                (self as *const Self).cast::<u8>(),
                ::core::mem::size_of::<u16>(),
            )
        }
    }
}
#[allow(non_snake_case, missing_docs)]
pub mod FirstProvider {
    pub static STATE: ::wpp::ProviderState = ::wpp::ProviderState::new();
    pub const CONTROL_GUID: ::wpp::GUID = ::wpp::GUID {
        data1: 1326800038u32,
        data2: 10642u16,
        data3: 17123u16,
        data4: [162u8, 182u8, 143u8, 222u8, 32u8, 207u8, 107u8, 167u8],
    };
    #[allow(non_camel_case_types)]
    #[repr(u32)]
    pub enum Keyword {
        General = 0u32,
        Io = 1u32,
    }
    #[automatically_derived]
    #[doc(hidden)]
    #[allow(non_camel_case_types)]
    unsafe impl ::core::clone::TrivialClone for Keyword {}
    #[automatically_derived]
    #[allow(non_camel_case_types)]
    impl ::core::clone::Clone for Keyword {
        #[inline]
        #[rustc_trivial_field_reads]
        fn clone(&self) -> Self {
            *self
        }
    }
    #[automatically_derived]
    #[allow(non_camel_case_types)]
    impl ::core::marker::Copy for Keyword {}
    #[doc(hidden)]
    impl Keyword {
        pub const fn info(self) -> ::wpp::KeywordInfo {
            ::wpp::KeywordInfo {
                name: match self {
                    Self::General => "General",
                    Self::Io => "Io",
                },
                bit_pos: self as u32,
                provider_name: "FirstProvider",
                control_guid: CONTROL_GUID,
                etw_state: &STATE,
                ifr_state: &super::__wpp_ifr::STATE,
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
                "TMC:",
                "4f155ca6-2992-42e3-a2b6-8fde20cf6ba7",
                "FirstProvider",
                "General",
                "Io",
            ];
        }
        ::core::os::windows::codeview_annotation::<Args>();
        if STATE
            .init_state
            .compare_exchange(
                ::wpp::provider::UNINITIALIZED,
                ::wpp::provider::INITIALIZING,
                ::core::sync::atomic::Ordering::Acquire,
                ::core::sync::atomic::Ordering::Relaxed,
            )
            .is_err()
        {
            return;
        }
        let (_, handle) = unsafe {
            ::wpp::etw::register(
                &CONTROL_GUID,
                ::core::option::Option::Some(::wpp::provider::enable_callback),
                &STATE as *const ::wpp::ProviderState as *mut ::core::ffi::c_void,
            )
        };
        STATE.reg_handle.store(handle, ::core::sync::atomic::Ordering::Relaxed);
        unsafe { ::wpp::etw::enable_modern_wpp(handle) };
        STATE
            .init_state
            .store(
                ::wpp::provider::INITIALIZED,
                ::core::sync::atomic::Ordering::Release,
            );
    }
    pub fn clean_up() {
        if STATE
            .init_state
            .compare_exchange(
                ::wpp::provider::INITIALIZED,
                ::wpp::provider::UNINITIALIZED,
                ::core::sync::atomic::Ordering::Acquire,
                ::core::sync::atomic::Ordering::Relaxed,
            )
            .is_err()
        {
            return;
        }
        STATE.enabled_level.store(0, ::core::sync::atomic::Ordering::Relaxed);
        STATE.enabled_keywords.store(0, ::core::sync::atomic::Ordering::Relaxed);
        let handle = STATE.reg_handle.swap(0, ::core::sync::atomic::Ordering::Relaxed);
        if handle != 0 {
            unsafe { ::wpp::etw::unregister(handle) };
        }
    }
}
#[allow(non_snake_case, missing_docs)]
pub mod SecondProvider {
    pub static STATE: ::wpp::ProviderState = ::wpp::ProviderState::new();
    pub const CONTROL_GUID: ::wpp::GUID = ::wpp::GUID {
        data1: 1239638154u32,
        data2: 30068u16,
        data3: 16580u16,
        data4: [163u8, 217u8, 131u8, 245u8, 130u8, 35u8, 41u8, 209u8],
    };
    #[allow(non_camel_case_types)]
    #[repr(u32)]
    pub enum Keyword {
        Data = 0u32,
    }
    #[automatically_derived]
    #[doc(hidden)]
    #[allow(non_camel_case_types)]
    unsafe impl ::core::clone::TrivialClone for Keyword {}
    #[automatically_derived]
    #[allow(non_camel_case_types)]
    impl ::core::clone::Clone for Keyword {
        #[inline]
        #[rustc_trivial_field_reads]
        fn clone(&self) -> Self {
            *self
        }
    }
    #[automatically_derived]
    #[allow(non_camel_case_types)]
    impl ::core::marker::Copy for Keyword {}
    #[doc(hidden)]
    impl Keyword {
        pub const fn info(self) -> ::wpp::KeywordInfo {
            ::wpp::KeywordInfo {
                name: match self {
                    Self::Data => "Data",
                },
                bit_pos: self as u32,
                provider_name: "SecondProvider",
                control_guid: CONTROL_GUID,
                etw_state: &STATE,
                ifr_state: &super::__wpp_ifr::STATE,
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
                "TMC:",
                "49e3608a-7574-40c4-a3d9-83f5822329d1",
                "SecondProvider",
                "Data",
            ];
        }
        ::core::os::windows::codeview_annotation::<Args>();
        if STATE
            .init_state
            .compare_exchange(
                ::wpp::provider::UNINITIALIZED,
                ::wpp::provider::INITIALIZING,
                ::core::sync::atomic::Ordering::Acquire,
                ::core::sync::atomic::Ordering::Relaxed,
            )
            .is_err()
        {
            return;
        }
        let (_, handle) = unsafe {
            ::wpp::etw::register(
                &CONTROL_GUID,
                ::core::option::Option::Some(::wpp::provider::enable_callback),
                &STATE as *const ::wpp::ProviderState as *mut ::core::ffi::c_void,
            )
        };
        STATE.reg_handle.store(handle, ::core::sync::atomic::Ordering::Relaxed);
        unsafe { ::wpp::etw::enable_modern_wpp(handle) };
        STATE
            .init_state
            .store(
                ::wpp::provider::INITIALIZED,
                ::core::sync::atomic::Ordering::Release,
            );
    }
    pub fn clean_up() {
        if STATE
            .init_state
            .compare_exchange(
                ::wpp::provider::INITIALIZED,
                ::wpp::provider::UNINITIALIZED,
                ::core::sync::atomic::Ordering::Acquire,
                ::core::sync::atomic::Ordering::Relaxed,
            )
            .is_err()
        {
            return;
        }
        STATE.enabled_level.store(0, ::core::sync::atomic::Ordering::Relaxed);
        STATE.enabled_keywords.store(0, ::core::sync::atomic::Ordering::Relaxed);
        let handle = STATE.reg_handle.swap(0, ::core::sync::atomic::Ordering::Relaxed);
        if handle != 0 {
            unsafe { ::wpp::etw::unregister(handle) };
        }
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
        unsafe {
            super::__wpp_ifr::init_driver(driver_object, registry_path);
        }
        unsafe {
            init_providers();
        }
    }
    /// Initializes application tracing and, when enabled, IFR.
    ///
    /// # Safety
    ///
    /// Initialization and cleanup must be externally serialized.
    /// Do not mix application and driver initialization in one active
    /// lifecycle. Call `cleanup` before unloading the tracing code.
    pub unsafe fn init() {
        unsafe {
            super::__wpp_ifr::init();
        }
        unsafe {
            init_providers();
        }
    }
    unsafe fn init_providers() {
        unsafe {
            super::FirstProvider::init();
        }
        unsafe {
            super::SecondProvider::init();
        }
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
        unsafe {
            super::__wpp_ifr::cleanup();
        }
    }
}
#[doc(hidden)]
#[allow(non_snake_case, missing_docs)]
pub mod __wpp_ifr {
    #[unsafe(no_mangle)]
    static mut WPP_GLOBAL_Control: *mut ::wpp::ifr::WPP_PROJECT_CONTROL_BLOCK = ::core::ptr::null_mut();
    const WPP_FLAG_LEN: usize = 1;
    const CONTROLS_COUNT: usize = 2;
    #[repr(C)]
    union CbType {
        Control: ::core::mem::ManuallyDrop<::wpp::ifr::WPP_TRACE_CONTROL_BLOCK>,
        ReserveSpace: [u8; ::core::mem::size_of::<::wpp::ifr::WPP_TRACE_CONTROL_BLOCK>()
            + ::core::mem::size_of::<u32>() * (WPP_FLAG_LEN - 1)],
    }
    #[repr(transparent)]
    struct ControlBlockArray(::core::cell::UnsafeCell<[CbType; CONTROLS_COUNT]>);
    unsafe impl ::core::marker::Sync for ControlBlockArray {}
    impl ControlBlockArray {
        const fn new() -> Self {
            const INIT: CbType = CbType {
                Control: ::core::mem::ManuallyDrop::new(
                    ::wpp::ifr::WPP_TRACE_CONTROL_BLOCK::new(1 as u8),
                ),
            };
            Self(::core::cell::UnsafeCell::new([INIT; CONTROLS_COUNT]))
        }
        fn as_mut_ptr(&self) -> *mut [CbType; CONTROLS_COUNT] {
            self.0.get()
        }
    }
    static MAIN_CB: ControlBlockArray = ControlBlockArray::new();
    pub static STATE: ::wpp::ifr::IfrState = ::wpp::ifr::IfrState::new();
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
        unsafe {
            init_raw(driver_object, registry_path);
        }
    }
    /// Initializes application IFR without a driver context.
    ///
    /// # Safety
    ///
    /// Initialization and cleanup must be externally serialized.
    /// Do not change context during an active tracing lifecycle.
    #[doc(hidden)]
    pub unsafe fn init() {
        unsafe {
            init_raw(::core::ptr::null_mut(), ::core::ptr::null());
        }
    }
    unsafe fn init_raw(
        driver_obj: *mut ::core::ffi::c_void,
        reg_path: *const ::core::ffi::c_void,
    ) {
        if STATE
            .init_state
            .compare_exchange(
                ::wpp::ifr::UNINITIALIZED,
                ::wpp::ifr::INITIALIZING,
                ::core::sync::atomic::Ordering::Acquire,
                ::core::sync::atomic::Ordering::Relaxed,
            )
            .is_err()
        {
            return;
        }
        let __wpp_arr: &mut [CbType; CONTROLS_COUNT] = unsafe {
            &mut *MAIN_CB.as_mut_ptr()
        };
        let __wpp_base: *mut CbType = __wpp_arr.as_mut_ptr();
        {
            let control = unsafe { &mut *__wpp_arr[0].Control };
            control.Next = unsafe {
                __wpp_base.add(1).cast::<::wpp::ifr::WPP_TRACE_CONTROL_BLOCK>()
                    as *const ::wpp::ifr::WPP_TRACE_CONTROL_BLOCK
            };
        }
        {
            let control = unsafe { &mut *__wpp_arr[1].Control };
            control.Next = unsafe { ::core::ptr::null() };
        }
        unsafe {
            (*get_cb(0)).ControlGuid = &super::FirstProvider::CONTROL_GUID
                as *const ::wpp::GUID;
        }
        unsafe {
            (*get_cb(1)).ControlGuid = &super::SecondProvider::CONTROL_GUID
                as *const ::wpp::GUID;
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
        STATE
            .init_state
            .store(::wpp::ifr::INITIALIZED, ::core::sync::atomic::Ordering::Release);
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
        if STATE
            .init_state
            .compare_exchange(
                ::wpp::ifr::INITIALIZED,
                ::wpp::ifr::UNINITIALIZED,
                ::core::sync::atomic::Ordering::Acquire,
                ::core::sync::atomic::Ordering::Relaxed,
            )
            .is_err()
        {
            return;
        }
        unsafe {
            ::wpp::ifr::stop_ifr(&STATE, &raw mut WPP_GLOBAL_Control);
        }
    }
}
fn main() {
    {
        const __WPP_LEVEL: ::wpp::Level = Level::Info;
        const _: () = ::wpp::assert_keyword(&FirstProvider::Keyword::General);
        const __WPP_KEYWORD: ::wpp::KeywordInfo = FirstProvider::Keyword::General.info();
        const __WPP_LEVEL_U8: u8 = ::wpp::Level::as_u8(__WPP_LEVEL);
        const __WPP_LEVEL_NAME: &str = ::wpp::Level::as_trace_level_str(__WPP_LEVEL);
        const __WPP_KEYWORD_BITMASK: u64 = 1u64 << __WPP_KEYWORD.bit_pos;
        const __WPP_DECODE_GUID: ::wpp::GUID = ::wpp::field::compute_decode_guid(
            "macro_input",
            &__WPP_KEYWORD.control_guid,
        );
        const __WPP_HEADER_LINE: ::wpp::field::AnnotationString<256> = ::wpp::field::AnnotationString::tmf_header_line(
            &__WPP_DECODE_GUID,
            __WPP_KEYWORD.provider_name,
            "macro_input_template.rs",
        );
        let __f0 = ::wpp::IntoWppField::into_wpp_field(42u32);
        let __f1 = ::wpp::IntoWppField::into_wpp_field("hello");
        let __f2 = ::wpp::IntoWppField::into_wpp_field(State::Started);
        let __wpp_event_id = {
            let __wpp_phantom_data = ::core::marker::PhantomData;
            #[allow(clippy::too_many_arguments)]
            fn __wpp_infer_arg_types<__WppT0, __WppT1, __WppT2>(
                _: &::core::marker::PhantomData<(__WppT0, __WppT1, __WppT2)>,
                _: &__WppT0,
                _: &__WppT1,
                _: &__WppT2,
            ) {}
            __wpp_infer_arg_types(&__wpp_phantom_data, &__f0, &__f1, &__f2);
            #[inline(always)]
            fn __wpp_emit_annotation<
                __WppT0: ::wpp::WppField,
                __WppT1: ::wpp::WppField,
                __WppT2: ::wpp::WppField,
            >(_: ::core::marker::PhantomData<(__WppT0, __WppT1, __WppT2)>) -> u16 {
                struct Args<__WppT0, __WppT1, __WppT2>(
                    ::core::marker::PhantomData<(__WppT0, __WppT1, __WppT2)>,
                );
                impl<
                    __WppT0: ::wpp::WppField,
                    __WppT1: ::wpp::WppField,
                    __WppT2: ::wpp::WppField,
                > Args<__WppT0, __WppT1, __WppT2> {
                    const EVENT_ID: u16 = ::wpp::field::compute_event_id(
                        " u32_val: {}, str_val: {}, state: {}",
                        &[__WppT0::TYPE_NAME, __WppT1::TYPE_NAME, __WppT2::TYPE_NAME],
                        &[
                            __WppT0::FORMAT_SPEC,
                            __WppT1::FORMAT_SPEC,
                            __WppT2::FORMAT_SPEC,
                        ],
                    );
                    const FORMAT_LINE: ::wpp::field::AnnotationString<512> = ::wpp::field::AnnotationString::event_format_line(
                        "macro_input_template_rs21",
                        Self::EVENT_ID,
                        &[
                            "%0 u32_val: %10",
                            __WppT0::FORMAT_SPEC,
                            ", str_val: %11",
                            __WppT1::FORMAT_SPEC,
                            ", state: %12",
                            __WppT2::FORMAT_SPEC,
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
                    const ARG_2: ::wpp::field::AnnotationString<150> = ::wpp::field::AnnotationString::concat(
                        "State :: Started, ",
                        __WppT2::TYPE_NAME,
                        " -- 12",
                    );
                }
                impl<
                    __WppT0: ::wpp::WppField,
                    __WppT1: ::wpp::WppField,
                    __WppT2: ::wpp::WppField,
                > ::core::os::windows::CodeViewAnnotationArgs
                for Args<__WppT0, __WppT1, __WppT2> {
                    const ARGS: &'static [&'static str] = &[
                        "TMF:",
                        __WPP_HEADER_LINE.as_str(),
                        Self::FORMAT_LINE.as_str(),
                        "{",
                        Self::ARG_0.as_str(),
                        Self::ARG_1.as_str(),
                        Self::ARG_2.as_str(),
                        "}",
                    ];
                }
                ::core::os::windows::codeview_annotation::<
                    Args<__WppT0, __WppT1, __WppT2>,
                >();
                Args::<__WppT0, __WppT1, __WppT2>::EVENT_ID
            }
            __wpp_emit_annotation(__wpp_phantom_data)
        };
        let __b0 = ::wpp::WppField::as_bytes(&__f0);
        let __b1 = ::wpp::WppField::as_bytes(&__f1);
        let __b2 = ::wpp::WppField::as_bytes(&__f2);
        {
            if __WPP_KEYWORD.etw_state.is_enabled(__WPP_LEVEL_U8, __WPP_KEYWORD_BITMASK)
            {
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
                    },
                    ::wpp::etw::EVENT_DATA_DESCRIPTOR {
                        Ptr: __b2.as_ptr() as usize,
                        Size: __b2.len() as u32,
                        Reserved: 0,
                    },
                ];
                unsafe {
                    ::wpp::etw::write(
                        __WPP_KEYWORD.etw_state.reg_handle(),
                        &__wpp_evt_desc,
                        4u32,
                        __wpp_data.as_ptr(),
                    );
                }
            }
        }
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
                        __b2.as_ptr() as *const ::core::ffi::c_void,
                        __b2.len(),
                        ::core::ptr::null::<::core::ffi::c_void>(),
                    )
                };
            }
        }
    };
    {
        const __WPP_LEVEL: ::wpp::Level = Level::Info;
        const _: () = ::wpp::assert_keyword(&SecondProvider::Keyword::Data);
        const __WPP_KEYWORD: ::wpp::KeywordInfo = SecondProvider::Keyword::Data.info();
        const __WPP_LEVEL_U8: u8 = ::wpp::Level::as_u8(__WPP_LEVEL);
        const __WPP_LEVEL_NAME: &str = ::wpp::Level::as_trace_level_str(__WPP_LEVEL);
        const __WPP_KEYWORD_BITMASK: u64 = 1u64 << __WPP_KEYWORD.bit_pos;
        const __WPP_DECODE_GUID: ::wpp::GUID = ::wpp::field::compute_decode_guid(
            "macro_input",
            &__WPP_KEYWORD.control_guid,
        );
        const __WPP_HEADER_LINE: ::wpp::field::AnnotationString<256> = ::wpp::field::AnnotationString::tmf_header_line(
            &__WPP_DECODE_GUID,
            __WPP_KEYWORD.provider_name,
            "macro_input_template.rs",
        );
        let __wpp_event_id = {
            let __wpp_phantom_data = ::core::marker::PhantomData;
            #[allow(clippy::too_many_arguments)]
            fn __wpp_infer_arg_types(_: &::core::marker::PhantomData<()>) {}
            __wpp_infer_arg_types(&__wpp_phantom_data);
            #[inline(always)]
            fn __wpp_emit_annotation(_: ::core::marker::PhantomData<()>) -> u16 {
                struct Args(::core::marker::PhantomData<()>);
                impl Args {
                    const EVENT_ID: u16 = ::wpp::field::compute_event_id(
                        "Started",
                        &[],
                        &[],
                    );
                    const FORMAT_LINE: ::wpp::field::AnnotationString<512> = ::wpp::field::AnnotationString::event_format_line(
                        "macro_input_template_rs29",
                        Self::EVENT_ID,
                        &[
                            "%0Started",
                            "\" //   LEVEL=",
                            __WPP_LEVEL_NAME,
                            " FLAGS=",
                            __WPP_KEYWORD.name,
                        ],
                    );
                }
                impl ::core::os::windows::CodeViewAnnotationArgs for Args {
                    const ARGS: &'static [&'static str] = &[
                        "TMF:",
                        __WPP_HEADER_LINE.as_str(),
                        Self::FORMAT_LINE.as_str(),
                        "{",
                        "}",
                    ];
                }
                ::core::os::windows::codeview_annotation::<Args>();
                Args::EVENT_ID
            }
            __wpp_emit_annotation(__wpp_phantom_data)
        };
        {
            if __WPP_KEYWORD.etw_state.is_enabled(__WPP_LEVEL_U8, __WPP_KEYWORD_BITMASK)
            {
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
                ];
                unsafe {
                    ::wpp::etw::write(
                        __WPP_KEYWORD.etw_state.reg_handle(),
                        &__wpp_evt_desc,
                        1u32,
                        __wpp_data.as_ptr(),
                    );
                }
            }
        }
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
                        ::core::ptr::null::<::core::ffi::c_void>(),
                    )
                };
            }
        }
    };
}

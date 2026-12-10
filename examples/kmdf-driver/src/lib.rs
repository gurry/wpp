// Copyright (c) Microsoft Corporation
// License: MIT OR Apache-2.0

//! # Sample KMDF Driver
//!
//! This is a sample KMDF driver based on `windows-drivers-rs` that demonstrates
//! WPP tracing in Rust.

#![cfg_attr(not(test), no_std)]
#![feature(codeview_annotation)]
#![feature(core_os)]

extern crate alloc;
#[cfg(not(test))]
extern crate wdk_panic;

use alloc::{slice, string::String};

use DriverTracer::Keyword::{Device, General};
use wdk::nt_success;
#[cfg(not(test))]
use wdk_alloc::WdkAllocator;
use wdk_sys::{
    NTSTATUS,
    PCUNICODE_STRING,
    PDRIVER_OBJECT,
    ULONG,
    UNICODE_STRING,
    WCHAR,
    WDF_DRIVER_CONFIG,
    WDF_NO_HANDLE,
    WDF_NO_OBJECT_ATTRIBUTES,
    WDFDEVICE,
    WDFDEVICE_INIT,
    WDFDRIVER,
    call_unsafe_wdf_function_binding,
};
use wpp::{
    Level::{Error, Info, Verbose},
    trace,
    wpp_control_guids,
};

#[cfg(not(test))]
#[global_allocator]
static GLOBAL_ALLOCATOR: WdkAllocator = WdkAllocator;

// Define WPP provider with control GUID and keywords
wpp_control_guids!(
    DriverTracer "f6912289-953b-48fa-b213-44bf82ae9623" {
        General,
        Device,
    }
);

/// `DriverEntry` function required by WDF
///
/// # Safety
///
/// Both arguments must be valid pointers
#[unsafe(export_name = "DriverEntry")]
pub unsafe extern "system" fn driver_entry(
    driver: PDRIVER_OBJECT,
    registry_path: PCUNICODE_STRING,
) -> NTSTATUS {
    // SAFETY: `driver` and `registry_path` are valid native pointers provided
    // by Windows for `DriverEntry` and `wpp_tracing::cleanup` is called
    // in all code paths
    unsafe {
        wpp_tracing::init_driver(driver.cast(), registry_path.cast());
    }

    trace!(Info, General, "KMDF DriverEntry entered");

    #[allow(
        clippy::cast_possible_truncation,
        reason = "size of WDF_DRIVER_CONFIG fits in ULONG"
    )]
    let wdf_driver_config_size = core::mem::size_of::<WDF_DRIVER_CONFIG>() as ULONG;

    let mut driver_config = WDF_DRIVER_CONFIG {
        Size: wdf_driver_config_size,
        EvtDriverDeviceAdd: Some(evt_driver_device_add),
        EvtDriverUnload: Some(evt_driver_unload),
        ..WDF_DRIVER_CONFIG::default()
    };

    let driver_attributes = WDF_NO_OBJECT_ATTRIBUTES;
    let driver_handle_output = WDF_NO_HANDLE.cast::<WDFDRIVER>();

    let ntstatus;
    // SAFETY: This is safe because:
    //         1. `driver` is provided by `DriverEntry` and is never null
    //         2. `registry_path` is provided by `DriverEntry` and is never null
    //         3. `driver_attributes` is allowed to be null
    //         4. `driver_config` is a valid pointer to a valid
    //            `WDF_DRIVER_CONFIG`
    //         5. `driver_handle_output` is expected to be null
    unsafe {
        ntstatus = call_unsafe_wdf_function_binding!(
            WdfDriverCreate,
            driver,
            registry_path,
            driver_attributes,
            &raw mut driver_config,
            driver_handle_output,
        );
    }

    if !nt_success(ntstatus) {
        trace!(
            Error,
            General, "WdfDriverCreate failed with NTSTATUS={}", ntstatus
        );

        // SAFETY: `init` was previously called
        // and `cleanup` has no other concurrent calls
        unsafe {
            wpp_tracing::cleanup();
        }

        return ntstatus;
    }

    // SAFETY: `registry_path` is provided by Windows and is
    // a valid `UNICODE_STRING` pointer
    let registry_path = unsafe { unicode_string_to_string(registry_path) };

    trace!(
        Info,
        General,
        "KMDF Driver Entry Complete! Driver Registry Parameter Key: {}",
        registry_path.as_str()
    );

    ntstatus
}

extern "C" fn evt_driver_device_add(
    _driver: WDFDRIVER,
    mut device_init: *mut WDFDEVICE_INIT,
) -> NTSTATUS {
    trace!(Verbose, Device, "EvtDriverDeviceAdd entered");

    let mut device_handle_output: WDFDEVICE = WDF_NO_HANDLE.cast();

    let ntstatus;
    // SAFETY: This is safe because:
    //       1. `device_init` is provided by `EvtDriverDeviceAdd` and is never
    //          null
    //       2. the argument receiving `WDF_NO_OBJECT_ATTRIBUTES` is allowed to
    //          be null
    //       3. `device_handle_output` is expected to be null
    unsafe {
        ntstatus = call_unsafe_wdf_function_binding!(
            WdfDeviceCreate,
            &raw mut device_init,
            WDF_NO_OBJECT_ATTRIBUTES,
            &raw mut device_handle_output,
        );
    }

    if nt_success(ntstatus) {
        trace!(
            Info,
            Device, "WdfDeviceCreate succeeded with NTSTATUS={}", ntstatus
        );
    } else {
        trace!(
            Error,
            Device, "WdfDeviceCreate failed with NTSTATUS={}", ntstatus
        );
    }

    ntstatus
}

extern "C" fn evt_driver_unload(_driver: WDFDRIVER) {
    trace!(Info, General, "KMDF Driver unloading");

    // SAFETY: `init` was previously called
    // and `cleanup` has no other concurrent calls
    unsafe {
        wpp_tracing::cleanup();
    }
}

/// Converts a `PCUNICODE_STRING` into a Rust `String`
///
/// # Safety
///
/// `unicode_string` must be a valid, aligned pointer
unsafe fn unicode_string_to_string(unicode_string: PCUNICODE_STRING) -> String {
    // SAFETY: The caller guarantees `unicode_string` is a valid pointer
    let unicode_string: UNICODE_STRING = unsafe { *unicode_string };
    let number_of_slice_elements = unicode_string.Length as usize / core::mem::size_of::<WCHAR>();
    if number_of_slice_elements == 0 || unicode_string.Buffer.is_null() {
        return String::new();
    }

    String::from_utf16_lossy(
        // SAFETY: The caller guarantees `unicode_string` is a valid pointer
        unsafe { slice::from_raw_parts(unicode_string.Buffer, number_of_slice_elements) },
    )
}

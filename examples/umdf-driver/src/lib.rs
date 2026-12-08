//! A barebones sample UMDF driver
//! Demonstrates WPP tracing

#![feature(codeview_annotation)]
#![feature(core_os)]

use DriverTracer::Keyword::*;
use wdf::{
    DeviceInit,
    Driver,
    DriverConfig,
    DriverObject,
    IRQL,
    NtResult,
    NtStatus,
    UnicodeString,
    driver_entry,
    status_codes,
    wpp_control_guids,
};
use wpp::{Level::*, trace};

extern crate alloc;

wpp_control_guids!(
    DriverTracer "584ff3b7-6c1d-4fe5-8d54-c089f8c120b8" {
        General,
        Device,
    }
);

mod device;

#[driver_entry(trace_providers(DriverTracer))]
fn driver_entry(driver_object: &mut DriverObject, registry_path: &UnicodeString) -> NtResult<()> {
    let config = DriverConfig::new(evt_device_add);
    let _driver = match Driver::create(driver_object, registry_path, config) {
        Ok(driver) => driver,
        Err(status) => {
            trace!(
                Error,
                General, "UMDF Driver entry failed with status = {}", status
            );

            return Err(status);
        }
    };

    Ok(())
}

fn evt_device_add(device_init: &mut DeviceInit) -> NtResult<()> {
    trace!(Verbose, General, "Enter evt_device_add");
    device::device_create(device_init)
}

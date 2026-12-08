//! Device creation

use crate::DriverTracer::Keyword;
use wdf::{Device, DeviceInit, NtResult};
use wpp::{Level::Verbose, trace};

pub(crate) fn device_create(device_init: &mut DeviceInit) -> NtResult<()> {
    let device = Device::create(device_init, None)?;
    trace!(Verbose, Keyword::Device, "Device created successfully");
    NtResult::Ok(())
}
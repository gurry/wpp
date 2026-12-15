// Copyright (c) Microsoft Corporation
// License: MIT OR Apache-2.0

//! Trait implemented by types that can be serialized into ETW event data.

use alloc::{boxed::Box, ffi::CString, rc::Rc, sync::Arc};
use core::ffi::CStr;

use crate::GUID;

/// A field whose WPP wire representation can be borrowed directly.
///
/// The associated constants are resolved during monomorphization, allowing
/// `codeview_annotation` to emit the concrete type name into the PDB.
///
/// The returned bytes must match [`Self::TYPE_NAME`] and [`Self::FORMAT_SPEC`].
/// Implementations may expose a stored field rather than the whole object.
/// Any implementation using raw memory must uphold Rust's slice validity
/// requirements, including never exposing uninitialized padding.
pub trait WppField {
    /// The WPP reader type used to decode this field from the event payload.
    const TYPE_NAME: &'static str;

    /// The WPP printf-style specifier used to render this field.
    const FORMAT_SPEC: &'static str;

    /// Returns the raw event data as a byte slice for ETW serialization.
    fn as_bytes(&self) -> &[u8];
}

impl<T: WppField + ?Sized> WppField for &T {
    const FORMAT_SPEC: &'static str = T::FORMAT_SPEC;
    const TYPE_NAME: &'static str = T::TYPE_NAME;

    #[inline]
    fn as_bytes(&self) -> &[u8] {
        T::as_bytes(*self)
    }
}

impl<T: WppField + ?Sized> WppField for Box<T> {
    const FORMAT_SPEC: &'static str = T::FORMAT_SPEC;
    const TYPE_NAME: &'static str = T::TYPE_NAME;

    #[inline]
    fn as_bytes(&self) -> &[u8] {
        T::as_bytes(self)
    }
}

impl<T: WppField + ?Sized> WppField for Rc<T> {
    const FORMAT_SPEC: &'static str = T::FORMAT_SPEC;
    const TYPE_NAME: &'static str = T::TYPE_NAME;

    #[inline]
    fn as_bytes(&self) -> &[u8] {
        T::as_bytes(self)
    }
}

impl<T: WppField + ?Sized> WppField for Arc<T> {
    const FORMAT_SPEC: &'static str = T::FORMAT_SPEC;
    const TYPE_NAME: &'static str = T::TYPE_NAME;

    #[inline]
    fn as_bytes(&self) -> &[u8] {
        T::as_bytes(self)
    }
}

macro_rules! impl_wpp_field {
    ($($ty:ty => ($name:literal, $format_spec:literal)),* $(,)?) => {
        $(
            impl WppField for $ty {
                const TYPE_NAME: &'static str = $name;
                const FORMAT_SPEC: &'static str = $format_spec;

                #[inline]
                fn as_bytes(&self) -> &[u8] {
                    unsafe {
                        core::slice::from_raw_parts(
                            self as *const Self as *const u8,
                            core::mem::size_of::<Self>(),
                        )
                    }
                }
            }
        )*
    };
}

// This macro implements the WppField trait for primitive types with their
// corresponding type names and format specifiers derived from defaultwpp.ini.
// There are a few differences from the actual defaultwpp.ini definitions:
//  1. The u8 type uses the !u! format specifier instead of !c! to display it as
//     an unsigned decimal value rather than a character.
//  2. The i8 type uses the !u! format specifier to display it as an unsigned
//     decimal value because there is no equivalent signed 8-bit format
//     specifier that works with all decoders. The !hhd! format specifier works
//     only with UCRT-based decoders, including modern versions of tracefmt,
//     TDH, TraceView, !wmitrace, and !wdfkd, but not with legacy msvcrt-linked
//     decoders such as rcdrkd.
impl_wpp_field! {
    i8    => ("ItemChar", "!u!"),
    u8    => ("ItemUChar", "!u!"),
    i16   => ("ItemShort", "!hd!"),
    u16   => ("ItemShort", "!hu!"),
    i32   => ("ItemLong", "!ld!"),
    u32   => ("ItemLong", "!lu!"),
    i64   => ("ItemLongLong", "!I64d!"),
    u64   => ("ItemULongLong", "!I64u!"),
    f64   => ("ItemDouble", "!s!"),
    bool  => ("ItemListByte(false,true)", "!s!"),
    usize => ("ItemULongLong", "!I64u!"), // TODO: on 32 bit machines, this will be 4 bytes, handle it accordingly
    isize => ("ItemLongLong", "!I64d!"),
}

impl WppField for CStr {
    const FORMAT_SPEC: &'static str = "!s!";
    const TYPE_NAME: &'static str = "ItemString";

    #[inline]
    fn as_bytes(&self) -> &[u8] {
        CStr::to_bytes_with_nul(self)
    }
}

impl WppField for CString {
    const FORMAT_SPEC: &'static str = "!s!";
    const TYPE_NAME: &'static str = "ItemString";

    #[inline]
    fn as_bytes(&self) -> &[u8] {
        CString::as_bytes_with_nul(self)
    }
}

/// Fixed-capacity string assembled during const evaluation for a PDB
/// annotation.
#[doc(hidden)]
pub struct AnnotationString<const CAPACITY: usize> {
    bytes: [u8; CAPACITY],
    len: usize,
}

impl<const CAPACITY: usize> AnnotationString<CAPACITY> {
    #[doc(hidden)]
    pub const fn concat(prefix: &str, value: &str, suffix: &str) -> Self {
        let mut bytes = [0; CAPACITY];
        let mut len = 0;
        let parts = [prefix.as_bytes(), value.as_bytes(), suffix.as_bytes()];
        let mut part_index = 0;

        while part_index < parts.len() {
            let part = parts[part_index];
            let mut byte_index = 0;
            while byte_index < part.len() {
                assert!(
                    len < CAPACITY,
                    "WPP annotation string exceeds its buffer capacity"
                );
                bytes[len] = part[byte_index];
                len += 1;
                byte_index += 1;
            }
            part_index += 1;
        }

        Self { bytes, len }
    }

    #[doc(hidden)]
    pub const fn concat_parts(parts: &[&str]) -> Self {
        let mut bytes = [0; CAPACITY];
        let mut len = 0;
        let mut part_index = 0;

        while part_index < parts.len() {
            let part = parts[part_index].as_bytes();
            let mut byte_index = 0;
            while byte_index < part.len() {
                assert!(
                    len < CAPACITY,
                    "WPP annotation string exceeds its buffer capacity"
                );
                bytes[len] = part[byte_index];
                len += 1;
                byte_index += 1;
            }
            part_index += 1;
        }

        Self { bytes, len }
    }

    #[doc(hidden)]
    pub const fn event_format_line(typev_name: &str, event_id: u16, format_parts: &[&str]) -> Self {
        let mut result = Self {
            bytes: [0; CAPACITY],
            len: 0,
        };

        result.push_str("#typev ");
        result.push_str(typev_name);
        result.push_byte(b' ');
        result.push_u16(event_id);
        result.push_str(" \"");

        let mut index = 0;
        while index < format_parts.len() {
            result.push_str(format_parts[index]);
            index += 1;
        }

        result
    }

    #[doc(hidden)]
    pub const fn tmf_header_line(
        decode_guid: &GUID,
        provider_name: &str,
        source_file: &str,
    ) -> Self {
        let mut result = Self {
            bytes: [0; CAPACITY],
            len: 0,
        };

        result.push_guid(decode_guid);
        result.push_byte(b' ');
        result.push_str(provider_name);
        result.push_str(" // SRC=");
        result.push_str(source_file);
        result.push_str(" MJ= MN=");

        result
    }

    const fn push_guid(&mut self, guid: &GUID) {
        self.push_hex_bytes(&guid.data1.to_be_bytes());
        self.push_byte(b'-');
        self.push_hex_bytes(&guid.data2.to_be_bytes());
        self.push_byte(b'-');
        self.push_hex_bytes(&guid.data3.to_be_bytes());
        self.push_byte(b'-');
        self.push_hex_byte(guid.data4[0]);
        self.push_hex_byte(guid.data4[1]);
        self.push_byte(b'-');
        self.push_hex_byte(guid.data4[2]);
        self.push_hex_byte(guid.data4[3]);
        self.push_hex_byte(guid.data4[4]);
        self.push_hex_byte(guid.data4[5]);
        self.push_hex_byte(guid.data4[6]);
        self.push_hex_byte(guid.data4[7]);
    }

    const fn push_hex_bytes(&mut self, bytes: &[u8]) {
        let mut index = 0;
        while index < bytes.len() {
            self.push_hex_byte(bytes[index]);
            index += 1;
        }
    }

    const fn push_hex_byte(&mut self, byte: u8) {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        self.push_byte(HEX[(byte >> 4) as usize]);
        self.push_byte(HEX[(byte & 0x0F) as usize]);
    }

    const fn push_str(&mut self, value: &str) {
        let bytes = value.as_bytes();
        let mut index = 0;
        while index < bytes.len() {
            self.push_byte(bytes[index]);
            index += 1;
        }
    }

    const fn push_byte(&mut self, value: u8) {
        assert!(
            self.len < CAPACITY,
            "WPP annotation string exceeds its buffer capacity"
        );
        self.bytes[self.len] = value;
        self.len += 1;
    }

    const fn push_u16(&mut self, value: u16) {
        let divisor = if value >= 10_000 {
            10_000
        } else if value >= 1_000 {
            1_000
        } else if value >= 100 {
            100
        } else if value >= 10 {
            10
        } else {
            1
        };
        let mut remaining = value;
        let mut current_divisor = divisor;

        loop {
            self.push_byte(b'0' + (remaining / current_divisor) as u8);
            remaining %= current_divisor;
            if current_divisor == 1 {
                break;
            }
            current_divisor /= 10;
        }
    }

    #[doc(hidden)]
    pub const fn as_str(&self) -> &str {
        let bytes = unsafe { core::slice::from_raw_parts(self.bytes.as_ptr(), self.len) };
        unsafe { core::str::from_utf8_unchecked(bytes) }
    }
}

/// Computes a decode GUID for a given module and provider combination
#[doc(hidden)]
pub const fn compute_decode_guid(module_path: &str, provider_guid: &GUID) -> GUID {
    // The GUID consists of two 64-bit hashes joined together

    // Create hash 1 from the inputs
    let mut hash = fnv1a_64(&provider_guid.data1.to_le_bytes());
    hash = fnv1a_64_update(hash, &provider_guid.data2.to_le_bytes());
    hash = fnv1a_64_update(hash, &provider_guid.data3.to_le_bytes());
    hash = fnv1a_64_update(hash, &provider_guid.data4);
    hash = fnv1a_64_update(hash, module_path.as_bytes());

    // Set first half to hash 1
    let data1 = (hash & 0xFFFF_FFFF) as u32;
    let data2 = ((hash >> 32) & 0xFFFF) as u16;
    let data3 = (((hash >> 48) & 0x0FFF) as u16) | 0x4000; // Top nibble = 0x4 indicates UUID v4

    // Create hash 2 from hash 1
    let hash2 = fnv1a_64(&hash.to_le_bytes());

    // Set second half to hash 2
    let mut data4 = hash2.to_le_bytes();
    data4[0] = (data4[0] & 0x3F) | 0x80; // Top two bits of data4[0] = 0b10 indicates RFC 4122 variant

    GUID {
        data1,
        data2,
        data3,
        data4,
    }
}

/// Computes a stable event ID from a format string and its monomorphized WPP
/// field types and format specifiers.
#[doc(hidden)]
pub const fn compute_event_id(format: &str, type_names: &[&str], format_specs: &[&str]) -> u16 {
    assert!(type_names.len() == format_specs.len());

    let mut hash = fnv1a_64(format.as_bytes());
    let mut index = 0;

    while index < type_names.len() {
        hash = fnv1a_64_update(hash, &[0]);
        hash = fnv1a_64_update(hash, type_names[index].as_bytes());
        hash = fnv1a_64_update(hash, &[0]);
        hash = fnv1a_64_update(hash, format_specs[index].as_bytes());

        index += 1;
    }

    ((hash % 65_534) + 1) as u16
}

const fn fnv1a_64(bytes: &[u8]) -> u64 {
    const FNV1A_OFFSET_BASIS: u64 = 0xCBF29CE484222325;
    fnv1a_64_update(FNV1A_OFFSET_BASIS, bytes)
}

const fn fnv1a_64_update(mut hash: u64, bytes: &[u8]) -> u64 {
    const FNV1A_PRIME: u64 = 0x100000001B3;

    let mut index = 0;
    while index < bytes.len() {
        hash ^= bytes[index] as u64;
        hash = hash.wrapping_mul(FNV1A_PRIME);
        index += 1;
    }

    hash
}

/// Converts a value into a type that implements [`WppField`].
///
/// For `&str` and `String`, this produces a null-terminated `CString`.
/// For `f32`, this produces an `f64`.
/// Types that already implement `WppField`, including references to fields,
/// pass through unchanged.
pub trait IntoWppField {
    type Output: WppField;
    fn into_wpp_field(self) -> Self::Output;
}

// TODO: Can't we directly implement WppField on &str?
impl IntoWppField for &str {
    type Output = CString;

    #[inline]
    fn into_wpp_field(self) -> CString {
        CString::new(self).unwrap_or_default()
    }
}

impl IntoWppField for alloc::string::String {
    type Output = CString;

    #[inline]
    fn into_wpp_field(self) -> CString {
        CString::new(self).unwrap_or_default()
    }
}

impl IntoWppField for f32 {
    type Output = f64;

    #[inline]
    fn into_wpp_field(self) -> f64 {
        self.into()
    }
}

impl IntoWppField for &f32 {
    type Output = f64;

    #[inline]
    fn into_wpp_field(self) -> f64 {
        (*self).into()
    }
}

impl<T: WppField> IntoWppField for T {
    type Output = Self;

    #[inline]
    fn into_wpp_field(self) -> Self::Output {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::{
        AnnotationString,
        GUID,
        IntoWppField,
        WppField,
        compute_decode_guid,
        compute_event_id,
    };

    #[test]
    fn bool_uses_wpp_item_list_format() {
        assert_eq!(<bool as WppField>::TYPE_NAME, "ItemListByte(false,true)");
        assert_eq!(<bool as WppField>::FORMAT_SPEC, "!s!");
    }

    #[test]
    fn floats_use_wpp_double_format() {
        assert_eq!(<f64 as WppField>::TYPE_NAME, "ItemDouble");
        assert_eq!(<f64 as WppField>::FORMAT_SPEC, "!s!");
        assert_eq!(3.25_f32.into_wpp_field(), 3.25_f64);
        assert_eq!((&3.25_f32).into_wpp_field(), 3.25_f64);
    }

    #[test]
    fn event_id_includes_field_types() {
        let format = "Generic values: first={}, second={}";
        let integer = compute_event_id(format, &["ItemLong", "ItemString"], &["!ld!", "!s!"]);
        let irql = compute_event_id(
            format,
            &["ItemListByte(Low,APC,DPC)", "ItemString"],
            &["!s!", "!s!"],
        );

        assert_ne!(integer, irql);
    }

    #[test]
    fn event_id_includes_format_specs() {
        let format = "value={}";
        let signed = compute_event_id(format, &["ItemLong"], &["!ld!"]);
        let unsigned = compute_event_id(format, &["ItemLong"], &["!lu!"]);

        assert_ne!(signed, unsigned);
    }

    #[test]
    fn event_format_line_contains_schema_id() {
        const LINE: AnnotationString<128> = AnnotationString::event_format_line(
            "main_rs42",
            12345,
            &["%0value=%10", "!ld!", "\" //   LEVEL=INFO"],
        );

        assert_eq!(
            LINE.as_str(),
            "#typev main_rs42 12345 \"%0value=%10!ld!\" //   LEVEL=INFO"
        );
    }

    const PROVIDER_GUID1: GUID = GUID {
        data1: 0xCB94_DEFB,
        data2: 0x592A,
        data3: 0x4509,
        data4: [0x8F, 0x2E, 0x54, 0xF2, 0x04, 0x92, 0x96, 0x69],
    };

    const PROVIDER_GUID2: GUID = GUID {
        data1: 0xA1B2_C3D4,
        data2: 0xE5F6,
        data3: 0x7890,
        data4: [0xAB, 0xCD, 0xEF, 0x12, 0x34, 0x56, 0x78, 0x90],
    };

    #[test]
    fn decode_guid_returns_same_guid_for_same_module_and_provider() {
        let a = compute_decode_guid("my_crate::device", &PROVIDER_GUID1);
        let b = compute_decode_guid("my_crate::device", &PROVIDER_GUID1);

        assert_eq!(a, b);
    }

    #[test]
    fn decode_guid_returns_different_guids_for_different_module_but_same_provider() {
        let a = compute_decode_guid("my_crate::device", &PROVIDER_GUID1);
        let b = compute_decode_guid("my_crate::queue", &PROVIDER_GUID1);

        assert_ne!(a, b);
    }

    #[test]
    fn decode_guid_returns_different_guids_for_same_module_but_different_provider() {
        let a = compute_decode_guid("my_crate::device", &PROVIDER_GUID1);
        let b = compute_decode_guid("my_crate::device", &PROVIDER_GUID2);

        assert_ne!(a, b);
    }

    #[test]
    fn decode_guid_returns_different_guids_for_different_module_and_provider() {
        let a = compute_decode_guid("my_crate::device", &PROVIDER_GUID1);
        let b = compute_decode_guid("my_crate::queue", &PROVIDER_GUID2);

        assert_ne!(a, b);
    }

    #[test]
    fn decode_guid_has_v4_and_rfc4122_variant_bits() {
        let guid = compute_decode_guid("my_crate::device", &PROVIDER_GUID1);

        assert_eq!(guid.data3 & 0xF000, 0x4000);
        assert_eq!(guid.data4[0] & 0xC0, 0x80);
    }

    #[test]
    fn tmf_header_line_formats_guid_provider_and_source_file() {
        const GUID_WITH_LEADING_ZEROS: GUID = GUID {
            data1: 0x04A0_00EF,
            data2: 0x001B,
            data3: 0x40CD,
            data4: [0x80, 0x09, 0x01, 0x23, 0x45, 0x67, 0x89, 0xAB],
        };

        const LINE: AnnotationString<128> =
            AnnotationString::tmf_header_line(&GUID_WITH_LEADING_ZEROS, "MyProvider", "device.rs");

        assert_eq!(
            LINE.as_str(),
            "04a000ef-001b-40cd-8009-0123456789ab MyProvider // SRC=device.rs MJ= MN="
        );
    }
}

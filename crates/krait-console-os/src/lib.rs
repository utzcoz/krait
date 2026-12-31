// SPDX-License-Identifier: GPL-3.0-only
#![allow(
    non_camel_case_types,
    non_snake_case,
    clippy::missing_safety_doc,
    clippy::too_many_arguments
)]

pub mod acp;
pub mod app_crt_x;
pub mod combase_x;
pub mod crypto_net_x;
pub mod d3d11_x;
pub mod diagnostics;
pub mod dxcompiler_xs;
pub mod dxgi_x;
pub mod media_audio_x;
pub mod ws2_32_x;

pub use acp::*;
pub use app_crt_x::*;
pub use combase_x::*;
pub use crypto_net_x::*;
pub use d3d11_x::*;
pub use diagnostics::*;
pub use dxcompiler_xs::*;
pub use dxgi_x::*;
pub use media_audio_x::*;
pub use ws2_32_x::*;

pub const S_OK: i32 = 0;
pub const S_FALSE: i32 = 1;
pub const E_NOTIMPL: i32 = 0x8000_4001u32 as i32;
pub const E_NOINTERFACE: i32 = 0x8000_4002u32 as i32;
pub const E_POINTER: i32 = 0x8000_4003u32 as i32;
pub const E_INVALIDARG: i32 = 0x8007_0057u32 as i32;
pub const E_OUTOFMEMORY: i32 = 0x8007_000Eu32 as i32;
pub const E_FAIL: i32 = 0x8000_4005u32 as i32;
pub const CLASS_E_CLASSNOTAVAILABLE: i32 = 0x8004_0111u32 as i32;

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Guid {
    pub data1: u32,
    pub data2: u16,
    pub data3: u16,
    pub data4: [u8; 8],
}

impl Guid {
    pub const fn new(data1: u32, data2: u16, data3: u16, data4: [u8; 8]) -> Self {
        Self {
            data1,
            data2,
            data3,
            data4,
        }
    }
}

pub const IID_IUNKNOWN: Guid = Guid::new(
    0x0000_0000,
    0x0000,
    0x0000,
    [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
);

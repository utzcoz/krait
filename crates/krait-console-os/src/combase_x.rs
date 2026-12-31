// SPDX-License-Identifier: GPL-3.0-only

use crate::{
    Guid, CLASS_E_CLASSNOTAVAILABLE, E_INVALIDARG, E_NOTIMPL, E_OUTOFMEMORY, E_POINTER, S_OK,
};
use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

pub const HSTRING_REF_FLAG: u32 = 1;

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct HStringHeader {
    pub flags: u32,
    pub length: u32,
    pub padding1: u32,
    pub padding2: u32,
    pub data: *const u16,
}

const _: () = assert!(core::mem::size_of::<HStringHeader>() == 24);

#[repr(C)]
struct HStringObj {
    header: HStringHeader,
    ref_count: AtomicU32,
    buf_ptr: *mut u16,
    buf_cap: usize,
}

impl Drop for HStringObj {
    fn drop(&mut self) {
        if !self.buf_ptr.is_null() && self.buf_cap > 0 {
            unsafe {
                drop(Vec::from_raw_parts(
                    self.buf_ptr,
                    self.buf_cap,
                    self.buf_cap,
                ));
            }
        }
    }
}

static COM_INIT_COUNT: AtomicU32 = AtomicU32::new(0);
static MTA_USAGE_COUNT: AtomicU32 = AtomicU32::new(0);
static GUID_SEQ: AtomicU64 = AtomicU64::new(1);

unsafe fn make_hstring(slice: &[u16]) -> *mut c_void {
    let mut data = Vec::with_capacity(slice.len() + 1);
    data.extend_from_slice(slice);
    data.push(0);
    let cap = data.len();
    let ptr = data.as_mut_ptr();
    std::mem::forget(data);
    Box::into_raw(Box::new(HStringObj {
        header: HStringHeader {
            flags: 0,
            length: slice.len() as u32,
            padding1: 0,
            padding2: 0,
            data: ptr,
        },
        ref_count: AtomicU32::new(1),
        buf_ptr: ptr,
        buf_cap: cap,
    }))
    .cast()
}

#[no_mangle]
pub unsafe extern "win64" fn CoInitializeEx(_reserved: *mut c_void, _coinit: u32) -> i32 {
    COM_INIT_COUNT.fetch_add(1, Ordering::Relaxed);
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn CoUninitialize() {
    let _ = COM_INIT_COUNT.try_update(Ordering::Relaxed, Ordering::Relaxed, |v| v.checked_sub(1));
}

#[no_mangle]
pub unsafe extern "win64" fn CoCreateInstance(
    _rclsid: *const Guid,
    _outer: *mut c_void,
    _clsctx: u32,
    _riid: *const Guid,
    out_ppv: *mut *mut c_void,
) -> i32 {
    if out_ppv.is_null() {
        return E_POINTER;
    }
    *out_ppv = std::ptr::null_mut();
    CLASS_E_CLASSNOTAVAILABLE
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct MultiQi {
    pub p_iid: *const Guid,
    pub p_itf: *mut c_void,
    pub hr: i32,
    pub _pad: u32,
}

const _: () = assert!(core::mem::size_of::<MultiQi>() == 24);

#[no_mangle]
pub unsafe extern "win64" fn CoCreateInstanceFromApp(
    _rclsid: *const Guid,
    _outer: *mut c_void,
    _clsctx: u32,
    _reserved: *mut c_void,
    count: u32,
    results: *mut MultiQi,
) -> i32 {
    if count == 0 || results.is_null() {
        return E_INVALIDARG;
    }
    let slice = std::slice::from_raw_parts_mut(results, count as usize);
    for entry in slice {
        entry.p_itf = std::ptr::null_mut();
        entry.hr = CLASS_E_CLASSNOTAVAILABLE;
    }
    CLASS_E_CLASSNOTAVAILABLE
}

#[no_mangle]
pub unsafe extern "win64" fn CoGetClassObject(
    _rclsid: *const Guid,
    _clsctx: u32,
    _server_info: *mut c_void,
    _riid: *const Guid,
    out_ppv: *mut *mut c_void,
) -> i32 {
    if out_ppv.is_null() {
        return E_POINTER;
    }
    *out_ppv = std::ptr::null_mut();
    CLASS_E_CLASSNOTAVAILABLE
}

#[no_mangle]
pub unsafe extern "win64" fn CoTaskMemAlloc(bytes: usize) -> *mut c_void {
    libc::calloc(1, bytes.max(1))
}

#[no_mangle]
pub unsafe extern "win64" fn CoTaskMemRealloc(ptr: *mut c_void, bytes: usize) -> *mut c_void {
    if ptr.is_null() {
        CoTaskMemAlloc(bytes)
    } else if bytes == 0 {
        libc::free(ptr);
        std::ptr::null_mut()
    } else {
        libc::realloc(ptr, bytes)
    }
}

#[no_mangle]
pub unsafe extern "win64" fn CoTaskMemFree(ptr: *mut c_void) {
    if !ptr.is_null() {
        libc::free(ptr);
    }
}

#[no_mangle]
pub unsafe extern "win64" fn CoCreateGuid(out_guid: *mut Guid) -> i32 {
    if out_guid.is_null() {
        return E_POINTER;
    }
    let s = GUID_SEQ.fetch_add(1, Ordering::Relaxed);
    *out_guid = Guid::new(
        (s & 0xFFFF_FFFF) as u32,
        ((s >> 32) & 0xFFFF) as u16,
        0x4000 | (((s >> 48) & 0x0FFF) as u16),
        [
            0x80,
            0x4B,
            0x52,
            0x41,
            0x49,
            0x54,
            ((s >> 8) & 0xFF) as u8,
            (s & 0xFF) as u8,
        ],
    );
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn CoCreateFreeThreadedMarshaler(
    _outer: *mut c_void,
    out_marshaler: *mut *mut c_void,
) -> i32 {
    if out_marshaler.is_null() {
        return E_POINTER;
    }
    *out_marshaler = std::ptr::null_mut();
    E_NOTIMPL
}

#[no_mangle]
pub unsafe extern "win64" fn CoGetApartmentType(
    out_type: *mut u32,
    out_qualifier: *mut u32,
) -> i32 {
    if out_type.is_null() || out_qualifier.is_null() {
        return E_POINTER;
    }
    *out_type = 1; // APTTYPE_MTA
    *out_qualifier = 0;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn CoGetContextToken(out_token: *mut usize) -> i32 {
    if out_token.is_null() {
        return E_POINTER;
    }
    *out_token = 1;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn CoIncrementMTAUsage(out_cookie: *mut *mut c_void) -> i32 {
    if out_cookie.is_null() {
        return E_POINTER;
    }
    let c = MTA_USAGE_COUNT.fetch_add(1, Ordering::Relaxed) + 1;
    *out_cookie = c as usize as *mut c_void;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn CoDecrementMTAUsage(_cookie: *mut c_void) -> i32 {
    let _ = MTA_USAGE_COUNT.try_update(Ordering::Relaxed, Ordering::Relaxed, |v| v.checked_sub(1));
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn RoInitialize(_init_type: u32) -> i32 {
    CoInitializeEx(std::ptr::null_mut(), 0)
}

#[no_mangle]
pub unsafe extern "win64" fn RoUninitialize() {
    CoUninitialize();
}

#[no_mangle]
pub unsafe extern "win64" fn RoActivateInstance(
    _class_id: *mut c_void,
    out_instance: *mut *mut c_void,
) -> i32 {
    if out_instance.is_null() {
        return E_POINTER;
    }
    *out_instance = std::ptr::null_mut();
    CLASS_E_CLASSNOTAVAILABLE
}

#[no_mangle]
pub unsafe extern "win64" fn RoGetActivationFactory(
    _class_id: *mut c_void,
    _iid: *const Guid,
    out_factory: *mut *mut c_void,
) -> i32 {
    if out_factory.is_null() {
        return E_POINTER;
    }
    *out_factory = std::ptr::null_mut();
    CLASS_E_CLASSNOTAVAILABLE
}

#[no_mangle]
pub unsafe extern "win64" fn WindowsCreateString(
    source_string: *const u16,
    length: u32,
    out_string: *mut *mut c_void,
) -> i32 {
    if out_string.is_null() {
        return E_POINTER;
    }
    if length == 0 {
        *out_string = std::ptr::null_mut();
        return S_OK;
    }
    if source_string.is_null() {
        return E_INVALIDARG;
    }
    let slice = std::slice::from_raw_parts(source_string, length as usize);
    *out_string = make_hstring(slice);
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn WindowsCreateStringReference(
    source_string: *const u16,
    length: u32,
    header: *mut c_void,
    out_string: *mut *mut c_void,
) -> i32 {
    if out_string.is_null() {
        return E_POINTER;
    }
    *out_string = std::ptr::null_mut();
    if length == 0 {
        return S_OK;
    }
    if source_string.is_null() {
        return E_INVALIDARG;
    }
    if header.is_null() {
        return WindowsCreateString(source_string, length, out_string);
    }
    if !(length as usize)
        .checked_add(1)
        .and_then(|v| v.checked_mul(2))
        .is_some_and(|b| b <= isize::MAX as usize)
    {
        return E_INVALIDARG;
    }
    if *source_string.add(length as usize) != 0 {
        return E_INVALIDARG;
    }
    let hdr = &mut *header.cast::<HStringHeader>();
    *hdr = HStringHeader {
        flags: HSTRING_REF_FLAG,
        length,
        padding1: 0,
        padding2: 0,
        data: source_string,
    };
    *out_string = header;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn WindowsDeleteString(hstring: *mut c_void) -> i32 {
    if hstring.is_null() {
        return S_OK;
    }
    let hdr = &*(hstring as *const HStringHeader);
    if (hdr.flags & HSTRING_REF_FLAG) != 0 {
        return S_OK;
    }
    let obj = &*(hstring as *const HStringObj);
    if obj.ref_count.fetch_sub(1, Ordering::AcqRel) == 1 {
        let _ = Box::from_raw(hstring as *mut HStringObj);
    }
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn WindowsDuplicateString(
    hstring: *mut c_void,
    out_string: *mut *mut c_void,
) -> i32 {
    if out_string.is_null() {
        return E_POINTER;
    }
    if hstring.is_null() {
        *out_string = std::ptr::null_mut();
        return S_OK;
    }
    let hdr = &*(hstring as *const HStringHeader);
    if (hdr.flags & HSTRING_REF_FLAG) != 0 {
        let slice = if hdr.length == 0 || hdr.data.is_null() {
            &[][..]
        } else {
            std::slice::from_raw_parts(hdr.data, hdr.length as usize)
        };
        *out_string = if slice.is_empty() {
            std::ptr::null_mut()
        } else {
            make_hstring(slice)
        };
        return S_OK;
    }
    let obj = &*(hstring as *const HStringObj);
    obj.ref_count.fetch_add(1, Ordering::Relaxed);
    *out_string = hstring;
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn WindowsGetStringRawBuffer(
    hstring: *mut c_void,
    out_length: *mut u32,
) -> *const u16 {
    static EMPTY: [u16; 1] = [0];
    if hstring.is_null() {
        if !out_length.is_null() {
            *out_length = 0;
        }
        return EMPTY.as_ptr();
    }
    let hdr = &*(hstring as *const HStringHeader);
    if !out_length.is_null() {
        *out_length = hdr.length;
    }
    if hdr.data.is_null() {
        EMPTY.as_ptr()
    } else {
        hdr.data
    }
}

#[no_mangle]
pub unsafe extern "win64" fn WindowsGetStringLen(hstring: *mut c_void) -> u32 {
    if hstring.is_null() {
        return 0;
    }
    (*(hstring as *const HStringHeader)).length
}

#[no_mangle]
pub unsafe extern "win64" fn WindowsIsStringEmpty(hstring: *mut c_void) -> u8 {
    u8::from(WindowsGetStringLen(hstring) == 0)
}

#[no_mangle]
pub unsafe extern "win64" fn WindowsCompareStringOrdinal(
    s1: *mut c_void,
    s2: *mut c_void,
    out_result: *mut i32,
) -> i32 {
    if out_result.is_null() {
        return E_POINTER;
    }
    let (mut l1, mut l2) = (0u32, 0u32);
    let p1 = WindowsGetStringRawBuffer(s1, &mut l1);
    let p2 = WindowsGetStringRawBuffer(s2, &mut l2);
    let a = std::slice::from_raw_parts(p1, l1 as usize);
    let b = std::slice::from_raw_parts(p2, l2 as usize);
    *out_result = match a.cmp(b) {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    };
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn WindowsConcatString(
    s1: *mut c_void,
    s2: *mut c_void,
    out_string: *mut *mut c_void,
) -> i32 {
    if out_string.is_null() {
        return E_POINTER;
    }
    let (mut l1, mut l2) = (0u32, 0u32);
    let p1 = WindowsGetStringRawBuffer(s1, &mut l1);
    let p2 = WindowsGetStringRawBuffer(s2, &mut l2);
    let Some(total) = (l1 as usize).checked_add(l2 as usize) else {
        return E_OUTOFMEMORY;
    };
    if total > u32::MAX as usize {
        return E_OUTOFMEMORY;
    }
    let mut joined = Vec::with_capacity(total);
    joined.extend_from_slice(std::slice::from_raw_parts(p1, l1 as usize));
    joined.extend_from_slice(std::slice::from_raw_parts(p2, l2 as usize));
    *out_string = if joined.is_empty() {
        std::ptr::null_mut()
    } else {
        make_hstring(&joined)
    };
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn WindowsSubstring(
    hstring: *mut c_void,
    start_index: u32,
    out_string: *mut *mut c_void,
) -> i32 {
    if out_string.is_null() {
        return E_POINTER;
    }
    let mut len = 0u32;
    let p = WindowsGetStringRawBuffer(hstring, &mut len);
    if start_index > len {
        return E_INVALIDARG;
    }
    let slice =
        std::slice::from_raw_parts(p.add(start_index as usize), (len - start_index) as usize);
    *out_string = if slice.is_empty() {
        std::ptr::null_mut()
    } else {
        make_hstring(slice)
    };
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn StringFromGUID2(
    guid: *const Guid,
    out_buf: *mut u16,
    cch_max: i32,
) -> i32 {
    if guid.is_null() || out_buf.is_null() || cch_max < 39 {
        return 0;
    }
    let g = *guid;
    let formatted = format!(
        "{{{:08X}-{:04X}-{:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}",
        g.data1,
        g.data2,
        g.data3,
        g.data4[0],
        g.data4[1],
        g.data4[2],
        g.data4[3],
        g.data4[4],
        g.data4[5],
        g.data4[6],
        g.data4[7]
    );
    let mut i = 0usize;
    for u in formatted.encode_utf16() {
        *out_buf.add(i) = u;
        i += 1;
    }
    *out_buf.add(i) = 0;
    (i + 1) as i32
}

#[no_mangle]
pub unsafe extern "win64" fn CLSIDFromString(text: *const u16, out_guid: *mut Guid) -> i32 {
    if text.is_null() || out_guid.is_null() {
        return E_INVALIDARG;
    }
    let mut len = 0usize;
    while len < 64 && *text.add(len) != 0 {
        len += 1;
    }
    let s = String::from_utf16_lossy(std::slice::from_raw_parts(text, len));
    let hex: String = s.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    if hex.len() != 32 {
        return E_INVALIDARG;
    }
    let d1 = u32::from_str_radix(&hex[0..8], 16).unwrap_or(0);
    let d2 = u16::from_str_radix(&hex[8..12], 16).unwrap_or(0);
    let d3 = u16::from_str_radix(&hex[12..16], 16).unwrap_or(0);
    let mut d4 = [0u8; 8];
    for (i, slot) in d4.iter_mut().enumerate() {
        *slot = u8::from_str_radix(&hex[16 + i * 2..18 + i * 2], 16).unwrap_or(0);
    }
    *out_guid = Guid::new(d1, d2, d3, d4);
    S_OK
}

#[no_mangle]
pub unsafe extern "win64" fn IIDFromString(text: *const u16, out_guid: *mut Guid) -> i32 {
    CLSIDFromString(text, out_guid)
}

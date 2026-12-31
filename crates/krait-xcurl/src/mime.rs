// SPDX-License-Identifier: GPL-3.0-only

use crate::{
    KraitCurlReadFn, KraitCurlSlist, CURLE_ABORTED_BY_CALLBACK, CURLE_BAD_FUNCTION_ARGUMENT,
    CURLE_READ_ERROR, CURL_READFUNC_ABORT,
};
use std::ffi::{c_char, c_int, c_void, CStr};
use std::fs;
use std::ptr;

pub const CURL_ZERO_TERMINATED: usize = usize::MAX;

pub const CURLFORM_COPYNAME: c_int = 1;
pub const CURLFORM_PTRNAME: c_int = 2;
pub const CURLFORM_NAMELENGTH: c_int = 3;
pub const CURLFORM_COPYCONTENTS: c_int = 4;
pub const CURLFORM_PTRCONTENTS: c_int = 5;
pub const CURLFORM_CONTENTSLENGTH: c_int = 6;
pub const CURLFORM_FILECONTENT: c_int = 7;
pub const CURLFORM_ARRAY: c_int = 8;
pub const CURLFORM_FILE: c_int = 10;
pub const CURLFORM_CONTENTTYPE: c_int = 14;
pub const CURLFORM_CONTENTLEN: c_int = 15;
pub const CURLFORM_FILENAME: c_int = 16;
pub const CURLFORM_END: c_int = 17;

const HTTPPOST_EXPLICIT_NAMELEN: i32 = 1 << 29;
const HTTPPOST_EXPLICIT_CONTENTSLEN: i32 = 1 << 30;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct CurlForms {
    pub option: c_int,
    pub _pad: c_int,
    pub value: *const c_char,
}

pub type CurlMimeFreeFn = extern "win64" fn(arg: *mut c_void);
pub type CurlFormGetCb =
    extern "win64" fn(arg: *mut c_void, buf: *const c_char, len: usize) -> usize;

pub struct CurlMimePartObj {
    pub name: Option<String>,
    pub filename: Option<String>,
    pub content_type: Option<String>,
    pub encoder: Option<String>,
    pub headers: Vec<String>,
    pub data: Vec<u8>,
    pub file_path: Option<String>,
    pub read_cb: Option<KraitCurlReadFn>,
    pub read_arg: *mut c_void,
    pub read_size: usize,
    pub free_cb: Option<CurlMimeFreeFn>,
    pub subparts: *mut CurlMimeObj,
}

unsafe impl Send for CurlMimePartObj {}

impl Default for CurlMimePartObj {
    fn default() -> Self {
        Self {
            name: None,
            filename: None,
            content_type: None,
            encoder: None,
            headers: Vec::new(),
            data: Vec::new(),
            file_path: None,
            read_cb: None,
            read_arg: ptr::null_mut(),
            read_size: 0,
            free_cb: None,
            subparts: ptr::null_mut(),
        }
    }
}

impl Drop for CurlMimePartObj {
    fn drop(&mut self) {
        if let Some(f) = self.free_cb.take() {
            f(self.read_arg);
        }
        if !self.subparts.is_null() {
            unsafe {
                drop(Box::from_raw(self.subparts));
            }
            self.subparts = ptr::null_mut();
        }
    }
}

pub struct CurlMimeObj {
    pub parts: Vec<Box<CurlMimePartObj>>,
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0];
        let b1 = if chunk.len() > 1 { chunk[1] } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] } else { 0 };
        let n = (u32::from(b0) << 16) | (u32::from(b1) << 8) | u32::from(b2);
        out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 0x3F) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 0x3F) as usize] as char
        } else {
            '='
        });
    }
    out
}

fn sanitize_header_token(s: &str) -> String {
    s.chars()
        .filter(|&c| c != '\r' && c != '\n' && c != '\0')
        .collect()
}

fn quoted_printable_encode(input: &[u8]) -> Vec<u8> {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = Vec::with_capacity(input.len());
    let mut col = 0usize;
    for &b in input {
        let needs_enc = b == b'=' || b == b'\r' || b == b'\n' || !(0x20..=0x7E).contains(&b);
        let tok_len = if needs_enc { 3 } else { 1 };
        if col + tok_len >= 75 {
            out.extend_from_slice(b"=\r\n");
            col = 0;
        }
        if needs_enc {
            out.push(b'=');
            out.push(HEX[(b >> 4) as usize]);
            out.push(HEX[(b & 0x0F) as usize]);
        } else {
            out.push(b);
        }
        col += tok_len;
    }
    out
}

fn mime_contains_part(mime: *const CurlMimeObj, target: *const CurlMimePartObj) -> bool {
    if mime.is_null() {
        return false;
    }
    let m = unsafe { &*mime };
    for part in &m.parts {
        let p_ptr: *const CurlMimePartObj = &**part;
        if p_ptr == target {
            return true;
        }
        if mime_contains_part(part.subparts, target) {
            return true;
        }
    }
    false
}

fn invoke_and_clear_free_cb(part: &mut CurlMimePartObj) {
    if let Some(f) = part.free_cb.take() {
        let arg = part.read_arg;
        part.read_arg = ptr::null_mut();
        f(arg);
    }
}

impl CurlMimeObj {
    pub fn encode_multipart(&self, boundary: &str) -> Result<Vec<u8>, c_int> {
        let mut out = Vec::new();
        for part in &self.parts {
            out.extend_from_slice(b"--");
            out.extend_from_slice(boundary.as_bytes());
            out.extend_from_slice(b"\r\n");

            if let Some(ref name) = part.name {
                let mut disp = format!(
                    "Content-Disposition: form-data; name=\"{}\"",
                    sanitize_header_token(name)
                );
                if let Some(ref fname) = part.filename {
                    disp.push_str(&format!("; filename=\"{}\"", sanitize_header_token(fname)));
                }
                disp.push_str("\r\n");
                out.extend_from_slice(disp.as_bytes());
            }

            if !part.subparts.is_null() {
                let sub_boundary = format!("{boundary}_sub");
                out.extend_from_slice(
                    format!("Content-Type: multipart/mixed; boundary={sub_boundary}\r\n\r\n")
                        .as_bytes(),
                );
                let sub = unsafe { &*part.subparts };
                out.extend_from_slice(&sub.encode_multipart(&sub_boundary)?);
                out.extend_from_slice(b"\r\n");
                continue;
            }

            if let Some(ref ct) = part.content_type {
                out.extend_from_slice(
                    format!("Content-Type: {}\r\n", sanitize_header_token(ct)).as_bytes(),
                );
            }
            if let Some(ref enc) = part.encoder {
                out.extend_from_slice(
                    format!(
                        "Content-Transfer-Encoding: {}\r\n",
                        sanitize_header_token(enc)
                    )
                    .as_bytes(),
                );
            }
            for h in &part.headers {
                out.extend_from_slice(sanitize_header_token(h).as_bytes());
                out.extend_from_slice(b"\r\n");
            }
            out.extend_from_slice(b"\r\n");

            let raw_bytes = if let Some(ref fp) = part.file_path {
                fs::read(fp).map_err(|_| CURLE_READ_ERROR)?
            } else if let Some(cb) = part.read_cb {
                let mut collected = Vec::new();
                let mut tmp = [0u8; 4096];
                loop {
                    let n = cb(
                        tmp.as_mut_ptr().cast::<c_char>(),
                        1,
                        tmp.len(),
                        part.read_arg,
                    );
                    if n == 0 {
                        break;
                    }
                    if n == CURL_READFUNC_ABORT {
                        return Err(CURLE_ABORTED_BY_CALLBACK);
                    }
                    if n >= 0x1000_0000 {
                        return Err(CURLE_READ_ERROR);
                    }
                    let take = n.min(tmp.len());
                    collected.extend_from_slice(&tmp[..take]);
                    if part.read_size > 0 && collected.len() >= part.read_size {
                        collected.truncate(part.read_size);
                        break;
                    }
                }
                collected
            } else {
                part.data.clone()
            };

            if part
                .encoder
                .as_deref()
                .is_some_and(|e| e.eq_ignore_ascii_case("base64"))
            {
                out.extend_from_slice(base64_encode(&raw_bytes).as_bytes());
            } else if part
                .encoder
                .as_deref()
                .is_some_and(|e| e.eq_ignore_ascii_case("quoted-printable"))
            {
                out.extend_from_slice(&quoted_printable_encode(&raw_bytes));
            } else {
                out.extend_from_slice(&raw_bytes);
            }
            out.extend_from_slice(b"\r\n");
        }
        out.extend_from_slice(b"--");
        out.extend_from_slice(boundary.as_bytes());
        out.extend_from_slice(b"--\r\n");
        Ok(out)
    }
}

#[repr(C)]
pub struct CurlHttpPost {
    pub next: *mut CurlHttpPost,
    pub name: *mut c_char,
    pub namelength: i32,
    pub contents: *mut c_char,
    pub contentslength: i32,
    pub buffer: *mut c_char,
    pub bufferlength: i32,
    pub contenttype: *mut c_char,
    pub contentheader: *mut KraitCurlSlist,
    pub more: *mut CurlHttpPost,
    pub flags: i32,
    pub showfilename: *mut c_char,
    pub userp: *mut c_void,
    pub contentlen: i64,
}

unsafe fn copy_optional_cstr(ptr_val: *const c_char, len_hint: Option<usize>) -> Option<String> {
    if ptr_val.is_null() {
        return None;
    }
    if let Some(len) = len_hint {
        let slice = core::slice::from_raw_parts(ptr_val.cast::<u8>(), len);
        Some(String::from_utf8_lossy(slice).into_owned())
    } else {
        Some(CStr::from_ptr(ptr_val).to_string_lossy().into_owned())
    }
}

pub unsafe fn encode_httppost(
    mut cur: *const CurlHttpPost,
    boundary: &str,
) -> Result<Vec<u8>, c_int> {
    let mut mime = CurlMimeObj { parts: Vec::new() };
    while !cur.is_null() {
        let p = &*cur;
        let mut part = Box::new(CurlMimePartObj::default());
        let name_len = if p.namelength > 0 {
            Some(p.namelength as usize)
        } else if (p.flags & HTTPPOST_EXPLICIT_NAMELEN) != 0 && p.namelength == 0 {
            Some(0)
        } else {
            None
        };
        part.name = copy_optional_cstr(p.name, name_len);
        part.filename = copy_optional_cstr(p.showfilename, None);
        part.content_type = copy_optional_cstr(p.contenttype, None);
        if !p.contents.is_null() {
            let n = if p.contentlen > 0 {
                p.contentlen as usize
            } else if p.contentslength > 0 {
                p.contentslength as usize
            } else if (p.flags & HTTPPOST_EXPLICIT_CONTENTSLEN) != 0 && p.contentslength == 0 {
                0
            } else {
                CStr::from_ptr(p.contents).to_bytes().len()
            };
            part.data = core::slice::from_raw_parts(p.contents.cast::<u8>(), n).to_vec();
        }
        mime.parts.push(part);
        cur = p.next;
    }
    mime.encode_multipart(boundary)
}

#[no_mangle]
pub unsafe extern "win64" fn curl_mime_init(_easy: *mut c_void) -> *mut CurlMimeObj {
    Box::into_raw(Box::new(CurlMimeObj { parts: Vec::new() }))
}

#[no_mangle]
pub unsafe extern "win64" fn curl_mime_free(mime: *mut CurlMimeObj) {
    if !mime.is_null() {
        drop(Box::from_raw(mime));
    }
}

#[no_mangle]
pub unsafe extern "win64" fn curl_mime_addpart(mime: *mut CurlMimeObj) -> *mut CurlMimePartObj {
    if mime.is_null() {
        return ptr::null_mut();
    }
    let part = Box::new(CurlMimePartObj::default());
    let raw: *mut CurlMimePartObj = (&*part as *const CurlMimePartObj).cast_mut();
    (*mime).parts.push(part);
    raw
}

#[no_mangle]
pub unsafe extern "win64" fn curl_mime_name(
    part: *mut CurlMimePartObj,
    name: *const c_char,
) -> c_int {
    if part.is_null() {
        return 43;
    }
    (*part).name = copy_optional_cstr(name, None);
    0
}

#[no_mangle]
pub unsafe extern "win64" fn curl_mime_filename(
    part: *mut CurlMimePartObj,
    filename: *const c_char,
) -> c_int {
    if part.is_null() {
        return 43;
    }
    (*part).filename = copy_optional_cstr(filename, None);
    0
}

#[no_mangle]
pub unsafe extern "win64" fn curl_mime_type(
    part: *mut CurlMimePartObj,
    mimetype: *const c_char,
) -> c_int {
    if part.is_null() {
        return 43;
    }
    (*part).content_type = copy_optional_cstr(mimetype, None);
    0
}

#[no_mangle]
pub unsafe extern "win64" fn curl_mime_encoder(
    part: *mut CurlMimePartObj,
    encoding: *const c_char,
) -> c_int {
    if part.is_null() {
        return 43;
    }
    let enc = copy_optional_cstr(encoding, None);
    if let Some(ref e) = enc {
        let lower = e.to_ascii_lowercase();
        if !matches!(
            lower.as_str(),
            "binary" | "8bit" | "7bit" | "base64" | "quoted-printable"
        ) {
            return 43;
        }
    }
    (*part).encoder = enc;
    0
}

#[no_mangle]
pub unsafe extern "win64" fn curl_mime_data(
    part: *mut CurlMimePartObj,
    data: *const c_char,
    datasize: usize,
) -> c_int {
    if part.is_null() {
        return CURLE_BAD_FUNCTION_ARGUMENT;
    }
    let p = &mut *part;
    invoke_and_clear_free_cb(p);
    p.file_path = None;
    p.read_cb = None;
    if data.is_null() {
        p.data.clear();
        return 0;
    }
    let len = if datasize == CURL_ZERO_TERMINATED {
        CStr::from_ptr(data).to_bytes().len()
    } else {
        datasize
    };
    p.data = core::slice::from_raw_parts(data.cast::<u8>(), len).to_vec();
    0
}

#[no_mangle]
pub unsafe extern "win64" fn curl_mime_data_cb(
    part: *mut CurlMimePartObj,
    datasize: i64,
    readfunc: Option<KraitCurlReadFn>,
    _seekfunc: *const c_void,
    freefunc: Option<CurlMimeFreeFn>,
    arg: *mut c_void,
) -> c_int {
    if part.is_null() {
        return CURLE_BAD_FUNCTION_ARGUMENT;
    }
    let p = &mut *part;
    invoke_and_clear_free_cb(p);
    p.data.clear();
    p.file_path = None;
    p.read_cb = readfunc;
    p.read_arg = arg;
    p.read_size = if datasize > 0 { datasize as usize } else { 0 };
    p.free_cb = freefunc;
    0
}

#[no_mangle]
pub unsafe extern "win64" fn curl_mime_filedata(
    part: *mut CurlMimePartObj,
    filename: *const c_char,
) -> c_int {
    if part.is_null() {
        return CURLE_BAD_FUNCTION_ARGUMENT;
    }
    let p = &mut *part;
    invoke_and_clear_free_cb(p);
    p.read_cb = None;
    let Some(path) = copy_optional_cstr(filename, None) else {
        p.file_path = None;
        return 0;
    };
    if p.filename.is_none() {
        let base = std::path::Path::new(&path)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&path)
            .to_owned();
        p.filename = Some(base);
    }
    p.file_path = Some(path);
    0
}

#[no_mangle]
pub unsafe extern "win64" fn curl_mime_headers(
    part: *mut CurlMimePartObj,
    headers: *mut KraitCurlSlist,
    take_ownership: c_int,
) -> c_int {
    if part.is_null() {
        return 43;
    }
    (*part).headers.clear();
    let mut cur = headers;
    while !cur.is_null() {
        if !(*cur).data.is_null() {
            (*part)
                .headers
                .push(CStr::from_ptr((*cur).data).to_string_lossy().into_owned());
        }
        cur = (*cur).next;
    }
    if take_ownership != 0 && !headers.is_null() {
        crate::curl_slist_free_all(headers);
    }
    0
}

#[no_mangle]
pub unsafe extern "win64" fn curl_mime_subparts(
    part: *mut CurlMimePartObj,
    subparts: *mut CurlMimeObj,
) -> c_int {
    if part.is_null() {
        return CURLE_BAD_FUNCTION_ARGUMENT;
    }
    if (*part).subparts == subparts {
        return 0;
    }
    if !subparts.is_null() && mime_contains_part(subparts, part) {
        return CURLE_BAD_FUNCTION_ARGUMENT;
    }
    if !(*part).subparts.is_null() {
        drop(Box::from_raw((*part).subparts));
    }
    (*part).subparts = subparts;
    0
}

#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "win64" fn curl_formadd(
    httppost: *mut *mut CurlHttpPost,
    last_post: *mut *mut CurlHttpPost,
    k1: c_int,
    v1: usize,
    k2: c_int,
    v2: usize,
    k3: c_int,
    v3: usize,
    k4: c_int,
    v4: usize,
) -> c_int {
    if httppost.is_null() || last_post.is_null() {
        return 5;
    }
    let mut node = Box::new(CurlHttpPost {
        next: ptr::null_mut(),
        name: ptr::null_mut(),
        namelength: 0,
        contents: ptr::null_mut(),
        contentslength: 0,
        buffer: ptr::null_mut(),
        bufferlength: 0,
        contenttype: ptr::null_mut(),
        contentheader: ptr::null_mut(),
        more: ptr::null_mut(),
        flags: 0,
        showfilename: ptr::null_mut(),
        userp: ptr::null_mut(),
        contentlen: 0,
    });

    let raw_pairs = [(k1, v1), (k2, v2), (k3, v3), (k4, v4)];
    let mut pairs = Vec::with_capacity(8);
    for (k, v) in raw_pairs {
        if k == CURLFORM_END {
            break;
        }
        if k == CURLFORM_ARRAY {
            let mut arr = v as *const CurlForms;
            let mut limit = 0usize;
            while !arr.is_null() && limit < 256 {
                let entry = *arr;
                if entry.option == CURLFORM_END {
                    break;
                }
                pairs.push((entry.option, entry.value as usize));
                arr = arr.add(1);
                limit += 1;
            }
            continue;
        }
        pairs.push((k, v));
    }

    let mut name_ptr: *const c_char = ptr::null();
    let mut name_len: Option<usize> = None;
    let mut contents_ptr: *const c_char = ptr::null();
    let mut contents_len: Option<usize> = None;
    let mut content_type_ptr: *const c_char = ptr::null();
    let mut filename_ptr: *const c_char = ptr::null();
    let mut file_path_ptr: *const c_char = ptr::null();
    let mut file_content_ptr: *const c_char = ptr::null();

    for (k, v) in pairs {
        match k {
            CURLFORM_COPYNAME | CURLFORM_PTRNAME if v != 0 => name_ptr = v as *const c_char,
            CURLFORM_NAMELENGTH => {
                let len = v as i32;
                if len >= 0 {
                    name_len = Some(len as usize);
                }
            }
            CURLFORM_COPYCONTENTS | CURLFORM_PTRCONTENTS if v != 0 => {
                contents_ptr = v as *const c_char;
            }
            CURLFORM_CONTENTSLENGTH => {
                let len = v as i32;
                if len >= 0 {
                    contents_len = Some(len as usize);
                }
            }
            CURLFORM_CONTENTLEN => {
                let len = v as i64;
                if len >= 0 {
                    contents_len = Some(len as usize);
                }
            }
            CURLFORM_CONTENTTYPE if v != 0 => content_type_ptr = v as *const c_char,
            CURLFORM_FILENAME if v != 0 => filename_ptr = v as *const c_char,
            CURLFORM_FILE if v != 0 => file_path_ptr = v as *const c_char,
            CURLFORM_FILECONTENT if v != 0 => file_content_ptr = v as *const c_char,
            _ => {}
        }
    }

    if !name_ptr.is_null() {
        let bytes = match name_len {
            Some(n) => {
                node.flags |= HTTPPOST_EXPLICIT_NAMELEN;
                core::slice::from_raw_parts(name_ptr.cast::<u8>(), n)
            }
            None => CStr::from_ptr(name_ptr).to_bytes(),
        };
        node.name = crate::url::malloc_bytes_with_nul(bytes);
        node.namelength = bytes.len().min(i32::MAX as usize) as i32;
    }
    if !contents_ptr.is_null() {
        let bytes = match contents_len {
            Some(n) => {
                node.flags |= HTTPPOST_EXPLICIT_CONTENTSLEN;
                core::slice::from_raw_parts(contents_ptr.cast::<u8>(), n)
            }
            None => CStr::from_ptr(contents_ptr).to_bytes(),
        };
        node.contents = crate::url::malloc_bytes_with_nul(bytes);
        node.contentslength = bytes.len().min(i32::MAX as usize) as i32;
        node.contentlen = bytes.len() as i64;
    } else if !file_content_ptr.is_null() {
        let path_s = CStr::from_ptr(file_content_ptr).to_string_lossy();
        if let Ok(data) = fs::read(path_s.as_ref()) {
            node.contents = crate::url::malloc_bytes_with_nul(&data);
            node.contentslength = data.len().min(i32::MAX as usize) as i32;
            node.contentlen = data.len() as i64;
        }
    } else if !file_path_ptr.is_null() {
        let path_s = CStr::from_ptr(file_path_ptr).to_string_lossy();
        if let Ok(data) = fs::read(path_s.as_ref()) {
            node.contents = crate::url::malloc_bytes_with_nul(&data);
            node.contentslength = data.len().min(i32::MAX as usize) as i32;
            node.contentlen = data.len() as i64;
        }
        if filename_ptr.is_null() {
            let fname = std::path::Path::new(path_s.as_ref())
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| path_s.into_owned());
            node.showfilename = crate::url::malloc_bytes_with_nul(fname.as_bytes());
        }
    }
    if !content_type_ptr.is_null() {
        let s = CStr::from_ptr(content_type_ptr);
        node.contenttype = crate::url::malloc_bytes_with_nul(s.to_bytes());
    }
    if !filename_ptr.is_null() {
        let s = CStr::from_ptr(filename_ptr);
        node.showfilename = crate::url::malloc_bytes_with_nul(s.to_bytes());
    }

    let raw = Box::into_raw(node);
    if (*httppost).is_null() {
        *httppost = raw;
    } else if !(*last_post).is_null() {
        (*(*last_post)).next = raw;
    } else {
        let mut cur = *httppost;
        while !(*cur).next.is_null() {
            cur = (*cur).next;
        }
        (*cur).next = raw;
    }
    *last_post = raw;
    0
}

#[no_mangle]
pub unsafe extern "win64" fn curl_formfree(mut form: *mut CurlHttpPost) {
    while !form.is_null() {
        let next = (*form).next;
        if !(*form).name.is_null() {
            libc::free((*form).name.cast());
        }
        if !(*form).contents.is_null() {
            libc::free((*form).contents.cast());
        }
        if !(*form).contenttype.is_null() {
            libc::free((*form).contenttype.cast());
        }
        if !(*form).showfilename.is_null() {
            libc::free((*form).showfilename.cast());
        }
        drop(Box::from_raw(form));
        form = next;
    }
}

#[no_mangle]
pub unsafe extern "win64" fn curl_formget(
    form: *mut CurlHttpPost,
    arg: *mut c_void,
    append: Option<CurlFormGetCb>,
) -> c_int {
    if form.is_null() {
        return 0;
    }
    let Some(cb) = append else {
        return 1;
    };
    let Ok(encoded) = encode_httppost(form, "KraitFormBoundary") else {
        return 1;
    };
    let written = cb(arg, encoded.as_ptr().cast::<c_char>(), encoded.len());
    if written == encoded.len() {
        0
    } else {
        1
    }
}

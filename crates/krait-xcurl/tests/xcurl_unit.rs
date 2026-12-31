// SPDX-License-Identifier: GPL-3.0-only

use krait_xcurl::date::parse_curl_date;
use krait_xcurl::mime::{
    curl_formadd, curl_formfree, curl_formget, curl_mime_addpart, curl_mime_data,
    curl_mime_data_cb, curl_mime_encoder, curl_mime_filedata, curl_mime_filename, curl_mime_free,
    curl_mime_headers, curl_mime_init, curl_mime_name, curl_mime_subparts, curl_mime_type,
    CURLFORM_CONTENTTYPE, CURLFORM_COPYCONTENTS, CURLFORM_COPYNAME, CURLFORM_END,
    CURL_ZERO_TERMINATED,
};
use krait_xcurl::multi::{
    curl_multi_add_handle, curl_multi_cleanup, curl_multi_info_read, curl_multi_init,
    curl_multi_perform, curl_multi_poll, curl_multi_remove_handle, curl_multi_setopt,
    curl_multi_strerror, curl_multi_wait, curl_multi_wakeup, CURLMOPT_MAXCONNECTS, CURLMSG_DONE,
    CURLM_ADDED_ALREADY, CURLM_BAD_EASY_HANDLE, CURLM_BAD_HANDLE, CURLM_OK,
};
use krait_xcurl::url::{
    curl_url, curl_url_cleanup, curl_url_dup, curl_url_get, curl_url_set, CURLUE_BAD_HANDLE,
    CURLUE_BAD_PORT_NUMBER, CURLUE_NO_SCHEME, CURLUE_OK, CURLUPART_FRAGMENT, CURLUPART_HOST,
    CURLUPART_PASSWORD, CURLUPART_PATH, CURLUPART_PORT, CURLUPART_QUERY, CURLUPART_SCHEME,
    CURLUPART_URL, CURLUPART_USER, CURLU_APPENDQUERY, CURLU_DEFAULT_PORT, CURLU_NO_DEFAULT_PORT,
    CURLU_URLDECODE, CURLU_URLENCODE,
};
use krait_xcurl::{
    curl_easy_cleanup, curl_easy_duphandle, curl_easy_escape, curl_easy_getinfo, curl_easy_init,
    curl_easy_perform, curl_easy_reset, curl_easy_setopt, curl_easy_strerror, curl_easy_unescape,
    curl_escape, curl_free, curl_getdate, curl_global_cleanup, curl_global_init,
    curl_global_init_mem, curl_global_sslset, curl_share_cleanup, curl_share_init,
    curl_share_setopt, curl_share_strerror, curl_slist_append, curl_slist_free_all, curl_unescape,
    curl_version, curl_version_info, xcurl_global_init_mem, xcurl_global_resume,
    xcurl_global_set_request_limit, xcurl_global_suspend, KraitCurlEasyCleanup,
    KraitCurlEasyGetInfoLong, KraitCurlEasyInit, KraitCurlEasyPerform, KraitCurlEasySetOptLong,
    KraitCurlEasySetOptPtr, KraitCurlGlobalCleanup, KraitCurlGlobalInit, KraitCurlProbeTlsContext,
    KraitCurlSlistAppend, KraitCurlSlistFreeAll, CURLE_BAD_FUNCTION_ARGUMENT,
    CURLE_COULDNT_CONNECT, CURLE_OK, CURLE_TOO_MANY_REDIRECTS, CURLE_UNKNOWN_OPTION,
    CURLE_URL_MALFORMAT, CURLINFO_CONTENT_LENGTH_DOWNLOAD, CURLINFO_CONTENT_LENGTH_DOWNLOAD_T,
    CURLINFO_CONTENT_TYPE, CURLINFO_EFFECTIVE_URL, CURLINFO_HEADER_SIZE, CURLINFO_PRIVATE,
    CURLINFO_REDIRECT_COUNT, CURLINFO_RESPONSE_CODE, CURLINFO_SCHEME, CURLINFO_SIZE_DOWNLOAD,
    CURLINFO_SIZE_DOWNLOAD_T, CURLINFO_TOTAL_TIME, CURLOPT_COPYPOSTFIELDS, CURLOPT_CURLU,
    CURLOPT_CUSTOMREQUEST, CURLOPT_ERRORBUFFER, CURLOPT_FOLLOWLOCATION, CURLOPT_HEADERDATA,
    CURLOPT_HEADERFUNCTION, CURLOPT_HTTPGET, CURLOPT_HTTPHEADER, CURLOPT_HTTPPOST,
    CURLOPT_MAXREDIRS, CURLOPT_MIMEPOST, CURLOPT_NOBODY, CURLOPT_PORT, CURLOPT_POST,
    CURLOPT_POSTFIELDS, CURLOPT_POSTFIELDSIZE, CURLOPT_PRIVATE, CURLOPT_READDATA,
    CURLOPT_READFUNCTION, CURLOPT_SHARE, CURLOPT_SSL_VERIFYHOST, CURLOPT_SSL_VERIFYPEER,
    CURLOPT_TIMEOUT_MS, CURLOPT_UPLOAD, CURLOPT_URL, CURLOPT_USERAGENT, CURLOPT_WRITEDATA,
    CURLOPT_WRITEFUNCTION, CURLSHE_BAD_OPTION, CURLSHE_INVALID, CURLSHE_OK,
    CURLSSLSET_UNKNOWN_BACKEND, CURLVERSION_NOW, KRAIT_CURLINFO_RESPONSE_CODE, KRAIT_CURLOPT_URL,
    KRAIT_CURLOPT_WRITEDATA, KRAIT_CURLOPT_WRITEFUNCTION,
};
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::ptr;
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

fn global_lifecycle_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

extern "win64" fn write_vec_cb(
    data: *const c_char,
    size: u64,
    nmemb: u64,
    userdata: *mut c_void,
) -> u64 {
    let total = (size * nmemb) as usize;
    unsafe {
        let out = &mut *userdata.cast::<Vec<u8>>();
        out.extend_from_slice(std::slice::from_raw_parts(data.cast::<u8>(), total));
    }
    total as u64
}

struct ReadSliceState {
    data: Vec<u8>,
    pos: usize,
}

extern "win64" fn read_slice_cb(
    buf: *mut c_char,
    size: usize,
    nitems: usize,
    userdata: *mut c_void,
) -> usize {
    unsafe {
        let st = &mut *userdata.cast::<ReadSliceState>();
        let cap = size * nitems;
        let rem = st.data.len().saturating_sub(st.pos);
        let n = cap.min(rem);
        if n > 0 {
            ptr::copy_nonoverlapping(st.data[st.pos..].as_ptr(), buf.cast::<u8>(), n);
            st.pos += n;
        }
        n
    }
}

extern "win64" fn formget_cb(arg: *mut c_void, buf: *const c_char, len: usize) -> usize {
    unsafe {
        let out = &mut *arg.cast::<Vec<u8>>();
        out.extend_from_slice(std::slice::from_raw_parts(buf.cast::<u8>(), len));
    }
    len
}

fn read_http_request(sock: &mut std::net::TcpStream) -> Vec<u8> {
    let _ = sock.set_read_timeout(Some(Duration::from_secs(3)));
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    let mut content_len: Option<usize> = None;
    let mut header_end: Option<usize> = None;
    loop {
        match sock.read(&mut tmp) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&tmp[..n]);
                if header_end.is_none() {
                    if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        header_end = Some(pos + 4);
                        let hdr = String::from_utf8_lossy(&buf[..pos]);
                        for line in hdr.split("\r\n").skip(1) {
                            if let Some((k, v)) = line.split_once(':') {
                                if k.trim().eq_ignore_ascii_case("content-length") {
                                    content_len = v.trim().parse::<usize>().ok();
                                }
                            }
                        }
                    }
                }
                if let Some(hend) = header_end {
                    let cl = content_len.unwrap_or(0);
                    if buf.len() >= hend + cl {
                        break;
                    }
                }
            }
            Err(_) => break,
        }
    }
    buf
}

fn spawn_one_shot_server(response: &'static [u8]) -> (u16, thread::JoinHandle<Vec<u8>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let handle = thread::spawn(move || {
        let (mut sock, _) = listener.accept().unwrap();
        let req = read_http_request(&mut sock);
        sock.write_all(response).unwrap();
        req
    });
    (port, handle)
}

#[test]
fn global_lifecycle_and_version_info() {
    let _guard = global_lifecycle_lock().lock().unwrap();
    unsafe {
        assert_eq!(curl_global_init(3), CURLE_OK);
        assert_eq!(
            curl_global_init_mem(
                3,
                ptr::null(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                ptr::null()
            ),
            CURLE_OK
        );
        assert_eq!(
            xcurl_global_init_mem(
                3,
                ptr::null(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                ptr::null()
            ),
            CURLE_OK
        );
        assert_eq!(
            curl_global_sslset(0, c"rustls".as_ptr(), ptr::null_mut()),
            0
        );
        assert_eq!(
            curl_global_sslset(0, c"nonexistent_ssl".as_ptr(), ptr::null_mut()),
            CURLSSLSET_UNKNOWN_BACKEND
        );
        let ver = CStr::from_ptr(curl_version()).to_str().unwrap();
        assert!(ver.contains("Krait-XCurl"));
        let info = &*curl_version_info(CURLVERSION_NOW);
        assert_eq!(info.age, CURLVERSION_NOW);
        assert_eq!(CStr::from_ptr(info.version).to_str().unwrap(), "8.0.0");
        assert_eq!(
            CStr::from_ptr(info.ssl_version).to_str().unwrap(),
            "rustls/0.23"
        );
        assert!(!info.protocols.is_null());
        assert_eq!(CStr::from_ptr(*info.protocols).to_str().unwrap(), "http");
        assert_eq!(
            CStr::from_ptr(*info.protocols.add(1)).to_str().unwrap(),
            "https"
        );
        curl_global_cleanup();
    }
}

#[test]
fn strerror_all_families() {
    unsafe {
        assert_eq!(
            CStr::from_ptr(curl_easy_strerror(CURLE_OK))
                .to_str()
                .unwrap(),
            "No error"
        );
        assert!(!CStr::from_ptr(curl_easy_strerror(CURLE_COULDNT_CONNECT))
            .to_str()
            .unwrap()
            .is_empty());
        assert!(!CStr::from_ptr(curl_easy_strerror(9999))
            .to_str()
            .unwrap()
            .is_empty());
        assert_eq!(
            CStr::from_ptr(curl_multi_strerror(CURLM_OK))
                .to_str()
                .unwrap(),
            "No error"
        );
        assert!(!CStr::from_ptr(curl_multi_strerror(CURLM_BAD_HANDLE))
            .to_str()
            .unwrap()
            .is_empty());
        assert_eq!(
            CStr::from_ptr(curl_share_strerror(CURLSHE_OK))
                .to_str()
                .unwrap(),
            "No error"
        );
        assert!(!CStr::from_ptr(curl_share_strerror(CURLSHE_INVALID))
            .to_str()
            .unwrap()
            .is_empty());
    }
}

#[test]
fn slist_binary_layout_and_chain() {
    unsafe {
        let s0 = curl_slist_append(ptr::null_mut(), c"X-One: 1".as_ptr());
        let s1 = curl_slist_append(s0, c"X-Two: 2".as_ptr());
        let s2 = curl_slist_append(s1, ptr::null());
        assert_eq!(s0, s1);
        assert_eq!(s1, s2);
        assert_eq!(CStr::from_ptr((*s0).data).to_str().unwrap(), "X-One: 1");
        let n1 = (*s0).next;
        assert!(!n1.is_null());
        assert_eq!(CStr::from_ptr((*n1).data).to_str().unwrap(), "X-Two: 2");
        assert!((*n1).next.is_null());
        curl_slist_free_all(s0);
        curl_slist_free_all(ptr::null_mut());
    }
}

#[test]
fn escape_and_unescape_roundtrip_and_binary() {
    unsafe {
        let h = curl_easy_init();
        let raw = b"hello world/a?b=c&\x00\xff";
        let enc = curl_easy_escape(h, raw.as_ptr().cast(), raw.len() as c_int);
        assert!(!enc.is_null());
        let enc_str = CStr::from_ptr(enc).to_str().unwrap();
        assert_eq!(enc_str, "hello%20world%2Fa%3Fb%3Dc%26%00%FF");

        let mut out_len = 0 as c_int;
        let dec = curl_easy_unescape(h, enc, 0, &mut out_len);
        assert_eq!(out_len as usize, raw.len());
        let dec_slice = std::slice::from_raw_parts(dec.cast::<u8>(), out_len as usize);
        assert_eq!(dec_slice, raw);
        curl_free(enc.cast());
        curl_free(dec.cast());

        let legacy_enc = curl_escape(c"a b+c".as_ptr(), 0);
        assert_eq!(CStr::from_ptr(legacy_enc).to_str().unwrap(), "a%20b%2Bc");
        let legacy_dec = curl_unescape(legacy_enc, 0);
        assert_eq!(CStr::from_ptr(legacy_dec).to_str().unwrap(), "a b+c");
        curl_free(legacy_enc.cast());
        curl_free(legacy_dec.cast());
        curl_free(ptr::null_mut());
        curl_easy_cleanup(h);
    }
}

#[test]
fn easy_duphandle_and_reset_isolation() {
    let _guard = global_lifecycle_lock().lock().unwrap();
    let (port, srv) = spawn_one_shot_server(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok");
    unsafe {
        let h = curl_easy_init();
        let url = CString::new(format!("http://127.0.0.1:{port}/dup")).unwrap();
        let mut body = Vec::<u8>::new();
        assert_eq!(curl_easy_setopt(h, CURLOPT_URL, url.as_ptr() as usize), 0);
        assert_eq!(
            curl_easy_setopt(h, CURLOPT_WRITEFUNCTION, write_vec_cb as *const () as usize),
            0
        );
        assert_eq!(
            curl_easy_setopt(h, CURLOPT_WRITEDATA, (&mut body as *mut Vec<u8>) as usize),
            0
        );
        let dup = curl_easy_duphandle(h);
        assert!(!dup.is_null());
        curl_easy_reset(h);
        assert_eq!(curl_easy_perform(h), CURLE_URL_MALFORMAT);
        assert_eq!(curl_easy_perform(dup), CURLE_OK);
        assert_eq!(body, b"ok");
        curl_easy_cleanup(dup);
        curl_easy_cleanup(h);
    }
    srv.join().unwrap();
}

#[test]
fn http_get_and_all_curlinfo_queries() {
    let _guard = global_lifecycle_lock().lock().unwrap();
    let (port, srv) = spawn_one_shot_server(
        b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 11\r\n\r\nhello-krait",
    );
    unsafe {
        let h = curl_easy_init();
        let url = CString::new(format!("http://127.0.0.1:{port}/info")).unwrap();
        let mut body = Vec::<u8>::new();
        let tag = 0x1234_5678usize;
        assert_eq!(curl_easy_setopt(h, CURLOPT_URL, url.as_ptr() as usize), 0);
        assert_eq!(curl_easy_setopt(h, CURLOPT_PRIVATE, tag), 0);
        assert_eq!(
            curl_easy_setopt(h, CURLOPT_WRITEFUNCTION, write_vec_cb as *const () as usize),
            0
        );
        assert_eq!(
            curl_easy_setopt(h, CURLOPT_WRITEDATA, (&mut body as *mut Vec<u8>) as usize),
            0
        );
        assert_eq!(curl_easy_perform(h), CURLE_OK);
        assert_eq!(body, b"hello-krait");

        let mut code: i32 = 0;
        assert_eq!(
            curl_easy_getinfo(h, CURLINFO_RESPONSE_CODE, (&mut code as *mut i32).cast()),
            CURLE_OK
        );
        assert_eq!(code, 200);

        let mut hdr_sz: i32 = 0;
        assert_eq!(
            curl_easy_getinfo(h, CURLINFO_HEADER_SIZE, (&mut hdr_sz as *mut i32).cast()),
            CURLE_OK
        );
        assert!(hdr_sz > 10);

        let mut dl_f: f64 = 0.0;
        let mut dl_t: i64 = 0;
        assert_eq!(
            curl_easy_getinfo(h, CURLINFO_SIZE_DOWNLOAD, (&mut dl_f as *mut f64).cast()),
            CURLE_OK
        );
        assert_eq!(
            curl_easy_getinfo(h, CURLINFO_SIZE_DOWNLOAD_T, (&mut dl_t as *mut i64).cast()),
            CURLE_OK
        );
        assert_eq!(dl_f, 11.0);
        assert_eq!(dl_t, 11);

        let mut cl_f: f64 = 0.0;
        let mut cl_t: i64 = 0;
        assert_eq!(
            curl_easy_getinfo(
                h,
                CURLINFO_CONTENT_LENGTH_DOWNLOAD,
                (&mut cl_f as *mut f64).cast()
            ),
            CURLE_OK
        );
        assert_eq!(
            curl_easy_getinfo(
                h,
                CURLINFO_CONTENT_LENGTH_DOWNLOAD_T,
                (&mut cl_t as *mut i64).cast()
            ),
            CURLE_OK
        );
        assert_eq!(cl_f, 11.0);
        assert_eq!(cl_t, 11);

        let mut total_t: f64 = -1.0;
        assert_eq!(
            curl_easy_getinfo(h, CURLINFO_TOTAL_TIME, (&mut total_t as *mut f64).cast()),
            CURLE_OK
        );
        assert!(total_t >= 0.0);

        let mut ct_ptr: *const c_char = ptr::null();
        assert_eq!(
            curl_easy_getinfo(
                h,
                CURLINFO_CONTENT_TYPE,
                (&mut ct_ptr as *mut *const c_char).cast()
            ),
            CURLE_OK
        );
        assert_eq!(CStr::from_ptr(ct_ptr).to_str().unwrap(), "text/plain");

        let mut eff_ptr: *const c_char = ptr::null();
        assert_eq!(
            curl_easy_getinfo(
                h,
                CURLINFO_EFFECTIVE_URL,
                (&mut eff_ptr as *mut *const c_char).cast()
            ),
            CURLE_OK
        );
        assert_eq!(
            CStr::from_ptr(eff_ptr).to_str().unwrap(),
            url.to_str().unwrap()
        );

        let mut sch_ptr: *const c_char = ptr::null();
        assert_eq!(
            curl_easy_getinfo(
                h,
                CURLINFO_SCHEME,
                (&mut sch_ptr as *mut *const c_char).cast()
            ),
            CURLE_OK
        );
        assert_eq!(CStr::from_ptr(sch_ptr).to_str().unwrap(), "http");

        let mut priv_out: *mut c_void = ptr::null_mut();
        assert_eq!(
            curl_easy_getinfo(
                h,
                CURLINFO_PRIVATE,
                (&mut priv_out as *mut *mut c_void).cast()
            ),
            CURLE_OK
        );
        assert_eq!(priv_out as usize, tag);

        curl_easy_cleanup(h);
    }
    srv.join().unwrap();
}

#[test]
fn http_methods_headers_and_user_agent() {
    let _guard = global_lifecycle_lock().lock().unwrap();
    let (p1, s1) = spawn_one_shot_server(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nbody");
    unsafe {
        let h = curl_easy_init();
        let url = CString::new(format!("http://127.0.0.1:{p1}/head")).unwrap();
        let mut body = Vec::<u8>::new();
        assert_eq!(curl_easy_setopt(h, CURLOPT_URL, url.as_ptr() as usize), 0);
        assert_eq!(curl_easy_setopt(h, CURLOPT_NOBODY, 1), 0);
        assert_eq!(
            curl_easy_setopt(h, CURLOPT_USERAGENT, c"CustomUA/2.0".as_ptr() as usize),
            0
        );
        assert_eq!(
            curl_easy_setopt(h, CURLOPT_WRITEFUNCTION, write_vec_cb as *const () as usize),
            0
        );
        assert_eq!(
            curl_easy_setopt(h, CURLOPT_WRITEDATA, (&mut body as *mut Vec<u8>) as usize),
            0
        );
        assert_eq!(curl_easy_perform(h), CURLE_OK);
        assert!(body.is_empty());
        curl_easy_cleanup(h);
    }
    let req1 = String::from_utf8_lossy(&s1.join().unwrap()).into_owned();
    assert!(req1.starts_with("HEAD /head"));
    assert!(req1.contains("User-Agent: CustomUA/2.0"));

    let (p2, s2) = spawn_one_shot_server(b"HTTP/1.1 204 No Content\r\n\r\n");
    unsafe {
        let h = curl_easy_init();
        let url = CString::new(format!("http://127.0.0.1:{p2}/item/9")).unwrap();
        let hdrs = curl_slist_append(ptr::null_mut(), c"X-Delete-Reason: cleanup".as_ptr());
        assert_eq!(curl_easy_setopt(h, CURLOPT_URL, url.as_ptr() as usize), 0);
        assert_eq!(
            curl_easy_setopt(h, CURLOPT_CUSTOMREQUEST, c"DELETE".as_ptr() as usize),
            0
        );
        assert_eq!(curl_easy_setopt(h, CURLOPT_HTTPHEADER, hdrs as usize), 0);
        assert_eq!(curl_easy_perform(h), CURLE_OK);
        curl_slist_free_all(hdrs);
        curl_easy_cleanup(h);
    }
    let req2 = String::from_utf8_lossy(&s2.join().unwrap()).into_owned();
    assert!(req2.starts_with("DELETE /item/9"));
    assert!(req2.contains("X-Delete-Reason: cleanup"));
}

#[test]
fn http_post_binary_and_readfunction_upload() {
    let _guard = global_lifecycle_lock().lock().unwrap();
    let bin_payload = b"ab\x00cd\xfeef";
    let (p1, s1) = spawn_one_shot_server(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok");
    unsafe {
        let h = curl_easy_init();
        let url = CString::new(format!("http://127.0.0.1:{p1}/bin")).unwrap();
        assert_eq!(curl_easy_setopt(h, CURLOPT_URL, url.as_ptr() as usize), 0);
        assert_eq!(curl_easy_setopt(h, CURLOPT_POST, 1), 0);
        assert_eq!(
            curl_easy_setopt(h, CURLOPT_POSTFIELDSIZE, bin_payload.len()),
            0
        );
        assert_eq!(
            curl_easy_setopt(h, CURLOPT_COPYPOSTFIELDS, bin_payload.as_ptr() as usize),
            0
        );
        assert_eq!(curl_easy_perform(h), CURLE_OK);
        curl_easy_cleanup(h);
    }
    let raw1 = s1.join().unwrap();
    assert!(raw1.ends_with(bin_payload));

    let (p2, s2) = spawn_one_shot_server(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok");
    unsafe {
        let h = curl_easy_init();
        let url = CString::new(format!("http://127.0.0.1:{p2}/put")).unwrap();
        let mut rstate = ReadSliceState {
            data: b"streamed-body".to_vec(),
            pos: 0,
        };
        assert_eq!(curl_easy_setopt(h, CURLOPT_URL, url.as_ptr() as usize), 0);
        assert_eq!(curl_easy_setopt(h, CURLOPT_UPLOAD, 1), 0);
        assert_eq!(
            curl_easy_setopt(h, CURLOPT_READFUNCTION, read_slice_cb as *const () as usize),
            0
        );
        assert_eq!(
            curl_easy_setopt(
                h,
                CURLOPT_READDATA,
                (&mut rstate as *mut ReadSliceState) as usize
            ),
            0
        );
        assert_eq!(curl_easy_perform(h), CURLE_OK);
        curl_easy_cleanup(h);
    }
    let raw2 = s2.join().unwrap();
    let req2 = String::from_utf8_lossy(&raw2);
    assert!(req2.starts_with("PUT /put"));
    assert!(req2.ends_with("streamed-body"));

    // Verify POSTFIELDS & HTTPGET toggle.
    let (p3, s3) = spawn_one_shot_server(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok");
    unsafe {
        let h = curl_easy_init();
        let url = CString::new(format!("http://127.0.0.1:{p3}/get")).unwrap();
        assert_eq!(curl_easy_setopt(h, CURLOPT_URL, url.as_ptr() as usize), 0);
        assert_eq!(curl_easy_setopt(h, CURLOPT_POST, 1), 0);
        assert_eq!(
            curl_easy_setopt(h, CURLOPT_POSTFIELDS, c"".as_ptr() as usize),
            0
        );
        assert_eq!(curl_easy_setopt(h, CURLOPT_HTTPGET, 1), 0);
        assert_eq!(curl_easy_perform(h), CURLE_OK);
        curl_easy_cleanup(h);
    }
    assert!(String::from_utf8_lossy(&s3.join().unwrap()).starts_with("GET /get"));
}

#[test]
fn header_function_and_port_override() {
    let _guard = global_lifecycle_lock().lock().unwrap();
    let (port, srv) = spawn_one_shot_server(
        b"HTTP/1.1 200 OK\r\nX-Custom-Hdr: alpha\r\nContent-Length: 3\r\n\r\nabc",
    );
    unsafe {
        let h = curl_easy_init();
        let mut hdrs = Vec::<u8>::new();
        let mut body = Vec::<u8>::new();
        assert_eq!(
            curl_easy_setopt(h, CURLOPT_URL, c"http://127.0.0.1/hdr".as_ptr() as usize),
            0
        );
        assert_eq!(curl_easy_setopt(h, CURLOPT_PORT, port as usize), 0);
        assert_eq!(
            curl_easy_setopt(
                h,
                CURLOPT_HEADERFUNCTION,
                write_vec_cb as *const () as usize
            ),
            0
        );
        assert_eq!(
            curl_easy_setopt(h, CURLOPT_HEADERDATA, (&mut hdrs as *mut Vec<u8>) as usize),
            0
        );
        assert_eq!(
            curl_easy_setopt(h, CURLOPT_WRITEFUNCTION, write_vec_cb as *const () as usize),
            0
        );
        assert_eq!(
            curl_easy_setopt(h, CURLOPT_WRITEDATA, (&mut body as *mut Vec<u8>) as usize),
            0
        );
        assert_eq!(curl_easy_perform(h), CURLE_OK);
        let hstr = String::from_utf8_lossy(&hdrs);
        assert!(hstr.contains("X-Custom-Hdr: alpha"));
        assert_eq!(body, b"abc");
        curl_easy_cleanup(h);
    }
    srv.join().unwrap();
}

#[test]
fn redirects_and_maxredirs_limit() {
    let _guard = global_lifecycle_lock().lock().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let srv = thread::spawn(move || {
        for i in 0..3 {
            let (mut sock, _) = listener.accept().unwrap();
            let _ = read_http_request(&mut sock);
            if i < 2 {
                let loc = format!(
                    "HTTP/1.1 302 Found\r\nLocation: /hop{}\r\nContent-Length: 0\r\n\r\n",
                    i + 1
                );
                sock.write_all(loc.as_bytes()).unwrap();
            } else {
                sock.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\ndone")
                    .unwrap();
            }
        }
    });

    unsafe {
        let h = curl_easy_init();
        let url = CString::new(format!("http://127.0.0.1:{port}/hop0")).unwrap();
        let mut body = Vec::<u8>::new();
        assert_eq!(curl_easy_setopt(h, CURLOPT_URL, url.as_ptr() as usize), 0);
        assert_eq!(curl_easy_setopt(h, CURLOPT_FOLLOWLOCATION, 1), 0);
        assert_eq!(curl_easy_setopt(h, CURLOPT_MAXREDIRS, 5), 0);
        assert_eq!(
            curl_easy_setopt(h, CURLOPT_WRITEFUNCTION, write_vec_cb as *const () as usize),
            0
        );
        assert_eq!(
            curl_easy_setopt(h, CURLOPT_WRITEDATA, (&mut body as *mut Vec<u8>) as usize),
            0
        );
        assert_eq!(curl_easy_perform(h), CURLE_OK);
        assert_eq!(body, b"done");
        let mut rcount: i32 = 0;
        assert_eq!(
            curl_easy_getinfo(h, CURLINFO_REDIRECT_COUNT, (&mut rcount as *mut i32).cast()),
            CURLE_OK
        );
        assert_eq!(rcount, 2);
        curl_easy_cleanup(h);
    }
    srv.join().unwrap();

    // MAXREDIRS=1 must fail on 2-hop loop.
    let listener2 = TcpListener::bind("127.0.0.1:0").unwrap();
    let port2 = listener2.local_addr().unwrap().port();
    let srv2 = thread::spawn(move || {
        for _ in 0..2 {
            let (mut sock, _) = listener2.accept().unwrap();
            let _ = read_http_request(&mut sock);
            sock.write_all(b"HTTP/1.1 301 Moved\r\nLocation: /loop\r\nContent-Length: 0\r\n\r\n")
                .unwrap();
        }
    });
    unsafe {
        let h = curl_easy_init();
        let url = CString::new(format!("http://127.0.0.1:{port2}/loop")).unwrap();
        assert_eq!(curl_easy_setopt(h, CURLOPT_URL, url.as_ptr() as usize), 0);
        assert_eq!(curl_easy_setopt(h, CURLOPT_FOLLOWLOCATION, 1), 0);
        assert_eq!(curl_easy_setopt(h, CURLOPT_MAXREDIRS, 1), 0);
        assert_eq!(curl_easy_perform(h), CURLE_TOO_MANY_REDIRECTS);
        curl_easy_cleanup(h);
    }
    srv2.join().unwrap();
}

#[test]
fn chunked_encoding_with_extensions() {
    let _guard = global_lifecycle_lock().lock().unwrap();
    let (port, srv) = spawn_one_shot_server(
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3;ext=1\r\nfoo\r\n3\r\nbar\r\n0\r\n\r\n",
    );
    unsafe {
        let h = curl_easy_init();
        let url = CString::new(format!("http://127.0.0.1:{port}/chunk")).unwrap();
        let mut body = Vec::<u8>::new();
        assert_eq!(curl_easy_setopt(h, CURLOPT_URL, url.as_ptr() as usize), 0);
        assert_eq!(
            curl_easy_setopt(h, CURLOPT_WRITEFUNCTION, write_vec_cb as *const () as usize),
            0
        );
        assert_eq!(
            curl_easy_setopt(h, CURLOPT_WRITEDATA, (&mut body as *mut Vec<u8>) as usize),
            0
        );
        assert_eq!(curl_easy_perform(h), CURLE_OK);
        assert_eq!(body, b"foobar");
        curl_easy_cleanup(h);
    }
    srv.join().unwrap();
}

#[test]
fn error_buffer_on_malformed_and_refused() {
    let _guard = global_lifecycle_lock().lock().unwrap();
    unsafe {
        let h = curl_easy_init();
        let mut errbuf = [0 as c_char; 256];
        assert_eq!(
            curl_easy_setopt(h, CURLOPT_ERRORBUFFER, errbuf.as_mut_ptr() as usize),
            0
        );
        assert_eq!(
            curl_easy_setopt(h, CURLOPT_URL, c"ftp://bad/url".as_ptr() as usize),
            0
        );
        assert_eq!(curl_easy_perform(h), CURLE_URL_MALFORMAT);
        assert!(!CStr::from_ptr(errbuf.as_ptr()).to_str().unwrap().is_empty());

        let closed = TcpListener::bind("127.0.0.1:0").unwrap();
        let closed_port = closed.local_addr().unwrap().port();
        drop(closed);
        let url = CString::new(format!("http://127.0.0.1:{closed_port}/nope")).unwrap();
        assert_eq!(curl_easy_setopt(h, CURLOPT_URL, url.as_ptr() as usize), 0);
        assert_eq!(curl_easy_setopt(h, CURLOPT_TIMEOUT_MS, 500), 0);
        assert_eq!(curl_easy_perform(h), CURLE_COULDNT_CONNECT);
        assert!(!CStr::from_ptr(errbuf.as_ptr()).to_str().unwrap().is_empty());
        curl_easy_cleanup(h);
    }
}

#[test]
fn url_api_full_crud_and_curlu_integration() {
    let _guard = global_lifecycle_lock().lock().unwrap();
    unsafe {
        let u = curl_url();
        assert_eq!(
            curl_url_set(
                u,
                CURLUPART_URL,
                c"https://alice:secret@example.org:8443/v1/items?a=1#top".as_ptr(),
                0
            ),
            CURLUE_OK
        );

        let get_str = |handle, part, flags| {
            let mut p: *mut c_char = ptr::null_mut();
            let rc = curl_url_get(handle, part, &mut p, flags);
            assert_eq!(rc, CURLUE_OK);
            let s = CStr::from_ptr(p).to_str().unwrap().to_owned();
            curl_free(p.cast());
            s
        };

        assert_eq!(get_str(u, CURLUPART_SCHEME, 0), "https");
        assert_eq!(get_str(u, CURLUPART_USER, 0), "alice");
        assert_eq!(get_str(u, CURLUPART_PASSWORD, 0), "secret");
        assert_eq!(get_str(u, CURLUPART_HOST, 0), "example.org");
        assert_eq!(get_str(u, CURLUPART_PORT, 0), "8443");
        assert_eq!(get_str(u, CURLUPART_PATH, 0), "/v1/items");
        assert_eq!(get_str(u, CURLUPART_QUERY, 0), "a=1");
        assert_eq!(get_str(u, CURLUPART_FRAGMENT, 0), "top");

        assert_eq!(
            curl_url_set(
                u,
                CURLUPART_QUERY,
                c"b=hello world".as_ptr(),
                CURLU_APPENDQUERY | CURLU_URLENCODE
            ),
            CURLUE_OK
        );
        assert_eq!(get_str(u, CURLUPART_QUERY, 0), "a=1&b=hello%20world");
        assert_eq!(
            get_str(u, CURLUPART_QUERY, CURLU_URLDECODE),
            "a=1&b=hello world"
        );

        let dup = curl_url_dup(u);
        assert_eq!(
            curl_url_set(dup, CURLUPART_URL, c"../next?ok=1".as_ptr(), 0),
            CURLUE_OK
        );
        assert_eq!(get_str(dup, CURLUPART_PATH, 0), "/next");
        assert_eq!(get_str(u, CURLUPART_PATH, 0), "/v1/items");

        assert_eq!(
            curl_url_set(dup, CURLUPART_PORT, c"443".as_ptr(), 0),
            CURLUE_OK
        );
        assert!(!get_str(dup, CURLUPART_URL, CURLU_NO_DEFAULT_PORT).contains(":443"));
        assert_eq!(curl_url_set(dup, CURLUPART_PORT, ptr::null(), 0), CURLUE_OK);
        assert_eq!(get_str(dup, CURLUPART_PORT, CURLU_DEFAULT_PORT), "443");
        assert_eq!(
            curl_url_set(dup, CURLUPART_PORT, c"99999".as_ptr(), 0),
            CURLUE_BAD_PORT_NUMBER
        );
        assert_eq!(
            curl_url_set(ptr::null_mut(), CURLUPART_URL, c"http://a".as_ptr(), 0),
            CURLUE_BAD_HANDLE
        );
        let empty = curl_url();
        assert_eq!(
            curl_url_set(empty, CURLUPART_URL, c"/rel".as_ptr(), 0),
            CURLUE_NO_SCHEME
        );
        curl_url_cleanup(empty);
        curl_url_cleanup(dup);

        // Attach via CURLOPT_CURLU.
        let (port, srv) = spawn_one_shot_server(b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nurl");
        let full = CString::new(format!("http://127.0.0.1:{port}/curlu")).unwrap();
        assert_eq!(curl_url_set(u, CURLUPART_URL, full.as_ptr(), 0), CURLUE_OK);
        let h = curl_easy_init();
        let mut body = Vec::<u8>::new();
        assert_eq!(curl_easy_setopt(h, CURLOPT_CURLU, u as usize), 0);
        assert_eq!(
            curl_easy_setopt(h, CURLOPT_WRITEFUNCTION, write_vec_cb as *const () as usize),
            0
        );
        assert_eq!(
            curl_easy_setopt(h, CURLOPT_WRITEDATA, (&mut body as *mut Vec<u8>) as usize),
            0
        );
        assert_eq!(curl_easy_perform(h), CURLE_OK);
        assert_eq!(body, b"url");
        curl_easy_cleanup(h);
        curl_url_cleanup(u);
        srv.join().unwrap();
    }
}

#[test]
fn mime_multipart_upload_with_file_cb_headers_and_subparts() {
    let _guard = global_lifecycle_lock().lock().unwrap();
    let tmp_file =
        std::env::temp_dir().join(format!("krait_xcurl_mime_{}.txt", std::process::id()));
    fs::write(&tmp_file, b"from-disk").unwrap();
    let tmp_c = CString::new(tmp_file.to_str().unwrap()).unwrap();

    let (port, srv) = spawn_one_shot_server(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok");
    unsafe {
        let h = curl_easy_init();
        let mime = curl_mime_init(h);

        let p1 = curl_mime_addpart(mime);
        assert_eq!(curl_mime_name(p1, c"field".as_ptr()), 0);
        assert_eq!(
            curl_mime_data(p1, c"value1".as_ptr(), CURL_ZERO_TERMINATED),
            0
        );

        let p2 = curl_mime_addpart(mime);
        assert_eq!(curl_mime_name(p2, c"upload".as_ptr()), 0);
        assert_eq!(curl_mime_filedata(p2, tmp_c.as_ptr()), 0);
        assert_eq!(curl_mime_filename(p2, c"demo.txt".as_ptr()), 0);
        assert_eq!(curl_mime_type(p2, c"text/plain".as_ptr()), 0);
        let hdrs = curl_slist_append(ptr::null_mut(), c"X-Part: yes".as_ptr());
        assert_eq!(curl_mime_headers(p2, hdrs, 1), 0);

        let mut cb_state = ReadSliceState {
            data: b"cbdata".to_vec(),
            pos: 0,
        };
        let p3 = curl_mime_addpart(mime);
        assert_eq!(curl_mime_name(p3, c"stream".as_ptr()), 0);
        assert_eq!(curl_mime_encoder(p3, c"base64".as_ptr()), 0);
        assert_eq!(
            curl_mime_data_cb(
                p3,
                6,
                Some(read_slice_cb),
                ptr::null(),
                None,
                (&mut cb_state as *mut ReadSliceState).cast()
            ),
            0
        );

        let sub = curl_mime_init(h);
        let sp = curl_mime_addpart(sub);
        assert_eq!(curl_mime_name(sp, c"nested".as_ptr()), 0);
        assert_eq!(curl_mime_data(sp, c"inside".as_ptr(), 6), 0);
        let p4 = curl_mime_addpart(mime);
        assert_eq!(curl_mime_name(p4, c"group".as_ptr()), 0);
        assert_eq!(curl_mime_subparts(p4, sub), 0);

        let url = CString::new(format!("http://127.0.0.1:{port}/upload")).unwrap();
        assert_eq!(curl_easy_setopt(h, CURLOPT_URL, url.as_ptr() as usize), 0);
        assert_eq!(curl_easy_setopt(h, CURLOPT_MIMEPOST, mime as usize), 0);
        assert_eq!(curl_easy_perform(h), CURLE_OK);

        curl_mime_free(mime);
        curl_easy_cleanup(h);
    }
    let _ = fs::remove_file(&tmp_file);
    let req = String::from_utf8_lossy(&srv.join().unwrap()).into_owned();
    assert!(req.contains("multipart/form-data; boundary="));
    assert!(req.contains("name=\"field\""));
    assert!(req.contains("value1"));
    assert!(req.contains("from-disk"));
    assert!(req.contains("X-Part: yes"));
    assert!(req.contains("Y2JkYXRh")); // base64("cbdata")
    assert!(req.contains("inside"));
}

#[test]
fn legacy_formadd_formget_and_httppost() {
    let _guard = global_lifecycle_lock().lock().unwrap();
    let (port, srv) = spawn_one_shot_server(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok");
    unsafe {
        let mut first = ptr::null_mut();
        let mut last = ptr::null_mut();
        assert_eq!(
            curl_formadd(
                &mut first,
                &mut last,
                CURLFORM_COPYNAME,
                c"k".as_ptr() as usize,
                CURLFORM_COPYCONTENTS,
                c"v".as_ptr() as usize,
                CURLFORM_CONTENTTYPE,
                c"text/plain".as_ptr() as usize,
                CURLFORM_END,
                0
            ),
            0
        );
        let mut captured = Vec::<u8>::new();
        assert_eq!(
            curl_formget(
                first,
                (&mut captured as *mut Vec<u8>).cast(),
                Some(formget_cb)
            ),
            0
        );
        let cap_str = String::from_utf8_lossy(&captured);
        assert!(cap_str.contains("name=\"k\""));
        assert!(cap_str.contains("text/plain"));

        let h = curl_easy_init();
        let url = CString::new(format!("http://127.0.0.1:{port}/form")).unwrap();
        assert_eq!(curl_easy_setopt(h, CURLOPT_URL, url.as_ptr() as usize), 0);
        assert_eq!(curl_easy_setopt(h, CURLOPT_HTTPPOST, first as usize), 0);
        assert_eq!(curl_easy_perform(h), CURLE_OK);
        curl_easy_cleanup(h);
        curl_formfree(first);
    }
    let req = String::from_utf8_lossy(&srv.join().unwrap()).into_owned();
    assert!(req.contains("name=\"k\""));
}

#[test]
fn multi_concurrent_transfers_and_wakeup() {
    let _guard = global_lifecycle_lock().lock().unwrap();
    let mut ports = Vec::new();
    let mut servers = Vec::new();
    for i in 0..4 {
        let body = format!("resp-{i}");
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
        .into_bytes();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        ports.push(listener.local_addr().unwrap().port());
        servers.push(thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            let _ = read_http_request(&mut sock);
            sock.write_all(&resp).unwrap();
        }));
    }

    unsafe {
        let multi = curl_multi_init();
        assert_eq!(curl_multi_setopt(multi, CURLMOPT_MAXCONNECTS, 2), CURLM_OK);
        let mut bodies = vec![Vec::<u8>::new(); 4];
        let mut easies = Vec::new();
        for (i, &port) in ports.iter().enumerate() {
            let e = curl_easy_init();
            let url = CString::new(format!("http://127.0.0.1:{port}/m{i}")).unwrap();
            assert_eq!(curl_easy_setopt(e, CURLOPT_URL, url.as_ptr() as usize), 0);
            assert_eq!(
                curl_easy_setopt(e, CURLOPT_WRITEFUNCTION, write_vec_cb as *const () as usize),
                0
            );
            assert_eq!(
                curl_easy_setopt(
                    e,
                    CURLOPT_WRITEDATA,
                    (&mut bodies[i] as *mut Vec<u8>) as usize
                ),
                0
            );
            assert_eq!(curl_multi_add_handle(multi, e), CURLM_OK);
            assert_eq!(curl_multi_add_handle(multi, e), CURLM_ADDED_ALREADY);
            easies.push(e);
        }

        let mut done = 0;
        let deadline = Instant::now() + Duration::from_secs(5);
        while done < 4 && Instant::now() < deadline {
            let mut running = 0 as c_int;
            assert_eq!(curl_multi_perform(multi, &mut running), CURLM_OK);
            let mut numfds = 0 as c_int;
            assert_eq!(
                curl_multi_wait(multi, ptr::null_mut(), 0, 50, &mut numfds),
                CURLM_OK
            );
            loop {
                let mut left = 0 as c_int;
                let msg = curl_multi_info_read(multi, &mut left);
                if msg.is_null() {
                    break;
                }
                assert_eq!((*msg).msg, CURLMSG_DONE);
                assert_eq!((*msg).result, CURLE_OK);
                done += 1;
            }
        }
        assert_eq!(done, 4);
        for (i, e) in easies.into_iter().enumerate() {
            assert_eq!(bodies[i], format!("resp-{i}").as_bytes());
            assert_eq!(curl_multi_remove_handle(multi, e), CURLM_OK);
            curl_easy_cleanup(e);
        }
        assert_eq!(curl_multi_cleanup(multi), CURLM_OK);
    }
    for s in servers {
        s.join().unwrap();
    }

    // Wakeup unblocks curl_multi_poll promptly.
    let multi = unsafe { curl_multi_init() };
    let multi_addr = multi as usize;
    let waker = thread::spawn(move || {
        thread::sleep(Duration::from_millis(25));
        unsafe {
            assert_eq!(curl_multi_wakeup(multi_addr as *mut _), CURLM_OK);
        }
    });
    let t0 = Instant::now();
    let mut numfds = 0 as c_int;
    unsafe {
        assert_eq!(
            curl_multi_poll(multi, ptr::null_mut(), 0, 2000, &mut numfds),
            CURLM_OK
        );
        assert_eq!(curl_multi_cleanup(multi), CURLM_OK);
    }
    assert!(t0.elapsed() < Duration::from_millis(1000));
    assert_eq!(numfds, 1);
    waker.join().unwrap();
}

#[test]
fn share_handle_and_date_parser() {
    unsafe {
        let share = curl_share_init();
        assert_eq!(curl_share_setopt(share, 1, 2), CURLSHE_OK);
        assert_eq!(curl_share_setopt(share, 2, 2), CURLSHE_OK);
        assert_eq!(curl_share_setopt(share, 999, 0), CURLSHE_BAD_OPTION);
        let h = curl_easy_init();
        assert_eq!(curl_easy_setopt(h, CURLOPT_SHARE, share as usize), 0);
        curl_easy_cleanup(h);
        assert_eq!(curl_share_cleanup(share), CURLSHE_OK);
        assert_eq!(curl_share_cleanup(ptr::null_mut()), CURLSHE_INVALID);

        let rfc2822 = curl_getdate(c"Sun, 06 Nov 1994 08:49:37 GMT".as_ptr(), ptr::null());
        let rfc850 = curl_getdate(c"Sunday, 06-Nov-94 08:49:37 GMT".as_ptr(), ptr::null());
        let asctime = curl_getdate(c"Sun Nov  6 08:49:37 1994".as_ptr(), ptr::null());
        let iso_z = curl_getdate(c"1994-11-06T08:49:37Z".as_ptr(), ptr::null());
        let iso_off = curl_getdate(c"1994-11-06T16:49:37+08:00".as_ptr(), ptr::null());
        assert_eq!(rfc2822, 784_111_777);
        assert_eq!(rfc850, 784_111_777);
        assert_eq!(asctime, 784_111_777);
        assert_eq!(iso_z, 784_111_777);
        assert_eq!(iso_off, 784_111_777);
        assert_eq!(parse_curl_date("not-a-date"), -1);
        assert_eq!(curl_getdate(ptr::null(), ptr::null()), -1);
    }
}

#[test]
fn suspend_resume_request_limit_and_tls() {
    let _guard = global_lifecycle_lock().lock().unwrap();
    let (port, srv) = spawn_one_shot_server(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok");
    unsafe {
        assert_eq!(xcurl_global_set_request_limit(4), CURLE_OK);
        assert_eq!(xcurl_global_suspend(), CURLE_OK);
        let h = curl_easy_init();
        let url = CString::new(format!("http://127.0.0.1:{port}/sus")).unwrap();
        assert_eq!(curl_easy_setopt(h, CURLOPT_URL, url.as_ptr() as usize), 0);
        assert_eq!(curl_easy_setopt(h, CURLOPT_SSL_VERIFYPEER, 0), 0);
        assert_eq!(curl_easy_setopt(h, CURLOPT_SSL_VERIFYHOST, 0), 0);
        assert_eq!(curl_easy_perform(h), CURLE_COULDNT_CONNECT);
        assert_eq!(xcurl_global_resume(), CURLE_OK);
        assert_eq!(curl_easy_perform(h), CURLE_OK);
        curl_easy_cleanup(h);
        assert_eq!(xcurl_global_set_request_limit(0), CURLE_OK);
        assert_eq!(KraitCurlProbeTlsContext(), 1);
    }
    srv.join().unwrap();
}

#[test]
fn defensive_null_handling_and_legacy_wrappers() {
    let _guard = global_lifecycle_lock().lock().unwrap();
    unsafe {
        assert_eq!(
            curl_easy_setopt(ptr::null_mut(), CURLOPT_URL, 0),
            CURLE_BAD_FUNCTION_ARGUMENT
        );
        let h = curl_easy_init();
        assert_eq!(curl_easy_setopt(h, 99999, 0), CURLE_UNKNOWN_OPTION);
        assert_eq!(
            curl_easy_getinfo(h, 99999, ptr::null_mut()),
            CURLE_BAD_FUNCTION_ARGUMENT
        );
        curl_easy_cleanup(h);
        assert_eq!(
            curl_multi_add_handle(ptr::null_mut(), ptr::null_mut()),
            CURLM_BAD_HANDLE
        );
        let m = curl_multi_init();
        assert_eq!(
            curl_multi_add_handle(m, ptr::null_mut()),
            CURLM_BAD_EASY_HANDLE
        );
        curl_multi_cleanup(m);

        let (port, srv) = spawn_one_shot_server(b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nleg");
        assert_eq!(KraitCurlGlobalInit(0), 0);
        let lh = KraitCurlEasyInit();
        let lurl = CString::new(format!("http://127.0.0.1:{port}/leg")).unwrap();
        let mut lbody = Vec::<u8>::new();
        let ls = KraitCurlSlistAppend(ptr::null_mut(), c"X-Leg: 1".as_ptr());
        assert_eq!(
            KraitCurlEasySetOptPtr(lh, KRAIT_CURLOPT_URL, lurl.as_ptr().cast_mut().cast()),
            0
        );
        assert_eq!(
            KraitCurlEasySetOptPtr(
                lh,
                KRAIT_CURLOPT_WRITEFUNCTION,
                write_vec_cb as *const () as *mut c_void
            ),
            0
        );
        assert_eq!(
            KraitCurlEasySetOptPtr(
                lh,
                KRAIT_CURLOPT_WRITEDATA,
                (&mut lbody as *mut Vec<u8>).cast()
            ),
            0
        );
        assert_eq!(KraitCurlEasySetOptLong(lh, CURLOPT_TIMEOUT_MS, 3000), 0);
        assert_eq!(KraitCurlEasyPerform(lh), 0);
        let mut code = 0i64;
        assert_eq!(
            KraitCurlEasyGetInfoLong(lh, KRAIT_CURLINFO_RESPONSE_CODE, &mut code),
            0
        );
        assert_eq!(code, 200);
        assert_eq!(lbody, b"leg");
        KraitCurlSlistFreeAll(ls);
        KraitCurlEasyCleanup(lh);
        KraitCurlGlobalCleanup();
        srv.join().unwrap();
    }
}

#[test]
fn xcurl_hardening_abi_dates_urls_and_binary_formadd() {
    use krait_xcurl::date::parse_curl_date;
    use krait_xcurl::mime::{
        curl_formadd, curl_formfree, curl_formget, CurlHttpPost, CURLFORM_CONTENTSLENGTH,
        CURLFORM_COPYCONTENTS, CURLFORM_COPYNAME, CURLFORM_END,
    };
    use krait_xcurl::url::{CurlUrlObj, CURLUE_MALFORMED_INPUT, CURLUE_NO_HOST};
    use krait_xcurl::CurlVersionInfoData;

    // Win64 LLP64: ssl_version_num is 32-bit long.
    assert_eq!(
        std::mem::size_of_val(
            &unsafe { std::mem::zeroed::<CurlVersionInfoData>() }.ssl_version_num
        ),
        4
    );

    // Date parser: multi-byte UTF-8 timezone falls back to UTC without panicking, and extreme year fails.
    assert_eq!(parse_curl_date("06 Nov 1994 08:49:37 +éa"), 784_111_777);
    assert_eq!(parse_curl_date("06 Nov 1994 08:49:37 +-100"), 784_111_777);
    assert_eq!(parse_curl_date("99999999-01-01T00:00:00Z"), -1);

    // URL parser: reject empty IPv6 brackets, extra colons, and control/whitespace chars.
    let mut u = CurlUrlObj::default();
    assert_eq!(u.parse_full("http://[]/"), CURLUE_NO_HOST);
    assert_eq!(u.parse_full("http://a:b:c/"), CURLUE_MALFORMED_INPUT);
    assert_eq!(u.parse_full("http://bad host/"), CURLUE_MALFORMED_INPUT);

    // Binary curl_formadd payload containing embedded NUL bytes regardless of arg order.
    extern "win64" fn capture_form(arg: *mut c_void, buf: *const c_char, len: usize) -> usize {
        unsafe {
            let out = &mut *arg.cast::<Vec<u8>>();
            out.extend_from_slice(std::slice::from_raw_parts(buf.cast::<u8>(), len));
        }
        len
    }
    unsafe {
        let mut head: *mut CurlHttpPost = std::ptr::null_mut();
        let mut last: *mut CurlHttpPost = std::ptr::null_mut();
        let name = c"bin";
        let payload: [u8; 4] = [0x61, 0x00, 0x62, 0x63];
        assert_eq!(
            curl_formadd(
                &mut head,
                &mut last,
                CURLFORM_COPYNAME,
                name.as_ptr() as usize,
                CURLFORM_CONTENTSLENGTH,
                payload.len(),
                CURLFORM_COPYCONTENTS,
                payload.as_ptr() as usize,
                CURLFORM_END,
                0,
            ),
            0
        );
        let mut encoded = Vec::<u8>::new();
        assert_eq!(
            curl_formget(
                head,
                (&mut encoded as *mut Vec<u8>).cast(),
                Some(capture_form)
            ),
            0
        );
        assert!(encoded.windows(4).any(|w| w == payload));
        curl_formfree(head);
    }
}

#[test]
fn xcurl_win64_long_deferred_postfields_mime_and_http_regressions() {
    use krait_xcurl::mime::{
        curl_formadd, curl_formfree, curl_formget, curl_mime_addpart, curl_mime_data,
        curl_mime_data_cb, curl_mime_encoder, curl_mime_filedata, curl_mime_free, curl_mime_init,
        curl_mime_subparts, CurlForms, CurlHttpPost, CURLFORM_ARRAY, CURLFORM_CONTENTSLENGTH,
        CURLFORM_CONTENTTYPE, CURLFORM_COPYCONTENTS, CURLFORM_COPYNAME, CURLFORM_END,
        CURLFORM_FILENAME,
    };
    use krait_xcurl::url::CurlUrlObj;
    use krait_xcurl::{
        CURLE_ABORTED_BY_CALLBACK, CURLE_READ_ERROR, CURLE_WRITE_ERROR, CURL_READFUNC_ABORT,
    };
    let _guard = global_lifecycle_lock().lock().unwrap();

    // Win64 CurlHttpPost uses 32-bit long fields (namelength/contentslength/bufferlength/flags).
    assert_eq!(std::mem::size_of::<CurlHttpPost>(), 112);

    // URL query containing "://" must stay relative, and protocol-relative "//" switches host.
    let mut u = CurlUrlObj::default();
    assert_eq!(u.parse_full("https://a.example/start"), CURLUE_OK);
    assert_eq!(
        u.parse_full("/login?redirect_uri=https://b.example/cb"),
        CURLUE_OK
    );
    assert_eq!(
        u.render_url(0).unwrap(),
        "https://a.example/login?redirect_uri=https://b.example/cb"
    );
    assert_eq!(u.parse_full("//cdn.example/asset.bin"), CURLUE_OK);
    assert_eq!(u.render_url(0).unwrap(), "https://cdn.example/asset.bin");

    // curl_version_info(CURLVERSION_NOW) exposes feature_names safely.
    unsafe {
        let info = &*curl_version_info(CURLVERSION_NOW);
        assert!(!info.feature_names.is_null());
        assert_eq!(CStr::from_ptr(*info.feature_names).to_str().unwrap(), "SSL");
    }

    // Win64 32-bit long truncation + deferred CURLOPT_POSTFIELDS before CURLOPT_POSTFIELDSIZE.
    let (p1, s1) = spawn_one_shot_server(
        b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\npong",
    );
    unsafe {
        let h = curl_easy_init();
        let url = CString::new(format!("http://127.0.0.1:{p1}/win64")).unwrap();
        let bin: [u8; 4] = [0x41, 0x00, 0x42, 0x43];
        let mut body = Vec::<u8>::new();
        assert_eq!(curl_easy_setopt(h, CURLOPT_URL, url.as_ptr() as usize), 0);
        // Dirty upper 32 bits with low 32 bits == 0 must evaluate to false.
        assert_eq!(
            curl_easy_setopt(h, CURLOPT_FOLLOWLOCATION, 0x0000_0001_0000_0000_usize),
            0
        );
        // Zero-extended -1L must clear post_field_size instead of setting 4 GiB.
        assert_eq!(
            curl_easy_setopt(h, CURLOPT_POSTFIELDSIZE, 0x0000_0000_FFFF_FFFF_usize),
            0
        );
        // Set POSTFIELDS before POSTFIELDSIZE with non-NUL-terminated binary bytes.
        assert_eq!(
            curl_easy_setopt(h, CURLOPT_POSTFIELDS, bin.as_ptr() as usize),
            0
        );
        assert_eq!(curl_easy_setopt(h, CURLOPT_POSTFIELDSIZE, bin.len()), 0);
        assert_eq!(
            curl_easy_setopt(h, CURLOPT_WRITEFUNCTION, write_vec_cb as *const () as usize),
            0
        );
        assert_eq!(
            curl_easy_setopt(h, CURLOPT_WRITEDATA, (&mut body as *mut Vec<u8>) as usize),
            0
        );
        assert_eq!(curl_easy_perform(h), CURLE_OK);
        assert_eq!(body, b"pong");
        curl_easy_cleanup(h);
    }
    let req1 = s1.join().unwrap();
    assert!(req1.ends_with(&[0x41, 0x00, 0x42, 0x43]));

    // Cross-origin redirect strips Authorization and Cookie headers.
    let origin1 = TcpListener::bind("127.0.0.1:0").unwrap();
    let port1 = origin1.local_addr().unwrap().port();
    let origin2 = TcpListener::bind("127.0.0.1:0").unwrap();
    let port2 = origin2.local_addr().unwrap().port();
    let t1 = thread::spawn(move || {
        let (mut sock, _) = origin1.accept().unwrap();
        let req = read_http_request(&mut sock);
        let resp = format!(
            "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:{port2}/dest\r\nContent-Length: 0\r\n\r\n"
        );
        sock.write_all(resp.as_bytes()).unwrap();
        req
    });
    let t2 = thread::spawn(move || {
        let (mut sock, _) = origin2.accept().unwrap();
        let req = read_http_request(&mut sock);
        sock.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
            .unwrap();
        req
    });
    unsafe {
        let h = curl_easy_init();
        let url = CString::new(format!("http://127.0.0.1:{port1}/src")).unwrap();
        let hdrs = curl_slist_append(ptr::null_mut(), c"Authorization: Bearer secret".as_ptr());
        let hdrs = curl_slist_append(hdrs, c"Cookie: sid=123".as_ptr());
        assert_eq!(curl_easy_setopt(h, CURLOPT_URL, url.as_ptr() as usize), 0);
        assert_eq!(curl_easy_setopt(h, CURLOPT_FOLLOWLOCATION, 1), 0);
        assert_eq!(curl_easy_setopt(h, CURLOPT_HTTPHEADER, hdrs as usize), 0);
        assert_eq!(curl_easy_perform(h), CURLE_OK);
        curl_slist_free_all(hdrs);
        curl_easy_cleanup(h);
    }
    let r1 = String::from_utf8_lossy(&t1.join().unwrap()).into_owned();
    let r2 = String::from_utf8_lossy(&t2.join().unwrap()).into_owned();
    assert!(r1.contains("Authorization: Bearer secret"));
    assert!(!r2.contains("Authorization:"));
    assert!(!r2.contains("Cookie:"));

    // write_fn short-write returns CURLE_WRITE_ERROR; read_fn abort returns CURLE_ABORTED_BY_CALLBACK.
    extern "win64" fn short_write_cb(
        _data: *const c_char,
        _size: u64,
        _nmemb: u64,
        _userdata: *mut c_void,
    ) -> u64 {
        0
    }
    extern "win64" fn abort_read_cb(
        _buf: *mut c_char,
        _size: usize,
        _nitems: usize,
        _userdata: *mut c_void,
    ) -> usize {
        CURL_READFUNC_ABORT
    }
    let (p_sw, s_sw) = spawn_one_shot_server(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nabcd");
    unsafe {
        let h = curl_easy_init();
        let url = CString::new(format!("http://127.0.0.1:{p_sw}/sw")).unwrap();
        assert_eq!(curl_easy_setopt(h, CURLOPT_URL, url.as_ptr() as usize), 0);
        assert_eq!(
            curl_easy_setopt(
                h,
                CURLOPT_WRITEFUNCTION,
                short_write_cb as *const () as usize
            ),
            0
        );
        assert_eq!(curl_easy_perform(h), CURLE_WRITE_ERROR);
        curl_easy_cleanup(h);
    }
    s_sw.join().unwrap();

    unsafe {
        let h = curl_easy_init();
        assert_eq!(
            curl_easy_setopt(h, CURLOPT_URL, c"http://127.0.0.1:9/ab".as_ptr() as usize),
            0
        );
        assert_eq!(
            curl_easy_setopt(h, CURLOPT_READFUNCTION, abort_read_cb as *const () as usize),
            0
        );
        assert_eq!(curl_easy_perform(h), CURLE_ABORTED_BY_CALLBACK);
        curl_easy_cleanup(h);
    }

    // MIME: cycle rejection, free_cb invoked on replacement, missing file error, quoted-printable.
    static FREE_HITS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    extern "win64" fn count_free(_arg: *mut c_void) {
        FREE_HITS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
    unsafe {
        let mime = curl_mime_init(ptr::null_mut());
        let p = curl_mime_addpart(mime);
        assert_eq!(curl_mime_subparts(p, mime), 43);
        let sub = curl_mime_init(ptr::null_mut());
        assert_eq!(curl_mime_subparts(p, sub), 0);
        assert_eq!(curl_mime_subparts(p, sub), 0);

        let p2 = curl_mime_addpart(mime);
        FREE_HITS.store(0, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(
            curl_mime_data_cb(p2, 1, None, ptr::null(), Some(count_free), ptr::null_mut()),
            0
        );
        assert_eq!(curl_mime_data(p2, c"a=b".as_ptr(), 3), 0);
        assert_eq!(FREE_HITS.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert_eq!(curl_mime_encoder(p2, c"quoted-printable".as_ptr()), 0);
        let enc = (*mime).encode_multipart("b").unwrap();
        assert!(enc.windows(4).any(|w| w == b"a=3D"));

        let p3 = curl_mime_addpart(mime);
        assert_eq!(
            curl_mime_filedata(p3, c"/nonexistent_krait_mime_file.bin".as_ptr()),
            0
        );
        assert_eq!((*mime).encode_multipart("b"), Err(CURLE_READ_ERROR));
        curl_mime_free(mime);

        // CURLFORM_ARRAY with > 4 options.
        let arr = [
            CurlForms {
                option: CURLFORM_COPYNAME,
                _pad: 0,
                value: c"file".as_ptr(),
            },
            CurlForms {
                option: CURLFORM_COPYCONTENTS,
                _pad: 0,
                value: c"data!".as_ptr(),
            },
            CurlForms {
                option: CURLFORM_CONTENTSLENGTH,
                _pad: 0,
                value: 5 as *const c_char,
            },
            CurlForms {
                option: CURLFORM_CONTENTTYPE,
                _pad: 0,
                value: c"application/octet-stream".as_ptr(),
            },
            CurlForms {
                option: CURLFORM_FILENAME,
                _pad: 0,
                value: c"a.bin".as_ptr(),
            },
            CurlForms {
                option: CURLFORM_END,
                _pad: 0,
                value: ptr::null(),
            },
        ];
        let mut head: *mut CurlHttpPost = ptr::null_mut();
        let mut last: *mut CurlHttpPost = ptr::null_mut();
        assert_eq!(
            curl_formadd(
                &mut head,
                &mut last,
                CURLFORM_ARRAY,
                arr.as_ptr() as usize,
                CURLFORM_END,
                0,
                CURLFORM_END,
                0,
                CURLFORM_END,
                0
            ),
            0
        );
        let mut out = Vec::<u8>::new();
        assert_eq!(
            curl_formget(head, (&mut out as *mut Vec<u8>).cast(), Some(formget_cb)),
            0
        );
        let out_s = String::from_utf8_lossy(&out);
        assert!(out_s.contains("filename=\"a.bin\""));
        assert!(out_s.contains("application/octet-stream"));
        curl_formfree(head);
    }

    // curl_multi_remove_handle cancels a slow server promptly instead of blocking for full timeout.
    let slow = TcpListener::bind("127.0.0.1:0").unwrap();
    let slow_port = slow.local_addr().unwrap().port();
    let slow_srv = thread::spawn(move || {
        if let Ok((_sock, _)) = slow.accept() {
            thread::sleep(Duration::from_millis(1200));
        }
    });
    unsafe {
        let m = curl_multi_init();
        let e = curl_easy_init();
        let url = CString::new(format!("http://127.0.0.1:{slow_port}/slow")).unwrap();
        assert_eq!(curl_easy_setopt(e, CURLOPT_URL, url.as_ptr() as usize), 0);
        assert_eq!(curl_easy_setopt(e, CURLOPT_TIMEOUT_MS, 5000), 0);
        assert_eq!(curl_multi_add_handle(m, e), CURLM_OK);
        let mut running = 0 as c_int;
        assert_eq!(curl_multi_perform(m, &mut running), CURLM_OK);
        thread::sleep(Duration::from_millis(30));
        let t0 = Instant::now();
        assert_eq!(curl_multi_remove_handle(m, e), CURLM_OK);
        assert!(t0.elapsed() < Duration::from_millis(800));
        curl_easy_cleanup(e);
        curl_multi_cleanup(m);
    }
    slow_srv.join().unwrap();
}

#[test]
fn accept_encoding_gzip_decompresses_response_body() {
    use flate2::write::GzEncoder;
    use flate2::Compression;
    use krait_xcurl::CURLOPT_ACCEPT_ENCODING;

    let _guard = global_lifecycle_lock().lock().unwrap();
    let payload = b"hello compressed world! ".repeat(8);
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(&payload).unwrap();
    let compressed = encoder.finish().unwrap();

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let srv = thread::spawn(move || {
        let (mut sock, _) = listener.accept().unwrap();
        let req = read_http_request(&mut sock);
        let head = format!(
            "HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\nContent-Length: {}\r\n\r\n",
            compressed.len()
        );
        sock.write_all(head.as_bytes()).unwrap();
        sock.write_all(&compressed).unwrap();
        req
    });

    let mut body = Vec::<u8>::new();
    unsafe {
        let h = curl_easy_init();
        let url = CString::new(format!("http://127.0.0.1:{port}/gz")).unwrap();
        assert_eq!(curl_easy_setopt(h, CURLOPT_URL, url.as_ptr() as usize), 0);
        assert_eq!(
            curl_easy_setopt(h, CURLOPT_ACCEPT_ENCODING, c"gzip".as_ptr() as usize),
            0
        );
        assert_eq!(
            curl_easy_setopt(h, CURLOPT_WRITEFUNCTION, write_vec_cb as *const () as usize),
            0
        );
        assert_eq!(
            curl_easy_setopt(h, CURLOPT_WRITEDATA, (&mut body as *mut Vec<u8>) as usize),
            0
        );
        assert_eq!(curl_easy_perform(h), CURLE_OK);
        curl_easy_cleanup(h);
    }

    let req = String::from_utf8_lossy(&srv.join().unwrap()).into_owned();
    assert!(req.to_ascii_lowercase().contains("accept-encoding: gzip"));
    assert_eq!(body, payload);
}

#[test]
fn extended_curl_easy_multi_and_ws_exports() {
    use krait_xcurl::multi::{
        curl_multi_assign, curl_multi_fdset, curl_multi_socket_action, curl_multi_timeout,
    };
    use krait_xcurl::{
        curl_easy_pause, curl_easy_recv, curl_easy_send, curl_easy_upkeep, curl_ws_meta,
        curl_ws_recv, curl_ws_send, CurlWsFrame, CURLE_AGAIN,
    };
    use std::ffi::c_long;

    unsafe {
        let mut n: usize = 99;
        let mut meta: *const CurlWsFrame = ptr::dangling();
        let mut buf = [0u8; 16];
        let mut max_fd: c_int = 42;
        let mut timeout_ms: c_long = 42;
        let mut running: c_int = 99;

        assert_eq!(
            curl_easy_pause(ptr::null_mut(), 0),
            CURLE_BAD_FUNCTION_ARGUMENT
        );
        assert_eq!(
            curl_easy_upkeep(ptr::null_mut()),
            CURLE_BAD_FUNCTION_ARGUMENT
        );
        assert_eq!(
            curl_easy_recv(ptr::null_mut(), buf.as_mut_ptr().cast(), buf.len(), &mut n),
            CURLE_BAD_FUNCTION_ARGUMENT
        );
        assert_eq!(n, 0);
        assert_eq!(
            curl_easy_send(ptr::null_mut(), buf.as_ptr().cast(), buf.len(), &mut n),
            CURLE_BAD_FUNCTION_ARGUMENT
        );
        assert_eq!(
            curl_ws_recv(
                ptr::null_mut(),
                buf.as_mut_ptr().cast(),
                buf.len(),
                &mut n,
                &mut meta
            ),
            CURLE_BAD_FUNCTION_ARGUMENT
        );
        assert!(meta.is_null());
        assert_eq!(
            curl_ws_send(
                ptr::null_mut(),
                buf.as_ptr().cast(),
                buf.len(),
                &mut n,
                0,
                0
            ),
            CURLE_BAD_FUNCTION_ARGUMENT
        );
        assert!(curl_ws_meta(ptr::null_mut()).is_null());

        let easy = curl_easy_init();
        assert!(!easy.is_null());
        assert_eq!(curl_easy_pause(easy.cast(), 0), CURLE_OK);
        assert_eq!(curl_easy_upkeep(easy.cast()), CURLE_OK);
        assert_eq!(
            curl_easy_recv(easy.cast(), buf.as_mut_ptr().cast(), buf.len(), &mut n),
            CURLE_AGAIN
        );
        assert_eq!(
            curl_easy_send(easy.cast(), buf.as_ptr().cast(), buf.len(), &mut n),
            CURLE_AGAIN
        );
        assert_eq!(
            curl_ws_recv(
                easy.cast(),
                buf.as_mut_ptr().cast(),
                buf.len(),
                &mut n,
                &mut meta
            ),
            CURLE_AGAIN
        );
        assert_eq!(
            curl_ws_send(easy.cast(), buf.as_ptr().cast(), buf.len(), &mut n, 0, 0),
            CURLE_AGAIN
        );
        assert!(curl_ws_meta(easy.cast()).is_null());

        let multi = curl_multi_init();
        assert!(!multi.is_null());
        assert_eq!(
            curl_multi_fdset(
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                &mut max_fd
            ),
            CURLM_BAD_HANDLE
        );
        assert_eq!(
            curl_multi_fdset(
                multi,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                &mut max_fd
            ),
            CURLM_OK
        );
        assert_eq!(max_fd, -1);

        assert_eq!(curl_multi_timeout(multi, &mut timeout_ms), CURLM_OK);
        assert_eq!(timeout_ms, -1);

        let mut user_tag = 7usize;
        assert_eq!(
            curl_multi_assign(multi, 12, (&mut user_tag as *mut usize).cast()),
            CURLM_OK
        );
        assert_eq!(curl_multi_assign(multi, 12, ptr::null_mut()), CURLM_OK);

        assert_eq!(curl_multi_add_handle(multi, easy), CURLM_OK);
        assert_eq!(curl_multi_timeout(multi, &mut timeout_ms), CURLM_OK);
        assert_eq!(timeout_ms, 0);
        assert_eq!(curl_multi_remove_handle(multi, easy), CURLM_OK);

        assert_eq!(
            curl_multi_socket_action(multi, -1, 0, &mut running),
            CURLM_OK
        );
        assert_eq!(running, 0);

        curl_easy_cleanup(easy);
        curl_multi_cleanup(multi);
    }
}

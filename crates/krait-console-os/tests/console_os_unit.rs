// SPDX-License-Identifier: GPL-3.0-only
use std::ffi::{c_char, c_void, CStr, CString};
use std::ptr;
use std::time::{SystemTime, UNIX_EPOCH};

use krait_console_os::*;
use std::sync::Mutex;

static ACP_TEST_LOCK: Mutex<()> = Mutex::new(());

fn utf16(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn utf16_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[test]
fn test_acp_hal_lifecycle_src_mixer_and_graph() {
    let _acp_guard = ACP_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    unsafe {
        let mut hal = ptr::null_mut();
        assert_eq!(AcpHalCreate(&mut hal), S_OK);
        assert_eq!(AcpHalAllocateShapeContexts(hal, 8 * 1024 * 1024), S_OK);

        let (mut xma, mut opus, mut src, mut eq, mut mix) = (0u64, 0u64, 0u64, 0u64, 0u64);
        assert_eq!(AcpHalCreateXmaContext(48_000, 2, &mut xma), S_OK);
        assert_eq!(AcpHalCreateOpusContext(48_000, 2, &mut opus), S_OK);
        assert_eq!(AcpHalCreateSrcContext(&mut src), S_OK);
        assert_eq!(AcpHalCreateEqContext(&mut eq), S_OK);
        assert_eq!(AcpHalCreateMixerContext(&mut mix), S_OK);

        assert_eq!(AcpHalSubmitXmaPacket(xma, b"xma".as_ptr(), 3), S_OK);
        let mut pos = 0u64;
        assert_eq!(AcpHalGetXmaPosition(xma, &mut pos), S_OK);
        assert_eq!(pos, 512);

        let mut pcm = [1.0f32; 64];
        let mut decoded = 0u32;
        assert_eq!(
            AcpHalDecodeOpusPacket(opus, b"op".as_ptr(), 2, pcm.as_mut_ptr(), 64, &mut decoded),
            S_OK
        );
        assert_eq!(decoded, 32);

        let src_in = [0.0f32, 10.0];
        let mut src_out = [0.0f32; 3];
        assert_eq!(
            AcpHalProcessSrc(src, src_in.as_ptr(), 2, src_out.as_mut_ptr(), 3),
            S_OK
        );
        assert_eq!(src_out, [0.0, 5.0, 10.0]);

        assert_eq!(AcpHalSetMixerGain(mix, 0.5), S_OK);
        let a = [2.0f32, 4.0];
        let b = [6.0f32, 8.0];
        let mut mout = [0.0f32; 2];
        assert_eq!(
            AcpHalMixBuffers(mix, a.as_ptr(), b.as_ptr(), mout.as_mut_ptr(), 2),
            S_OK
        );
        assert_eq!(mout, [4.0, 6.0]);

        assert_eq!(AcpHalConnectNodes(src, eq), S_OK);
        assert_eq!(AcpHalConnectNodes(eq, mix), S_OK);
        assert_eq!(AcpHalDisconnectNodes(src, eq), S_OK);
        assert_eq!(AcpHalSubmitCommands(5), S_OK);
        let (mut sub, mut comp) = (0u64, 0u64);
        assert_eq!(AcpHalQueryQueueStatus(&mut sub, &mut comp), S_OK);
        assert!(sub >= 5 && comp == sub);
        assert_eq!(AcpHalWaitForApuInterrupt(10), S_OK);
        let mut active = 0u32;
        assert_eq!(AcpHalGetApuStatus(&mut active), S_OK);
        assert_eq!(active, 1);

        let (mut used, mut pool) = (0u64, 0u64);
        assert_eq!(AcpHalGetMemoryUsage(&mut used, &mut pool), S_OK);
        assert!(used > 0 && pool >= 8 * 1024 * 1024);

        assert_eq!(AcpHalDestroyMixerContext(mix), S_OK);
        assert_eq!(AcpHalDestroyEqContext(eq), S_OK);
        assert_eq!(AcpHalDestroySrcContext(src), S_OK);
        assert_eq!(AcpHalDestroyOpusContext(opus), S_OK);
        assert_eq!(AcpHalDestroyXmaContext(xma), S_OK);
        assert_eq!(AcpHalReleaseShapeContexts(hal), S_OK);
        assert_eq!(AcpHalRelease(hal), S_OK);
    }
}

#[test]
fn test_combase_x_hstring_guid_and_task_mem() {
    unsafe {
        assert_eq!(CoInitializeEx(ptr::null_mut(), 0), S_OK);
        assert_eq!(RoInitialize(1), S_OK);
        let (mut apt, mut qual) = (0u32, 0u32);
        assert_eq!(CoGetApartmentType(&mut apt, &mut qual), S_OK);
        assert_eq!(apt, 1);
        let mut cookie = ptr::null_mut();
        assert_eq!(CoIncrementMTAUsage(&mut cookie), S_OK);
        assert_eq!(CoDecrementMTAUsage(cookie), S_OK);

        let mem = CoTaskMemAlloc(32);
        assert!(!mem.is_null());
        let mem2 = CoTaskMemRealloc(mem, 64);
        assert!(!mem2.is_null());
        CoTaskMemFree(mem2);

        let mut g = Guid::default();
        assert_eq!(CoCreateGuid(&mut g), S_OK);
        let mut gbuf = [0u16; 64];
        assert_eq!(StringFromGUID2(&g, gbuf.as_mut_ptr(), 64), 39);
        let mut parsed = Guid::default();
        assert_eq!(CLSIDFromString(gbuf.as_ptr(), &mut parsed), S_OK);
        assert_eq!(parsed, g);
        assert_eq!(IIDFromString(gbuf.as_ptr(), &mut parsed), S_OK);
        assert_eq!(parsed, g);

        let s_a = utf16("Hello ");
        let s_b = utf16("Krait");
        let (mut ha, mut hb, mut hdup, mut hcat, mut hsub) = (
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
        );
        assert_eq!(
            WindowsCreateString(s_a.as_ptr(), s_a.len() as u32, &mut ha),
            S_OK
        );
        assert_eq!(
            WindowsCreateStringReference(s_b.as_ptr(), s_b.len() as u32, ptr::null_mut(), &mut hb),
            S_OK
        );
        assert_eq!(WindowsDuplicateString(ha, &mut hdup), S_OK);
        assert_eq!(WindowsIsStringEmpty(ha), 0);
        assert_eq!(WindowsGetStringLen(ha), 6);
        assert_eq!(WindowsConcatString(ha, hb, &mut hcat), S_OK);
        assert_eq!(WindowsGetStringLen(hcat), 11);
        assert_eq!(WindowsSubstring(hcat, 6, &mut hsub), S_OK);
        let mut cmp = 99i32;
        assert_eq!(WindowsCompareStringOrdinal(hsub, hb, &mut cmp), S_OK);
        assert_eq!(cmp, 0);
        let mut raw_len = 0u32;
        let raw_ptr = WindowsGetStringRawBuffer(hsub, &mut raw_len);
        assert_eq!(raw_len, 5);
        assert_eq!(
            String::from_utf16_lossy(std::slice::from_raw_parts(raw_ptr, 5)),
            "Krait"
        );

        assert_eq!(WindowsDeleteString(hsub), S_OK);
        assert_eq!(WindowsDeleteString(hcat), S_OK);
        assert_eq!(WindowsDeleteString(hdup), S_OK);
        assert_eq!(WindowsDeleteString(hb), S_OK);
        assert_eq!(WindowsDeleteString(ha), S_OK);
        assert_eq!(WindowsIsStringEmpty(ptr::null_mut()), 1);

        RoUninitialize();
        CoUninitialize();
    }
}

#[test]
fn test_ws2_32_x_loopback_tcp_udp_events_and_endian() {
    unsafe {
        let mut wsa = [0u8; 16];
        assert_eq!(WSAStartup(0x0202, wsa.as_mut_ptr()), 0);
        assert_eq!(ws2x_ntohs(ws2x_htons(0x1234)), 0x1234);
        assert_eq!(ws2x_ntohl(ws2x_htonl(0x1234_5678)), 0x1234_5678);

        let ev = WSACreateEvent();
        assert!(!ev.is_null());
        let hs = [ev];
        assert_eq!(WSAWaitForMultipleEvents(1, hs.as_ptr(), 0, 0, 0), 0x102);
        assert_eq!(WSASetEvent(ev), 1);
        assert_eq!(WSAWaitForMultipleEvents(1, hs.as_ptr(), 0, 0, 0), 0);
        assert_eq!(WSAResetEvent(ev), 1);
        assert_eq!(WSACloseEvent(ev), 1);

        // Real UDP loopback round-trip.
        let s1 = ws2x_socket(libc::AF_INET, libc::SOCK_DGRAM, 0);
        let s2 = ws2x_socket(libc::AF_INET, libc::SOCK_DGRAM, 0);
        assert!(s1 >= 0 && s2 >= 0);
        let mut addr: libc::sockaddr_in = std::mem::zeroed();
        addr.sin_family = libc::AF_INET as u16;
        addr.sin_port = 0;
        let ip = CString::new("127.0.0.1").unwrap();
        assert_eq!(
            ws2x_inet_pton(libc::AF_INET, ip.as_ptr(), (&raw mut addr.sin_addr).cast()),
            1
        );
        let mut alen = core::mem::size_of::<libc::sockaddr_in>() as u32;
        assert_eq!(
            ws2x_bind(s1, (&addr as *const libc::sockaddr_in).cast(), alen),
            0
        );
        assert_eq!(
            ws2x_getsockname(s1, (&mut addr as *mut libc::sockaddr_in).cast(), &mut alen),
            0
        );
        let msg = b"krait-udp";
        assert_eq!(
            ws2x_sendto(
                s2,
                msg.as_ptr().cast(),
                msg.len(),
                0,
                (&addr as *const libc::sockaddr_in).cast(),
                alen
            ),
            msg.len() as i32
        );
        let mut rx = [0u8; 32];
        let mut from: libc::sockaddr_in = std::mem::zeroed();
        let mut flen = core::mem::size_of::<libc::sockaddr_in>() as u32;
        let n = ws2x_recvfrom(
            s1,
            rx.as_mut_ptr().cast(),
            rx.len(),
            0,
            (&mut from as *mut libc::sockaddr_in).cast(),
            &mut flen,
        );
        assert_eq!(n, msg.len() as i32);
        assert_eq!(&rx[..n as usize], msg);

        let mut str_buf = [0 as c_char; 64];
        let mut str_len = 64u32;
        assert_eq!(
            WSAAddressToStringA(
                (&addr as *const libc::sockaddr_in).cast(),
                alen,
                ptr::null_mut(),
                str_buf.as_mut_ptr(),
                &mut str_len
            ),
            0
        );
        let expected_addr_str = format!("127.0.0.1:{}", u16::from_be(addr.sin_port));
        assert_eq!(
            CStr::from_ptr(str_buf.as_ptr()).to_str().unwrap(),
            expected_addr_str
        );
        let w_ip = utf16_null("127.0.0.1");
        let mut parsed: libc::sockaddr_in = std::mem::zeroed();
        let mut plen = core::mem::size_of::<libc::sockaddr_in>() as i32;
        assert_eq!(
            WSAStringToAddressW(
                w_ip.as_ptr(),
                libc::AF_INET,
                ptr::null_mut(),
                (&mut parsed as *mut libc::sockaddr_in).cast(),
                &mut plen
            ),
            0
        );

        assert_eq!(closesocket(s1), 0);
        assert_eq!(closesocket(s2), 0);
        assert_eq!(WSACleanup(), 0);
    }
}

#[test]
fn test_toolhelpx_and_dbghelpx() {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dump_path = std::env::temp_dir().join(format!("krait_minidump_{stamp}.dmp"));
    unsafe {
        let snap = CreateToolhelp32Snapshot(0, 0);
        assert!(!snap.is_null());
        let mut me = ModuleEntry32A::default();
        assert_eq!(Module32First(snap, &mut me), 1);
        assert!(me.mod_base_addr > 0);
        let mut tid = 0u32;
        assert_eq!(Thread32First(snap, &mut tid), 1);
        assert!(tid > 0);
        let mut pid = 0u32;
        assert_eq!(Process32First(snap, &mut pid), 1);
        assert_eq!(pid, libc::getpid() as u32);
        let mut src_val = 0x1122_3344u32;
        let mut dst_val = 0u32;
        let mut rd = 0usize;
        assert_eq!(
            Toolhelp32ReadProcessMemory(
                pid,
                &mut src_val as *mut _ as *const c_void,
                &mut dst_val as *mut _ as *mut c_void,
                4,
                &mut rd
            ),
            1
        );
        assert_eq!(dst_val, 0x1122_3344);
        assert_eq!(rd, 4);

        assert_eq!(SymInitialize(ptr::null_mut(), ptr::null(), 1), 1);
        SymSetOptions(0x10);
        assert_eq!(SymGetOptions(), 0x10);
        let sp = CString::new("/symbols").unwrap();
        assert_eq!(SymSetSearchPath(ptr::null_mut(), sp.as_ptr()), 1);
        let mut sbuf = [0 as c_char; 64];
        assert_eq!(SymGetSearchPath(ptr::null_mut(), sbuf.as_mut_ptr(), 64), 1);
        assert_eq!(CStr::from_ptr(sbuf.as_ptr()).to_str().unwrap(), "/symbols");

        let mod_base = SymLoadModuleEx(
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null(),
            ptr::null(),
            0x4000_0000,
            0x20000,
            ptr::null_mut(),
            0,
        );
        assert_eq!(mod_base, 0x4000_0000);
        assert_eq!(
            SymGetModuleBase64(ptr::null_mut(), 0x4000_1234),
            0x4000_0000
        );
        assert_eq!(
            SymFromAddr(
                ptr::null_mut(),
                0x4000_1234,
                ptr::null_mut(),
                sbuf.as_mut_ptr(),
                64
            ),
            1
        );
        assert_eq!(
            CStr::from_ptr(sbuf.as_ptr()).to_str().unwrap(),
            "sub_40001234"
        );
        assert_eq!(SymUnloadModule64(ptr::null_mut(), 0x4000_0000), 1);

        let dpath_c = CString::new(dump_path.to_str().unwrap()).unwrap();
        assert_eq!(
            MiniDumpWriteDump(
                ptr::null_mut(),
                pid,
                dpath_c.as_ptr(),
                0,
                ptr::null(),
                ptr::null(),
                ptr::null()
            ),
            1
        );
        let bytes = std::fs::read(&dump_path).unwrap();
        assert_eq!(&bytes[0..4], b"MDMP");
        assert_eq!(bytes.len(), 32);

        assert_eq!(SymCleanup(ptr::null_mut()), 1);
    }
    let _ = std::fs::remove_file(&dump_path);
}

#[test]
fn test_dxcompiler_xs_dxbc_reflection() {
    // Build minimal valid DXBC container with 1 chunk ("DXIL", 4 bytes).
    let mut dxbc = [0u8; 32 + 4 + 8 + 4];
    dxbc[0..4].copy_from_slice(b"DXBC");
    dxbc[28..32].copy_from_slice(&1u32.to_le_bytes());
    dxbc[32..36].copy_from_slice(&36u32.to_le_bytes());
    dxbc[36..40].copy_from_slice(b"DXIL");
    dxbc[40..44].copy_from_slice(&4u32.to_le_bytes());
    dxbc[44..48].copy_from_slice(&[0xDE, 0xAD, 0xBE, 0xEF]);

    unsafe {
        let mut refl_raw: *mut c_void = ptr::null_mut();
        assert_eq!(
            DxcCreateInstance(
                &CLSID_DXC_CONTAINER_REFLECTION,
                &IID_IDXC_CONTAINER_REFLECTION,
                &mut refl_raw
            ),
            S_OK
        );
        let refl = refl_raw as *mut DxcObj;
        let vt = &*((*refl).vtbl as *const IDxcReflectionVtbl);
        assert_eq!((vt.Load)(refl, dxbc.as_ptr(), dxbc.len()), S_OK);
        let mut count = 0u32;
        assert_eq!((vt.GetPartCount)(refl, &mut count), S_OK);
        assert_eq!(count, 1);
        let mut kind = 0u32;
        assert_eq!((vt.GetPartKind)(refl, 0, &mut kind), S_OK);
        assert_eq!(kind, u32::from_le_bytes(*b"DXIL"));
        let mut blob: *mut DxcObj = ptr::null_mut();
        assert_eq!((vt.GetPartContent)(refl, 0, &mut blob), S_OK);
        let bvt = &*((*blob).vtbl as *const IDxcBlobVtbl);
        assert_eq!((bvt.GetBufferSize)(blob), 4);
        assert_eq!((bvt.Release)(blob), 0);
        assert_eq!((vt.Release)(refl), 0);
    }
}

#[test]
fn test_d3d11_x_device_context_dma_and_swapchain() {
    unsafe {
        let (mut dev, mut ctx, mut sc) = (ptr::null_mut(), ptr::null_mut(), ptr::null_mut());
        assert_eq!(
            D3D11XCreateDeviceXAndSwapChain(&mut dev, &mut ctx, &mut sc),
            S_OK
        );
        assert_eq!(D3D11XGetDeviceRemovedReason(dev), S_OK);

        let dvt = &*((*dev).vtbl as *const ID3D11DeviceXVtbl);
        let cvt = &*((*ctx).vtbl as *const ID3D11ContextXVtbl);
        let svt = &*((*sc).vtbl as *const IDXGISwapChainXVtbl);

        let mut esram = 0u64;
        assert_eq!((dvt.GetEsramBudget)(dev, &mut esram), S_OK);
        assert_eq!(esram, 32 * 1024 * 1024);

        let init = [1u8, 2, 3, 4];
        let (mut b1, mut b2) = (ptr::null_mut(), ptr::null_mut());
        assert_eq!((dvt.CreateBuffer)(dev, 4, init.as_ptr(), &mut b1), S_OK);
        assert_eq!(
            (dvt.CreatePlacementBuffer)(dev, 4, 0x1000_0000, &mut b2),
            S_OK
        );
        assert_eq!((cvt.CopyResource)(ctx, b2, b1), S_OK);
        let mut mapped = ptr::null_mut();
        assert_eq!((cvt.MapResource)(ctx, b2, &mut mapped), S_OK);
        assert_eq!(std::slice::from_raw_parts(mapped, 4), &init);
        assert_eq!((cvt.UnmapResource)(ctx, b2), S_OK);
        assert_eq!((cvt.DmaFill)(ctx, b2, 0xAA, 4), S_OK);
        assert_eq!((cvt.MapResource)(ctx, b2, &mut mapped), S_OK);
        assert_eq!(std::slice::from_raw_parts(mapped, 4), &[0xAA; 4]);
        assert_eq!((cvt.UnmapResource)(ctx, b2), S_OK);

        assert_eq!((svt.PresentX)(sc, 1, 0), S_OK);
        assert_eq!((svt.GetFrameCount)(sc), 1);

        // Expanded D3D11.X: Texture2D, ShaderObject, DeferredContext, CommandList, DmaCopy, Wait, Flush, FastSemantics, Stats.
        let (mut tex, mut shd, mut dctx, mut cl) = (
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
        );
        let tex_init = [1u8, 2, 3, 4, 5, 6, 7, 8];
        assert_eq!(
            (dvt.CreateTexture2D)(dev, 2, 1, 4, tex_init.as_ptr(), &mut tex),
            S_OK
        );
        let shader_bytes = [0x44u8, 0x58, 0x42, 0x43];
        assert_eq!(
            (dvt.CreateShaderObject)(dev, shader_bytes.as_ptr(), shader_bytes.len(), &mut shd),
            S_OK
        );
        assert_eq!((dvt.CreateDeferredContext)(dev, &mut dctx), S_OK);
        let dcvt = &*((*dctx).vtbl as *const ID3D11ContextXVtbl);
        assert_eq!((dcvt.SetFastSemantics)(dctx, 1), S_OK);

        let mut dst_tex = ptr::null_mut();
        assert_eq!(
            (dvt.CreateTexture2D)(dev, 2, 1, 4, ptr::null(), &mut dst_tex),
            S_OK
        );
        assert_eq!((dcvt.DmaFill)(dctx, dst_tex, 0x55, 8), S_OK);
        assert_eq!((dcvt.DmaCopy)(dctx, dst_tex, 4, tex, 0, 4), S_OK);
        assert_eq!((dcvt.FinishCommandList)(dctx, 0, &mut cl), S_OK);

        // Deferred ops must not take effect until ExecuteCommandList runs.
        assert_eq!((cvt.MapResource)(ctx, dst_tex, &mut mapped), S_OK);
        assert_eq!(std::slice::from_raw_parts(mapped, 8), &[0u8; 8]);
        assert_eq!((cvt.UnmapResource)(ctx, dst_tex), S_OK);

        assert_eq!((cvt.ExecuteCommandList)(ctx, cl, 0), S_OK);
        assert_eq!((cvt.InsertWaitUntilIdle)(ctx), S_OK);
        assert_eq!(
            (cvt.FlushCpuCacheRange)(ctx, tex_init.as_ptr().cast(), 8),
            S_OK
        );
        assert_eq!((cvt.MapResource)(ctx, dst_tex, &mut mapped), S_OK);
        assert_eq!(
            std::slice::from_raw_parts(mapped, 8),
            &[0x55, 0x55, 0x55, 0x55, 1, 2, 3, 4]
        );
        assert_eq!((cvt.UnmapResource)(ctx, dst_tex), S_OK);

        let mut stats = D3D11XDeviceStats::default();
        assert_eq!(D3D11XGetDeviceStats(dev, &mut stats), S_OK);
        assert_eq!(stats.textures_created, 2);
        assert_eq!(stats.shaders_created, 1);
        assert_eq!(stats.deferred_contexts_created, 1);
        assert_eq!(stats.cmd_lists_executed, 1);
        assert_eq!(stats.dma_copies, 1);
        assert_eq!(stats.waits_inserted, 1);
        assert_eq!(stats.cache_flushes, 1);

        assert_eq!(D3D11XRelease(cl), 0);
        assert_eq!(D3D11XRelease(dst_tex), 0);
        assert_eq!(D3D11XRelease(dctx), 0);
        assert_eq!(D3D11XRelease(shd), 0);
        assert_eq!(D3D11XRelease(tex), 0);
        assert_eq!(D3D11XRelease(b2), 0);
        assert_eq!(D3D11XRelease(b1), 0);
        assert_eq!(D3D11XRelease(sc), 0);
        assert_eq!(D3D11XRelease(ctx), 0);
        assert_eq!(D3D11XRelease(dev), 0);
    }
}

#[test]
fn test_console_os_hardening_regressions() {
    unsafe {
        // 1. D3D11.X deferred ops keep resources alive after caller releases handles.
        let (mut dev, mut ctx) = (ptr::null_mut(), ptr::null_mut());
        assert_eq!(D3D11XCreateDeviceX(&mut dev, &mut ctx), S_OK);
        let dvt = &*((*dev).vtbl as *const ID3D11DeviceXVtbl);
        let cvt = &*((*ctx).vtbl as *const ID3D11ContextXVtbl);
        let mut dctx = ptr::null_mut();
        assert_eq!((dvt.CreateDeferredContext)(dev, &mut dctx), S_OK);
        let dcvt = &*((*dctx).vtbl as *const ID3D11ContextXVtbl);
        let (mut src_r, mut dst_r, mut cl) = (ptr::null_mut(), ptr::null_mut(), ptr::null_mut());
        let seed = [1u8, 2, 3, 4];
        assert_eq!((dvt.CreateBuffer)(dev, 4, seed.as_ptr(), &mut src_r), S_OK);
        assert_eq!((dvt.CreateBuffer)(dev, 4, ptr::null(), &mut dst_r), S_OK);
        assert_eq!((dcvt.CopyResource)(dctx, dst_r, src_r), S_OK);
        assert_eq!((dcvt.FinishCommandList)(dctx, 0, &mut cl), S_OK);
        assert_eq!(D3D11XRelease(src_r), 0);
        assert_eq!(D3D11XRelease(dst_r), 0);
        assert_eq!((cvt.ExecuteCommandList)(ctx, cl, 0), S_OK);
        assert_eq!(D3D11XRelease(cl), 0);
        assert_eq!(D3D11XRelease(dctx), 0);
        assert_eq!(D3D11XRelease(ctx), 0);
        assert_eq!(D3D11XRelease(dev), 0);

        // 2. ACP: in_frames=1 fills entire dst; destroying contexts reclaims used_bytes.
        {
            let _acp_guard = ACP_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            let mut hal = ptr::null_mut();
            assert_eq!(AcpHalCreate(&mut hal), S_OK);
            assert_eq!(AcpHalReleaseShapeContexts(hal), S_OK);
            let mut src_ctx = 0u64;
            assert_eq!(AcpHalCreateSrcContext(&mut src_ctx), S_OK);
            let mut used = 0u64;
            let mut pool = 0u64;
            assert_eq!(AcpHalGetMemoryUsage(&mut used, &mut pool), S_OK);
            assert_eq!(used, 1024);
            let s_in = [7.5f32];
            let mut s_out = [0.0f32; 4];
            assert_eq!(
                AcpHalProcessSrc(src_ctx, s_in.as_ptr(), 1, s_out.as_mut_ptr(), 4),
                S_OK
            );
            assert_eq!(s_out, [7.5, 7.5, 7.5, 7.5]);
            assert_eq!(AcpHalDestroySrcContext(src_ctx), S_OK);
            assert_eq!(AcpHalGetMemoryUsage(&mut used, &mut pool), S_OK);
            assert_eq!(used, 0);
            assert_eq!(AcpHalRelease(hal), S_OK);
        }

        // 3. CoCreateInstanceFromApp handles MULTI_QI array without clobbering p_iid.
        let iid = IID_IUNKNOWN;
        let mut mqi = [
            MultiQi {
                p_iid: &iid,
                p_itf: std::ptr::dangling_mut::<c_void>(),
                hr: 0,
                _pad: 0,
            },
            MultiQi {
                p_iid: &iid,
                p_itf: std::ptr::dangling_mut::<c_void>(),
                hr: 0,
                _pad: 0,
            },
        ];
        assert_eq!(
            CoCreateInstanceFromApp(
                &iid,
                ptr::null_mut(),
                1,
                ptr::null_mut(),
                2,
                mqi.as_mut_ptr()
            ),
            CLASS_E_CLASSNOTAVAILABLE
        );
        for entry in &mqi {
            assert_eq!(entry.p_iid, &iid as *const Guid);
            assert!(entry.p_itf.is_null());
            assert_eq!(entry.hr, CLASS_E_CLASSNOTAVAILABLE);
        }

        // 4. ws2_32_x: negative out_len, IPv6 AF translation, FIONBIO, WSAPoll, and select.
        let mut wsa = [0u8; 16];
        assert_eq!(WSAStartup(0x0202, wsa.as_mut_ptr()), 0);
        let ip4 = CString::new("127.0.0.1").unwrap();
        let mut addr4: libc::sockaddr_in = std::mem::zeroed();
        let mut neg_len = -1i32;
        assert_eq!(
            WSAStringToAddressA(
                ip4.as_ptr(),
                libc::AF_INET,
                ptr::null_mut(),
                (&mut addr4 as *mut libc::sockaddr_in).cast(),
                &mut neg_len
            ),
            -1
        );
        let ip6 = CString::new("::1").unwrap();
        let mut addr6: libc::sockaddr_in6 = std::mem::zeroed();
        let mut len6 = core::mem::size_of::<libc::sockaddr_in6>() as i32;
        assert_eq!(
            WSAStringToAddressA(
                ip6.as_ptr(),
                libc::AF_INET6,
                ptr::null_mut(),
                (&mut addr6 as *mut libc::sockaddr_in6).cast(),
                &mut len6
            ),
            0
        );
        let mut addr6w: libc::sockaddr_in6 = std::mem::zeroed();
        let mut len6w = core::mem::size_of::<libc::sockaddr_in6>() as i32;
        assert_eq!(
            WSAStringToAddressA(
                ip6.as_ptr(),
                WIN_AF_INET6,
                ptr::null_mut(),
                (&mut addr6w as *mut libc::sockaddr_in6).cast(),
                &mut len6w
            ),
            0
        );
        assert_eq!(addr6w.sin6_family, WIN_AF_INET6 as u16);

        let rx = ws2x_socket(libc::AF_INET, libc::SOCK_DGRAM, 0);
        let tx = ws2x_socket(libc::AF_INET, libc::SOCK_DGRAM, 0);
        assert!(rx >= 0 && tx >= 0);
        let mut nb = 1u32;
        assert_eq!(ioctlsocket(rx, u64::from(WIN_FIONBIO), &mut nb), 0);

        let mut bind_addr: libc::sockaddr_in = std::mem::zeroed();
        bind_addr.sin_family = libc::AF_INET as u16;
        assert_eq!(
            ws2x_inet_pton(
                libc::AF_INET,
                ip4.as_ptr(),
                (&raw mut bind_addr.sin_addr).cast()
            ),
            1
        );
        let mut alen = core::mem::size_of::<libc::sockaddr_in>() as u32;
        assert_eq!(
            ws2x_bind(rx, (&bind_addr as *const libc::sockaddr_in).cast(), alen),
            0
        );
        assert_eq!(
            ws2x_getsockname(
                rx,
                (&mut bind_addr as *mut libc::sockaddr_in).cast(),
                &mut alen
            ),
            0
        );
        let payload = b"poll-ok";
        assert_eq!(
            ws2x_sendto(
                tx,
                payload.as_ptr().cast(),
                payload.len(),
                0,
                (&bind_addr as *const libc::sockaddr_in).cast(),
                alen
            ),
            payload.len() as i32
        );

        let mut pfd = WsaPollFd {
            fd: rx,
            events: WSA_POLLIN,
            revents: 0,
        };
        assert_eq!(WSAPoll(&mut pfd, 1, 250), 1);
        assert_ne!(pfd.revents & WSA_POLLRDNORM, 0);

        let mut rset = WsaFdSet {
            fd_count: 1,
            ..Default::default()
        };
        rset.fd_array[0] = rx;
        let mut tv = WsaTimeval {
            tv_sec: 0,
            tv_usec: 250_000,
        };
        assert_eq!(
            ws2x_select(0, &mut rset, ptr::null_mut(), ptr::null_mut(), &mut tv),
            1
        );
        assert_eq!(rset.fd_count, 1);
        assert_eq!(rset.fd_array[0], rx);

        assert_eq!(closesocket(rx), 0);
        assert_eq!(closesocket(tx), 0);
        assert_eq!(WSACleanup(), 0);
    }
}

#[test]
fn test_console_os_audit_regressions() {
    unsafe {
        // 1. WinAddrInfo struct offsets & ws2x_getaddrinfo/ws2x_freeaddrinfo round-trip (IPv4 + IPv6).
        assert_eq!(core::mem::offset_of!(WinAddrInfo, ai_canonname), 24);
        assert_eq!(core::mem::offset_of!(WinAddrInfo, ai_addr), 32);
        let mut wsa = [0u8; 16];
        assert_eq!(WSAStartup(0x0202, wsa.as_mut_ptr()), 0);
        let host4 = CString::new("127.0.0.1").unwrap();
        let serv = CString::new("8080").unwrap();
        let hints4 = WinAddrInfo {
            ai_flags: 0,
            ai_family: libc::AF_INET,
            ai_socktype: libc::SOCK_STREAM,
            ai_protocol: 0,
            ai_addrlen: 0,
            ai_canonname: ptr::null_mut(),
            ai_addr: ptr::null_mut(),
            ai_next: ptr::null_mut(),
        };
        let mut res4: *mut WinAddrInfo = ptr::null_mut();
        assert_eq!(
            ws2x_getaddrinfo(host4.as_ptr(), serv.as_ptr(), &hints4, &mut res4),
            0
        );
        assert!(!res4.is_null());
        assert_eq!((*res4).ai_family, libc::AF_INET);
        assert!(!(*res4).ai_addr.is_null());
        assert_eq!(
            u16::from_be((*(*res4).ai_addr.cast::<libc::sockaddr_in>()).sin_port),
            8080
        );
        ws2x_freeaddrinfo(res4);

        let host6 = CString::new("::1").unwrap();
        let hints6 = WinAddrInfo {
            ai_flags: 0,
            ai_family: WIN_AF_INET6,
            ai_socktype: libc::SOCK_STREAM,
            ai_protocol: 0,
            ai_addrlen: 0,
            ai_canonname: ptr::null_mut(),
            ai_addr: ptr::null_mut(),
            ai_next: ptr::null_mut(),
        };
        let mut res6: *mut WinAddrInfo = ptr::null_mut();
        assert_eq!(
            ws2x_getaddrinfo(host6.as_ptr(), serv.as_ptr(), &hints6, &mut res6),
            0
        );
        assert!(!res6.is_null());
        assert_eq!((*res6).ai_family, WIN_AF_INET6);
        assert_eq!((*(*res6).ai_addr).sa_family, WIN_AF_INET6 as u16);
        ws2x_freeaddrinfo(res6);

        // 2. Non-blocking recv sets WSAEWOULDBLOCK; WIN_SOL_SOCKET / SO_REUSEADDR / SO_RCVTIMEO / SO_LINGER.
        let s = ws2x_socket(libc::AF_INET, libc::SOCK_DGRAM, 0);
        assert!(s >= 0);
        let mut nb = 1u32;
        assert_eq!(ioctlsocket(s, u64::from(WIN_FIONBIO), &mut nb), 0);
        let mut rx_buf = [0u8; 8];
        assert_eq!(ws2x_recv(s, rx_buf.as_mut_ptr().cast(), 8, 0), -1);
        assert_eq!(WSAGetLastError(), WSAEWOULDBLOCK);

        let reuse = 1i32;
        assert_eq!(
            ws2x_setsockopt(
                s,
                WIN_SOL_SOCKET,
                WIN_SO_REUSEADDR,
                (&reuse as *const i32).cast(),
                core::mem::size_of::<i32>() as u32
            ),
            0
        );
        let timeout_ms = 250u32;
        assert_eq!(
            ws2x_setsockopt(
                s,
                WIN_SOL_SOCKET,
                WIN_SO_RCVTIMEO,
                (&timeout_ms as *const u32).cast(),
                core::mem::size_of::<u32>() as u32
            ),
            0
        );
        let mut got_timeout = 0u32;
        let mut opt_len = core::mem::size_of::<u32>() as u32;
        assert_eq!(
            ws2x_getsockopt(
                s,
                WIN_SOL_SOCKET,
                WIN_SO_RCVTIMEO,
                (&mut got_timeout as *mut u32).cast(),
                &mut opt_len
            ),
            0
        );
        assert!(got_timeout >= 240);

        let linger = WinLinger {
            l_onoff: 1,
            l_linger: 3,
        };
        assert_eq!(
            ws2x_setsockopt(
                s,
                WIN_SOL_SOCKET,
                WIN_SO_LINGER,
                (&linger as *const WinLinger).cast(),
                core::mem::size_of::<WinLinger>() as u32
            ),
            0
        );
        let mut got_linger = WinLinger::default();
        let mut l_len = core::mem::size_of::<WinLinger>() as u32;
        assert_eq!(
            ws2x_getsockopt(
                s,
                WIN_SOL_SOCKET,
                WIN_SO_LINGER,
                (&mut got_linger as *mut WinLinger).cast(),
                &mut l_len
            ),
            0
        );
        assert_eq!(got_linger, linger);
        assert_eq!(closesocket(s), 0);

        // 3. WSAWaitForMultipleEvents wait_all + cross-thread Condvar wakeup.
        let e1 = WSACreateEvent();
        let e2 = WSACreateEvent();
        let hs = [e1, e2];
        assert_eq!(WSASetEvent(e1), 1);
        assert_eq!(
            WSAWaitForMultipleEvents(2, hs.as_ptr(), 1, 0, 0),
            WSA_WAIT_TIMEOUT
        );
        let e2_addr = e2 as usize;
        let sig = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(20));
            WSASetEvent(e2_addr as *mut c_void);
        });
        assert_eq!(WSAWaitForMultipleEvents(2, hs.as_ptr(), 1, 2000, 0), 0);
        sig.join().unwrap();
        assert_eq!(WSACloseEvent(e1), 1);
        assert_eq!(WSACloseEvent(e2), 1);

        // 4. WSAAddressToStringA/WSAStringToAddressA port formatting/parsing and *out_len updates.
        let mut sin4: libc::sockaddr_in = std::mem::zeroed();
        let mut len4 = core::mem::size_of::<libc::sockaddr_in>() as i32;
        let s4 = CString::new("127.0.0.1:8080").unwrap();
        assert_eq!(
            WSAStringToAddressA(
                s4.as_ptr(),
                libc::AF_INET,
                ptr::null_mut(),
                (&mut sin4 as *mut libc::sockaddr_in).cast(),
                &mut len4
            ),
            0
        );
        assert_eq!(u16::from_be(sin4.sin_port), 8080);
        let mut tiny = [0 as c_char; 4];
        let mut tiny_len = 4u32;
        assert_eq!(
            WSAAddressToStringA(
                (&sin4 as *const libc::sockaddr_in).cast(),
                core::mem::size_of::<libc::sockaddr_in>() as u32,
                ptr::null_mut(),
                tiny.as_mut_ptr(),
                &mut tiny_len
            ),
            -1
        );
        assert_eq!(tiny_len, "127.0.0.1:8080".len() as u32 + 1);
        let mut full = [0 as c_char; 64];
        let mut full_len = 64u32;
        assert_eq!(
            WSAAddressToStringA(
                (&sin4 as *const libc::sockaddr_in).cast(),
                core::mem::size_of::<libc::sockaddr_in>() as u32,
                ptr::null_mut(),
                full.as_mut_ptr(),
                &mut full_len
            ),
            0
        );
        assert_eq!(
            CStr::from_ptr(full.as_ptr()).to_str().unwrap(),
            "127.0.0.1:8080"
        );
        sin4.sin_port = 0;
        full_len = 64;
        assert_eq!(
            WSAAddressToStringA(
                (&sin4 as *const libc::sockaddr_in).cast(),
                core::mem::size_of::<libc::sockaddr_in>() as u32,
                ptr::null_mut(),
                full.as_mut_ptr(),
                &mut full_len
            ),
            0
        );
        assert_eq!(CStr::from_ptr(full.as_ptr()).to_str().unwrap(), "127.0.0.1");

        let mut sin6: libc::sockaddr_in6 = std::mem::zeroed();
        let mut len6 = core::mem::size_of::<libc::sockaddr_in6>() as i32;
        let s6 = CString::new("[::1]:8080").unwrap();
        assert_eq!(
            WSAStringToAddressA(
                s6.as_ptr(),
                WIN_AF_INET6,
                ptr::null_mut(),
                (&mut sin6 as *mut libc::sockaddr_in6).cast(),
                &mut len6
            ),
            0
        );
        assert_eq!(sin6.sin6_family, WIN_AF_INET6 as u16);
        assert_eq!(u16::from_be(sin6.sin6_port), 8080);
        full_len = 64;
        assert_eq!(
            WSAAddressToStringA(
                (&sin6 as *const libc::sockaddr_in6).cast(),
                core::mem::size_of::<libc::sockaddr_in6>() as u32,
                ptr::null_mut(),
                full.as_mut_ptr(),
                &mut full_len
            ),
            0
        );
        assert_eq!(
            CStr::from_ptr(full.as_ptr()).to_str().unwrap(),
            "[::1]:8080"
        );
        assert_eq!(WSACleanup(), 0);

        // 5. DxcCreateInstance rejects unimplemented CLSIDs and mismatched IIDs.
        let mut out_dxc = ptr::dangling_mut::<c_void>();
        assert_eq!(
            DxcCreateInstance(&CLSID_DXC_COMPILER, &IID_IUNKNOWN, &mut out_dxc),
            CLASS_E_CLASSNOTAVAILABLE
        );
        assert!(out_dxc.is_null());
        assert_eq!(
            DxcCreateInstance(&CLSID_DXC_UTILS, &IID_IUNKNOWN, &mut out_dxc),
            CLASS_E_CLASSNOTAVAILABLE
        );
        assert_eq!(
            DxcCreateInstance(&CLSID_DXC_VALIDATOR, &IID_IUNKNOWN, &mut out_dxc),
            CLASS_E_CLASSNOTAVAILABLE
        );
        assert_eq!(
            DxcCreateInstance(
                &CLSID_DXC_CONTAINER_REFLECTION,
                &IID_IDXC_VALIDATOR,
                &mut out_dxc
            ),
            E_NOINTERFACE
        );

        // 6. CoCreateFreeThreadedMarshaler returns E_NOTIMPL; fast-pass WindowsCreateStringReference.
        let mut marsh = ptr::dangling_mut::<c_void>();
        assert_eq!(
            CoCreateFreeThreadedMarshaler(ptr::null_mut(), &mut marsh),
            E_NOTIMPL
        );
        assert!(marsh.is_null());
        let src_w = utf16_null("FastPass");
        let mut hdr = HStringHeader {
            flags: 0,
            length: 0,
            padding1: 0,
            padding2: 0,
            data: ptr::null(),
        };
        let mut hs_ref = ptr::null_mut();
        assert_eq!(
            WindowsCreateStringReference(
                src_w.as_ptr(),
                8,
                (&mut hdr as *mut HStringHeader).cast(),
                &mut hs_ref
            ),
            S_OK
        );
        assert_eq!(hs_ref, (&mut hdr as *mut HStringHeader).cast());
        let mut hs_dup = ptr::null_mut();
        assert_eq!(WindowsDuplicateString(hs_ref, &mut hs_dup), S_OK);
        assert_ne!(hs_dup, hs_ref);
        assert_eq!(WindowsGetStringLen(hs_dup), 8);
        assert_eq!(WindowsDeleteString(hs_ref), S_OK); // no-op for fast-pass reference
        assert_eq!(WindowsDeleteString(hs_dup), S_OK);

        // 7. ImageDirectoryEntryToData validates Magic & NumberOfRvaAndSizes; Toolhelp safety & close.
        let mut fake_pe = vec![0u8; 512];
        fake_pe[0..2].copy_from_slice(b"MZ");
        fake_pe[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        fake_pe[0x80..0x84].copy_from_slice(b"PE\0\0");
        // SizeOfOptionalHeader = 112 (no data directories), bad Magic = 0x9999.
        fake_pe[0x80 + 20..0x80 + 22].copy_from_slice(&112u16.to_le_bytes());
        fake_pe[0x80 + 24..0x80 + 26].copy_from_slice(&0x9999u16.to_le_bytes());
        let mut dir_sz = 99u32;
        assert!(
            ImageDirectoryEntryToData(fake_pe.as_mut_ptr().cast(), 1, 0, &mut dir_sz).is_null()
        );
        assert_eq!(dir_sz, 0);
        // Valid PE32+ Magic = 0x020B, NumberOfRvaAndSizes = 1, SizeOfOptionalHeader = 120.
        fake_pe[0x80 + 20..0x80 + 22].copy_from_slice(&120u16.to_le_bytes());
        fake_pe[0x80 + 24..0x80 + 26].copy_from_slice(&0x020Bu16.to_le_bytes());
        fake_pe[0x80 + 24 + 108..0x80 + 24 + 112].copy_from_slice(&1u32.to_le_bytes());
        assert!(
            ImageDirectoryEntryToData(fake_pe.as_mut_ptr().cast(), 1, 1, &mut dir_sz).is_null()
        );

        let mut dst_unmapped = [0u8; 8];
        let mut rd = 99usize;
        assert_eq!(
            Toolhelp32ReadProcessMemory(
                0,
                0x1000usize as *const c_void,
                dst_unmapped.as_mut_ptr().cast(),
                8,
                &mut rd
            ),
            0
        );
        assert_eq!(rd, 0);
        let mut overlap = [1u8, 2, 3, 4, 5, 6, 7, 8];
        let mut ov_rd = 0usize;
        assert_eq!(
            Toolhelp32ReadProcessMemory(
                0,
                overlap.as_ptr().cast(),
                overlap.as_mut_ptr().add(2).cast(),
                4,
                &mut ov_rd
            ),
            1
        );
        assert_eq!(ov_rd, 4);
        assert_eq!(overlap, [1, 2, 1, 2, 3, 4, 7, 8]);

        let snap = CreateToolhelp32Snapshot(0, 0);
        assert!(!snap.is_null());
        assert_eq!(CloseToolhelp32Snapshot(snap), 1);
        assert_eq!(CloseToolhelp32Snapshot(snap), 0);

        // 8. D3D11.X rejects immediate DmaFill/CopyResource while mapped, succeeds after Unmap.
        let (mut dev, mut ctx) = (ptr::null_mut(), ptr::null_mut());
        assert_eq!(D3D11XCreateDeviceX(&mut dev, &mut ctx), S_OK);
        let dvt = &*((*dev).vtbl as *const ID3D11DeviceXVtbl);
        let cvt = &*((*ctx).vtbl as *const ID3D11ContextXVtbl);
        let (mut r1, mut r2) = (ptr::null_mut(), ptr::null_mut());
        assert_eq!((dvt.CreateBuffer)(dev, 4, ptr::null(), &mut r1), S_OK);
        assert_eq!((dvt.CreateBuffer)(dev, 4, ptr::null(), &mut r2), S_OK);
        let mut mapped = ptr::null_mut();
        assert_eq!((cvt.MapResource)(ctx, r1, &mut mapped), S_OK);
        assert_eq!((cvt.DmaFill)(ctx, r1, 0xCC, 4), E_INVALIDARG);
        assert_eq!((cvt.CopyResource)(ctx, r2, r1), E_INVALIDARG);
        assert_eq!((cvt.UnmapResource)(ctx, r1), S_OK);
        assert_eq!((cvt.DmaFill)(ctx, r1, 0xCC, 4), S_OK);
        assert_eq!((cvt.CopyResource)(ctx, r2, r1), S_OK);
        assert_eq!(D3D11XRelease(r2), 0);
        assert_eq!(D3D11XRelease(r1), 0);
        assert_eq!(D3D11XRelease(ctx), 0);
        assert_eq!(D3D11XRelease(dev), 0);

        // 9. ACP: in-place overlapping SRC and bounded XMA packet queue.
        {
            let _acp_guard = ACP_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            let mut hal = ptr::null_mut();
            assert_eq!(AcpHalCreate(&mut hal), S_OK);
            let mut src_ctx = 0u64;
            let mut xma_ctx = 0u64;
            assert_eq!(AcpHalCreateSrcContext(&mut src_ctx), S_OK);
            assert_eq!(AcpHalCreateXmaContext(48_000, 2, &mut xma_ctx), S_OK);
            let mut buf = [0.0f32, 10.0, 20.0, 30.0];
            assert_eq!(
                AcpHalProcessSrc(src_ctx, buf.as_ptr(), 2, buf.as_mut_ptr(), 3),
                S_OK
            );
            assert_eq!(&buf[..3], &[0.0, 5.0, 10.0]);
            for _ in 0..100 {
                assert_eq!(AcpHalSubmitXmaPacket(xma_ctx, b"pkt".as_ptr(), 3), S_OK);
            }
            let mut pos = 0u64;
            assert_eq!(AcpHalGetXmaPosition(xma_ctx, &mut pos), S_OK);
            assert_eq!(pos, 100 * 512);
            assert_eq!(AcpHalDestroyXmaContext(xma_ctx), S_OK);
            assert_eq!(AcpHalDestroySrcContext(src_ctx), S_OK);
            assert_eq!(AcpHalRelease(hal), S_OK);
        }
    }
}

#[test]
fn test_era_dxgi_media_crypto_net_and_app_crt() {
    unsafe {
        // DXGI factory, adapter enumeration, and swapchain lifecycle.
        let mut factory: *mut c_void = ptr::null_mut();
        assert_eq!(
            CreateDXGIFactory2(0, &IID_IDXGI_FACTORY, &mut factory),
            S_OK
        );
        assert!(!factory.is_null());
        #[repr(C)]
        struct VtblPrefix {
            vtbl: *const *const c_void,
        }
        let vtbl = (*factory.cast::<VtblPrefix>()).vtbl;
        let enum_adapters: unsafe extern "win64" fn(*mut c_void, u32, *mut *mut c_void) -> i32 =
            std::mem::transmute(*vtbl.add(7));
        let mut adapter: *mut c_void = ptr::null_mut();
        assert_eq!(enum_adapters(factory, 0, &mut adapter), S_OK);
        assert!(!adapter.is_null());
        let a_vtbl = (*adapter.cast::<VtblPrefix>()).vtbl;
        let get_desc: unsafe extern "win64" fn(*mut c_void, *mut DxgiAdapterDesc) -> i32 =
            std::mem::transmute(*a_vtbl.add(8));
        let mut adesc: DxgiAdapterDesc = std::mem::zeroed();
        assert_eq!(get_desc(adapter, &mut adesc), S_OK);
        assert_eq!(adesc.vendor_id, 0x1002);
        let a_rel: unsafe extern "win64" fn(*mut c_void) -> u32 =
            std::mem::transmute(*a_vtbl.add(2));
        assert_eq!(a_rel(adapter), 0);
        let f_rel: unsafe extern "win64" fn(*mut c_void) -> u32 = std::mem::transmute(*vtbl.add(2));
        assert_eq!(f_rel(factory), 0);

        // Media Foundation & MMDevAPI lifecycle.
        assert_eq!(MFStartup(0x20070, 0), S_OK);
        let mut attrs: *mut c_void = ptr::null_mut();
        assert_eq!(MFCreateAttributes(&mut attrs, 4), S_OK);
        let mut mtype: *mut c_void = ptr::null_mut();
        assert_eq!(MFCreateMediaType(&mut mtype), S_OK);
        let mut reader: *mut c_void = ptr::null_mut();
        assert_eq!(
            MFCreateSourceReaderFromURL(ptr::null(), attrs, &mut reader),
            S_OK
        );
        let mut sess: *mut c_void = ptr::null_mut();
        assert_eq!(MFCreateMediaSession(ptr::null_mut(), &mut sess), S_OK);
        let mut op: *mut c_void = ptr::null_mut();
        assert_eq!(
            ActivateAudioInterfaceAsync(
                ptr::null(),
                &IID_IUNKNOWN,
                ptr::null(),
                ptr::null_mut(),
                &mut op
            ),
            S_OK
        );
        for obj in [attrs, mtype, reader, sess, op] {
            let rel: unsafe extern "win64" fn(*mut c_void) -> u32 =
                std::mem::transmute(*(*obj.cast::<VtblPrefix>()).vtbl.add(2));
            assert_eq!(rel(obj), 0);
        }
        assert_eq!(MFShutdown(), S_OK);

        // Real FIPS 180-4 SHA-256 vector for "abc" via BCrypt.
        let mut alg: *mut c_void = ptr::null_mut();
        let mut hash: *mut c_void = ptr::null_mut();
        assert_eq!(
            BCryptOpenAlgorithmProvider(&mut alg, ptr::null(), ptr::null(), 0),
            0
        );
        assert_eq!(
            BCryptCreateHash(alg, &mut hash, ptr::null_mut(), 0, ptr::null(), 0, 0),
            0
        );
        assert_eq!(BCryptHashData(hash, b"abc".as_ptr(), 3, 0), 0);
        let mut digest = [0u8; 32];
        assert_eq!(BCryptFinishHash(hash, digest.as_mut_ptr(), 32, 0), 0);
        let expected: [u8; 32] = [
            0xba, 0x78, 0x16, 0xbf, 0x8f, 0x01, 0xcf, 0xea, 0x41, 0x41, 0x40, 0xde, 0x5d, 0xae,
            0x22, 0x23, 0xb0, 0x03, 0x61, 0xa3, 0x96, 0x17, 0x7a, 0x9c, 0xb4, 0x10, 0xff, 0x61,
            0xf2, 0x00, 0x15, 0xad,
        ];
        assert_eq!(digest, expected);
        assert_eq!(BCryptDestroyHash(hash), 0);
        let mut rnd = [0u8; 32];
        assert_eq!(BCryptGenRandom(alg, rnd.as_mut_ptr(), 32, 0), 0);
        assert!(rnd.iter().any(|&b| b != 0));
        assert_eq!(BCryptCloseAlgorithmProvider(alg, 0), 0);

        // Crypt32, WinHTTP, SecHost, XInputUap, and AppCRT helpers.
        let store = CertOpenStore(ptr::null(), 0, 0, 0, ptr::null());
        assert!(!store.is_null());
        assert_eq!(CertCloseStore(store, 0), 1);

        let wh = WinHttpOpen(ptr::null(), 0, ptr::null(), ptr::null(), 0);
        let conn = WinHttpConnect(wh, ptr::null(), 443, 0);
        let req = WinHttpOpenRequest(
            conn,
            ptr::null(),
            ptr::null(),
            ptr::null(),
            ptr::null(),
            ptr::null(),
            0,
        );
        assert_eq!(
            WinHttpSendRequest(req, ptr::null(), 0, ptr::null(), 0, 0, 0),
            1
        );
        assert_eq!(WinHttpReceiveResponse(req, ptr::null_mut()), 1);
        assert_eq!(WinHttpCloseHandle(req), 1);
        assert_eq!(WinHttpCloseHandle(conn), 1);
        assert_eq!(WinHttpCloseHandle(wh), 1);

        let scm = OpenSCManagerA(ptr::null(), ptr::null(), 0);
        let svc = OpenServiceA(scm, ptr::null(), 0);
        let mut st = [0u32; 7];
        assert_eq!(QueryServiceStatus(svc, st.as_mut_ptr()), 1);
        assert_eq!(st[1], 4);
        assert_eq!(CloseServiceHandle(svc), 1);
        assert_eq!(CloseServiceHandle(scm), 1);

        XInputEnable(1);
        let mut xst = XInputState::default();
        assert_eq!(XInputGetState(0, &mut xst), 0);
        assert_eq!(XInputGetState(1, &mut xst), 1167);
        let mut bat = XInputBatteryInformation::default();
        assert_eq!(XInputGetBatteryInformation(0, 0, &mut bat), 0);
        assert_eq!(bat.battery_level, 3);

        let mem = KraitAppCrtAlloc(64);
        assert!(!mem.is_null());
        KraitAppCrtFree(mem, 64);
        assert_eq!(KraitAppCrtGetAbiVersion(), 140);
    }
}

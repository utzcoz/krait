// SPDX-License-Identifier: GPL-3.0-only
use std::ffi::{c_char, CStr, CString};
use std::sync::{Mutex, OnceLock};
use std::thread;

use krait_telemetry::{
    etw_event_count, etw_provider_info, etw_registered_provider_count,
    etw_registered_trace_guid_count, etw_set_default_enabled, etw_set_provider_enabled,
    pix_current_breadcrumb, pix_fence_wake_count, pix_get_counter, pix_gpu_capture_frame_count,
    pix_marker_count, pix_set_label_callback, pix_target_window, reset_telemetry_counters,
    EtwEventActivityIdControl, EtwEventDescriptor, EtwEventEnabled, EtwEventProviderEnabled,
    EtwEventRegister, EtwEventSetInformation, EtwEventUnregister, EtwEventWrite, EtwEventWriteEx,
    EtwEventWriteString, EtwEventWriteTransfer, EtwGuid, EtwRegisterTraceGuidsA,
    EtwRegisterTraceGuidsW, EtwTraceMessage, EtwUnregisterTraceGuids, PIXBeginCapture,
    PIXBeginEvent, PIXBeginEventOnCommandList, PIXBeginEventOnCommandQueue, PIXEndCapture,
    PIXEndEvent, PIXEndEventOnCommandList, PIXEndEventOnCommandQueue, PIXEventsReplaceBlock,
    PIXGetCaptureState, PIXGetThreadInfo, PIXGpuCaptureNextFrames,
    PIXLoadLatestWinPixGpuCapturerLibrary, PIXLoadLatestWinPixTimingCapturerLibrary,
    PIXNotifyWakeFromFenceSignal, PIXReportCounter, PIXSetMarker, PIXSetMarkerOnCommandList,
    PIXSetMarkerOnCommandQueue, PIXSetTargetWindow, PixEventsThreadInfo, ERROR_INVALID_HANDLE,
    ERROR_INVALID_PARAMETER, ERROR_SUCCESS, EVENT_ACTIVITY_CTRL_CREATE_ID,
    EVENT_ACTIVITY_CTRL_CREATE_SET_ID, EVENT_ACTIVITY_CTRL_GET_ID, EVENT_ACTIVITY_CTRL_GET_SET_ID,
    EVENT_ACTIVITY_CTRL_SET_ID, PIX_CAPTURE_GPU, PIX_CAPTURE_TIMING,
};

fn test_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

fn utf16_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn recorded_events() -> &'static Mutex<Vec<(i32, String, u32)>> {
    static EVENTS: OnceLock<Mutex<Vec<(i32, String, u32)>>> = OnceLock::new();
    EVENTS.get_or_init(|| Mutex::new(Vec::new()))
}

extern "C" fn capture_pix_cb(kind: i32, label: *const c_char, color: u32) {
    let text = if label.is_null() {
        String::new()
    } else {
        unsafe { CStr::from_ptr(label) }
            .to_string_lossy()
            .into_owned()
    };
    recorded_events().lock().unwrap().push((kind, text, color));
}

#[test]
fn etw_register_write_variants_and_unregister() {
    let _g = test_lock().lock().unwrap();
    reset_telemetry_counters();
    unsafe {
        let base_providers = etw_registered_provider_count();
        assert_eq!(
            EtwEventRegister(
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut()
            ),
            ERROR_INVALID_PARAMETER
        );

        let guid = EtwGuid {
            data1: 0x1122_3344,
            data2: 0x5566,
            data3: 0x7788,
            data4: [1, 2, 3, 4, 5, 6, 7, 8],
        };
        let mut handle = 0u64;
        assert_eq!(
            EtwEventRegister(
                &guid as *const EtwGuid as *const _,
                std::ptr::null(),
                std::ptr::null_mut(),
                &mut handle
            ),
            ERROR_SUCCESS
        );
        assert!(handle > 0);
        assert_eq!(etw_registered_provider_count(), base_providers + 1);

        let msg = utf16_null("hello-etw");
        assert_eq!(
            EtwEventWrite(handle, std::ptr::null(), 0, std::ptr::null()),
            ERROR_SUCCESS
        );
        assert_eq!(
            EtwEventWriteTransfer(
                handle,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                std::ptr::null()
            ),
            ERROR_SUCCESS
        );
        assert_eq!(
            EtwEventWriteString(handle, 4, 0x1, msg.as_ptr()),
            ERROR_SUCCESS
        );
        assert_eq!(
            EtwEventWriteEx(
                handle,
                std::ptr::null(),
                0,
                0,
                std::ptr::null(),
                std::ptr::null(),
                0,
                std::ptr::null()
            ),
            ERROR_SUCCESS
        );
        assert_eq!(EtwEventWriteString(handle, 4, 0x1, std::ptr::null()), 0);
        assert_eq!(etw_event_count(), 5);

        assert_eq!(EtwEventUnregister(handle), ERROR_SUCCESS);
        assert_eq!(etw_registered_provider_count(), base_providers);
        assert_eq!(EtwEventUnregister(0), ERROR_SUCCESS);
        assert_eq!(EtwEventUnregister(handle), ERROR_INVALID_HANDLE);
        assert_eq!(
            EtwEventWrite(handle, std::ptr::null(), 0, std::ptr::null()),
            ERROR_INVALID_HANDLE
        );
    }
}

#[test]
fn etw_enabled_filtering_and_set_information() {
    let _g = test_lock().lock().unwrap();
    reset_telemetry_counters();
    unsafe {
        let mut handle = 0u64;
        assert_eq!(
            EtwEventRegister(
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null_mut(),
                &mut handle
            ),
            ERROR_SUCCESS
        );

        let desc = EtwEventDescriptor {
            id: 10,
            version: 1,
            channel: 0,
            level: 3,
            opcode: 0,
            task: 1,
            keyword: 0x04,
        };
        assert_eq!(EtwEventEnabled(handle, &desc as *const _ as *const _), 0);
        assert_eq!(EtwEventProviderEnabled(handle, 3, 0x04), 0);
        assert_eq!(EtwEventEnabled(999_999, std::ptr::null()), 0);
        assert_eq!(EtwEventProviderEnabled(999_999, 1, 0), 0);

        assert!(etw_set_provider_enabled(handle, true, 3, 0x0C));
        assert_eq!(EtwEventEnabled(handle, std::ptr::null()), 1);
        assert_eq!(EtwEventEnabled(handle, &desc as *const _ as *const _), 1);
        assert_eq!(EtwEventProviderEnabled(handle, 3, 0x04), 1);
        assert_eq!(EtwEventProviderEnabled(handle, 4, 0x04), 0);
        assert_eq!(EtwEventProviderEnabled(handle, 2, 0x10), 0);
        assert_eq!(EtwEventProviderEnabled(handle, 2, 0x00), 1);

        let payload = [0xDEu8, 0xAD, 0xBE, 0xEF];
        assert_eq!(
            EtwEventSetInformation(handle, 2, std::ptr::null(), 4),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            EtwEventSetInformation(999_999, 2, payload.as_ptr() as *const _, 4),
            ERROR_INVALID_HANDLE
        );
        assert_eq!(
            EtwEventSetInformation(handle, 2, payload.as_ptr() as *const _, 4),
            ERROR_SUCCESS
        );
        assert_eq!(etw_provider_info(handle), Some((2, payload.to_vec())));
        assert_eq!(
            EtwEventSetInformation(handle, 3, std::ptr::null(), 0),
            ERROR_SUCCESS
        );
        assert_eq!(etw_provider_info(handle), Some((3, Vec::new())));

        assert_eq!(EtwEventUnregister(handle), ERROR_SUCCESS);

        etw_set_default_enabled(true);
        let mut h2 = 0u64;
        assert_eq!(
            EtwEventRegister(
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null_mut(),
                &mut h2
            ),
            ERROR_SUCCESS
        );
        assert_eq!(EtwEventProviderEnabled(h2, 4, 0x01), 1);
        assert_eq!(EtwEventUnregister(h2), ERROR_SUCCESS);
        etw_set_default_enabled(false);
    }
}

#[test]
fn etw_activity_id_control_all_codes_and_thread_isolation() {
    let _g = test_lock().lock().unwrap();
    reset_telemetry_counters();
    unsafe {
        assert_eq!(
            EtwEventActivityIdControl(EVENT_ACTIVITY_CTRL_GET_ID, std::ptr::null_mut()),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            EtwEventActivityIdControl(99, &mut EtwGuid::zero()),
            ERROR_INVALID_PARAMETER
        );

        let mut id = EtwGuid::zero();
        assert_eq!(
            EtwEventActivityIdControl(EVENT_ACTIVITY_CTRL_GET_ID, &mut id),
            ERROR_SUCCESS
        );
        assert_eq!(id, EtwGuid::zero());

        let mut created = EtwGuid::zero();
        assert_eq!(
            EtwEventActivityIdControl(EVENT_ACTIVITY_CTRL_CREATE_ID, &mut created),
            ERROR_SUCCESS
        );
        assert_ne!(created, EtwGuid::zero());

        assert_eq!(
            EtwEventActivityIdControl(EVENT_ACTIVITY_CTRL_SET_ID, &mut created),
            ERROR_SUCCESS
        );
        let mut read_back = EtwGuid::zero();
        assert_eq!(
            EtwEventActivityIdControl(EVENT_ACTIVITY_CTRL_GET_ID, &mut read_back),
            ERROR_SUCCESS
        );
        assert_eq!(read_back, created);

        let other = EtwGuid {
            data1: 0xAA,
            data2: 0xBB,
            data3: 0xCC,
            data4: [1; 8],
        };
        let mut swap = other;
        assert_eq!(
            EtwEventActivityIdControl(EVENT_ACTIVITY_CTRL_GET_SET_ID, &mut swap),
            ERROR_SUCCESS
        );
        assert_eq!(swap, created);

        let mut prev = EtwGuid::zero();
        assert_eq!(
            EtwEventActivityIdControl(EVENT_ACTIVITY_CTRL_CREATE_SET_ID, &mut prev),
            ERROR_SUCCESS
        );
        assert_eq!(prev, other);

        let child_id = thread::spawn(|| {
            let mut cid = EtwGuid::zero();
            assert_eq!(
                EtwEventActivityIdControl(EVENT_ACTIVITY_CTRL_GET_ID, &mut cid),
                ERROR_SUCCESS
            );
            cid
        })
        .join()
        .unwrap();
        assert_eq!(child_id, EtwGuid::zero());
    }
}

#[test]
fn etw_trace_guids_and_trace_message() {
    let _g = test_lock().lock().unwrap();
    reset_telemetry_counters();
    unsafe {
        let base_guids = etw_registered_trace_guid_count();
        assert_eq!(
            EtwRegisterTraceGuidsW(
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null(),
                0,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null_mut()
            ),
            ERROR_INVALID_PARAMETER
        );
        assert_eq!(
            EtwRegisterTraceGuidsA(
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null(),
                0,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null_mut()
            ),
            ERROR_INVALID_PARAMETER
        );

        let guid = EtwGuid {
            data1: 1,
            data2: 2,
            data3: 3,
            data4: [4; 8],
        };
        let mut hw = 0u64;
        let mut ha = 0u64;
        assert_eq!(
            EtwRegisterTraceGuidsW(
                std::ptr::null(),
                std::ptr::null_mut(),
                &guid,
                1,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                &mut hw
            ),
            ERROR_SUCCESS
        );
        assert_eq!(
            EtwRegisterTraceGuidsA(
                std::ptr::null(),
                std::ptr::null_mut(),
                &guid,
                1,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                &mut ha
            ),
            ERROR_SUCCESS
        );
        assert_ne!(hw, ha);
        assert_eq!(etw_registered_trace_guid_count(), base_guids + 2);

        assert_eq!(EtwTraceMessage(0, 0, &guid, 1), ERROR_INVALID_HANDLE);
        assert_eq!(EtwTraceMessage(999_999, 0, &guid, 1), ERROR_INVALID_HANDLE);
        assert_eq!(EtwTraceMessage(hw, 0, &guid, 1), ERROR_SUCCESS);
        assert_eq!(EtwTraceMessage(ha, 0, &guid, 2), ERROR_SUCCESS);
        assert_eq!(etw_event_count(), 2);

        assert_eq!(EtwUnregisterTraceGuids(0), ERROR_INVALID_HANDLE);
        assert_eq!(EtwUnregisterTraceGuids(hw), ERROR_SUCCESS);
        assert_eq!(EtwUnregisterTraceGuids(hw), ERROR_INVALID_HANDLE);
        assert_eq!(EtwUnregisterTraceGuids(ha), ERROR_SUCCESS);
        assert_eq!(etw_registered_trace_guid_count(), base_guids);
    }
}

#[test]
fn pix_stacks_command_list_queue_and_callbacks() {
    let _g = test_lock().lock().unwrap();
    reset_telemetry_counters();
    recorded_events().lock().unwrap().clear();
    pix_set_label_callback(Some(capture_pix_cb));

    unsafe {
        let l1 = CString::new("Frame").unwrap();
        let l2 = CString::new("CmdList").unwrap();
        let l3 = CString::new("CmdQueue").unwrap();
        let m1 = CString::new("Sync").unwrap();
        let m2 = CString::new("Present").unwrap();

        PIXBeginEvent(std::ptr::null_mut(), 0x11, l1.as_ptr());
        PIXBeginEventOnCommandList(std::ptr::null_mut(), 0x22, l2.as_ptr());
        PIXBeginEventOnCommandQueue(std::ptr::null_mut(), 0x33, l3.as_ptr());
        assert_eq!(pix_current_breadcrumb(), "Frame / CmdList / CmdQueue");

        PIXSetMarker(std::ptr::null_mut(), 0x44, std::ptr::null());
        PIXSetMarkerOnCommandList(std::ptr::null_mut(), 0x55, m1.as_ptr());
        PIXSetMarkerOnCommandQueue(std::ptr::null_mut(), 0x66, m2.as_ptr());

        let worker_bc = thread::spawn(|| {
            let wt = CString::new("Worker").unwrap();
            PIXBeginEvent(std::ptr::null_mut(), 0x77, wt.as_ptr());
            let bc = pix_current_breadcrumb();
            PIXEndEvent(std::ptr::null_mut());
            bc
        })
        .join()
        .unwrap();
        assert_eq!(worker_bc, "Worker");
        assert_eq!(pix_current_breadcrumb(), "Frame / CmdList / CmdQueue");

        PIXEndEventOnCommandQueue(std::ptr::null_mut());
        assert_eq!(pix_current_breadcrumb(), "Frame / CmdList");
        PIXEndEventOnCommandList(std::ptr::null_mut());
        assert_eq!(pix_current_breadcrumb(), "Frame");
        PIXEndEvent(std::ptr::null_mut());
        assert!(pix_current_breadcrumb().is_empty());

        PIXBeginEvent(std::ptr::null_mut(), 0x88, std::ptr::null());
        assert_eq!(pix_current_breadcrumb(), "<unnamed>");
        PIXEndEvent(std::ptr::null_mut());
        PIXEndEvent(std::ptr::null_mut());
        assert_eq!(pix_marker_count(), 8);
    }

    pix_set_label_callback(None);
    let evs = recorded_events().lock().unwrap().clone();
    assert!(evs
        .iter()
        .any(|e| e.0 == 1 && e.1 == "CmdList" && e.2 == 0x22));
    assert!(evs
        .iter()
        .any(|e| e.0 == 1 && e.1 == "CmdQueue" && e.2 == 0x33));
    assert!(evs
        .iter()
        .any(|e| e.0 == 3 && e.1 == "<marker>" && e.2 == 0x44));
    assert!(evs
        .iter()
        .any(|e| e.0 == 3 && e.1 == "Present" && e.2 == 0x66));
    assert!(evs
        .iter()
        .any(|e| e.0 == 1 && e.1 == "<unnamed>" && e.2 == 0x88));
}

#[test]
fn pix_counters_thread_info_capture_and_window() {
    let _g = test_lock().lock().unwrap();
    reset_telemetry_counters();
    unsafe {
        let cname = utf16_null("FrameTimeMs");
        PIXReportCounter(std::ptr::null(), 1.0);
        PIXReportCounter(cname.as_ptr(), 16.5);
        assert_eq!(pix_get_counter("FrameTimeMs"), Some(16.5));
        assert_eq!(pix_get_counter("Missing"), None);

        PIXNotifyWakeFromFenceSignal(0x1234usize as *mut _);
        PIXNotifyWakeFromFenceSignal(std::ptr::null_mut());
        assert_eq!(pix_fence_wake_count(), 2);

        let info = PIXGetThreadInfo();
        assert!(!info.is_null());
        let start = (*info).block;
        let end = (*info).end;
        assert!(!start.is_null());
        assert!(end > start);
        (*info).block = start.add(4);
        assert_eq!(PIXEventsReplaceBlock(info, 0), 0);
        assert_eq!((*info).block, start);
        assert_eq!(PIXEventsReplaceBlock(std::ptr::null_mut(), 0), 0);

        assert_eq!(PIXGetCaptureState(), 0);
        assert!(PIXBeginCapture(0, std::ptr::null()) < 0);
        assert!(PIXBeginCapture(0x80, std::ptr::null()) < 0);
        assert_eq!(PIXBeginCapture(PIX_CAPTURE_TIMING, std::ptr::null()), 0);
        assert_eq!(PIXGetCaptureState(), PIX_CAPTURE_TIMING);
        assert_eq!(PIXBeginCapture(PIX_CAPTURE_GPU, std::ptr::null()), 0);
        assert_eq!(PIXGetCaptureState(), PIX_CAPTURE_TIMING | PIX_CAPTURE_GPU);
        assert_eq!(PIXEndCapture(0), 0);
        assert_eq!(PIXGetCaptureState(), 0);

        assert!(PIXLoadLatestWinPixGpuCapturerLibrary().is_null());
        assert!(PIXLoadLatestWinPixTimingCapturerLibrary().is_null());

        assert_eq!(PIXSetTargetWindow(0xCAFEusize as *mut _), 0);
        assert_eq!(pix_target_window(), 0xCAFE);

        assert!(PIXGpuCaptureNextFrames(std::ptr::null(), 0) < 0);
        let fname = utf16_null("capture.wpix");
        assert_eq!(PIXGpuCaptureNextFrames(fname.as_ptr(), 3), 0);
        assert_eq!(pix_gpu_capture_frame_count(), 3);

        reset_telemetry_counters();
        assert_eq!(pix_get_counter("FrameTimeMs"), None);
        assert_eq!(pix_fence_wake_count(), 0);
        assert_eq!(pix_gpu_capture_frame_count(), 0);
        assert_eq!(pix_target_window(), 0);
    }
}

#[test]
fn telemetry_hardening_regressions() {
    let _g = test_lock().lock().unwrap_or_else(|e| e.into_inner());
    unsafe {
        // 1. PIX thread info exposes >= 1024 qwords (8 KiB) before biased limit.
        let info = PIXGetThreadInfo();
        assert!(!info.is_null());
        assert_eq!((*info).end.offset_from((*info).block), 1024);

        // 2. ETW provider handles and trace GUID handles occupy disjoint namespaces.
        let mut prov = 0u64;
        let mut tguid = 0u64;
        assert_eq!(
            EtwEventRegister(
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null_mut(),
                &mut prov
            ),
            ERROR_SUCCESS
        );
        assert_eq!(
            EtwRegisterTraceGuidsA(
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null(),
                0,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                &mut tguid
            ),
            ERROR_SUCCESS
        );
        assert_ne!(prov, tguid);
        assert_eq!(EtwUnregisterTraceGuids(tguid), ERROR_SUCCESS);
        assert_eq!(
            EtwTraceMessage(tguid, 0, std::ptr::null(), 0),
            ERROR_INVALID_HANDLE
        );
        assert_eq!(EtwEventUnregister(prov), ERROR_SUCCESS);

        // 3. Cross-thread PIXEventsReplaceBlock never hands out the caller thread's TLS buffer.
        let mut ext_info = PixEventsThreadInfo {
            block: std::ptr::null_mut(),
            end: std::ptr::null_mut(),
            biased_event_memory: std::ptr::null_mut(),
            reserved: 0,
        };
        let ext_addr = (&raw mut ext_info) as usize;
        let thread_b_block = std::thread::spawn(move || {
            let local_b = PIXGetThreadInfo();
            let b_block = (*local_b).block as usize;
            PIXEventsReplaceBlock(ext_addr as *mut PixEventsThreadInfo, 0);
            b_block
        })
        .join()
        .unwrap();
        assert!(!ext_info.block.is_null());
        assert_ne!(ext_info.block as usize, thread_b_block);
        assert_eq!(ext_info.end.offset_from(ext_info.block), 1024);

        // 4. Unaligned UTF-16 string and ETW struct pointers are handled safely.
        let mut raw = [0u8; 64];
        let name = utf16_null("UnalignedCtr");
        let byte_len = name.len() * 2;
        std::ptr::copy_nonoverlapping(
            name.as_ptr().cast::<u8>(),
            raw.as_mut_ptr().add(1),
            byte_len,
        );
        PIXReportCounter(raw.as_ptr().add(1) as *const u16, 42.0);
        assert_eq!(pix_get_counter("UnalignedCtr"), Some(42.0));

        let mut h_unaligned = [0u8; 16];
        assert_eq!(
            EtwEventRegister(
                raw.as_ptr().add(1).cast(),
                std::ptr::null(),
                std::ptr::null_mut(),
                h_unaligned.as_mut_ptr().add(1) as *mut u64
            ),
            ERROR_SUCCESS
        );
        let reg_h = std::ptr::read_unaligned(h_unaligned.as_ptr().add(1) as *const u64);
        assert_eq!(
            EtwEventWriteString(reg_h, 0, 0, raw.as_ptr().add(1) as *const u16),
            ERROR_SUCCESS
        );
        let _ = EtwEventEnabled(reg_h, raw.as_ptr().add(1).cast());
        assert_eq!(EtwEventUnregister(reg_h), ERROR_SUCCESS);
    }
}

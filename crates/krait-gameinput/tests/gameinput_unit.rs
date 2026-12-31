// SPDX-License-Identifier: GPL-3.0-only

use krait_abi::{KRAIT_STATUS_INVALID_PARAMETER, KRAIT_STATUS_NOT_FOUND, KRAIT_STATUS_SUCCESS};
use krait_gameinput::*;
use std::ffi::{c_char, c_void, CStr};
use std::mem::size_of;
use std::ptr;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard};

static TEST_LOCK: Mutex<()> = Mutex::new(());

fn lock_global() -> MutexGuard<'static, ()> {
    TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn to_utf16_nul(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

unsafe fn create_gi() -> *mut IGameInputObj {
    let mut gi: KraitGameInputHandle = ptr::null_mut();
    assert_eq!(GameInputCreate(&mut gi), KRAIT_STATUS_SUCCESS);
    assert!(!gi.is_null());
    gi.cast()
}

unsafe fn gi_vtbl(gi: *mut IGameInputObj) -> &'static IGameInputVtbl {
    &*(*gi).lp_vtbl
}

unsafe fn dev_vtbl(dev: *mut IGameInputDeviceObj) -> &'static IGameInputDeviceVtbl {
    &*(*dev).lp_vtbl
}

unsafe fn rd_vtbl(rd: *mut IGameInputReadingObj) -> &'static IGameInputReadingVtbl {
    &*(*rd).lp_vtbl
}

unsafe fn disp_vtbl(disp: *mut IGameInputDispatcherObj) -> &'static IGameInputDispatcherVtbl {
    &*(*disp).lp_vtbl
}

unsafe fn ff_vtbl(
    ff: *mut IGameInputForceFeedbackEffectObj,
) -> &'static IGameInputForceFeedbackEffectVtbl {
    &*(*ff).lp_vtbl
}

unsafe fn rep_vtbl(
    rep: *mut IGameInputRawDeviceReportObj,
) -> &'static IGameInputRawDeviceReportVtbl {
    &*(*rep).lp_vtbl
}

#[test]
fn test_com_create_initialize_and_qi_refcounting() {
    let _g = lock_global();
    unsafe {
        assert_eq!(
            GameInputCreate(ptr::null_mut()),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        assert_eq!(GameInputInitialize(ptr::null(), ptr::null_mut()), E_POINTER);
        let mut out: *mut c_void = ptr::null_mut();
        assert_eq!(GameInputInitialize(ptr::null(), &mut out), E_POINTER);
        assert!(out.is_null());

        let unknown_iid = Guid::new(0xDEAD_BEEF, 1, 2, [3, 4, 5, 6, 7, 8, 9, 10]);
        assert_eq!(GameInputInitialize(&unknown_iid, &mut out), E_NOINTERFACE);
        assert!(out.is_null());

        for iid in [
            IID_IUNKNOWN,
            IID_IGAMEINPUT_V0,
            IID_IGAMEINPUT_V1,
            IID_IGAMEINPUT_V2,
        ] {
            let mut iface: *mut c_void = ptr::null_mut();
            assert_eq!(GameInputInitialize(&iid, &mut iface), S_OK);
            assert!(!iface.is_null());
            let gi: *mut IGameInputObj = iface.cast();

            let mut qi_out: *mut c_void = ptr::null_mut();
            assert_eq!(
                (gi_vtbl(gi).QueryInterface)(gi, &IID_IGAMEINPUT_V2, &mut qi_out),
                S_OK
            );
            let is_v0 = iid == IID_IUNKNOWN || iid == IID_IGAMEINPUT_V0;
            if is_v0 {
                assert_ne!(qi_out, gi.cast());
            } else {
                assert_eq!(qi_out, gi.cast());
            }
            let mut id_from_gi: *mut c_void = ptr::null_mut();
            let mut id_from_v2: *mut c_void = ptr::null_mut();
            assert_eq!(
                (gi_vtbl(gi).QueryInterface)(gi, &IID_IUNKNOWN, &mut id_from_gi),
                S_OK
            );
            let qi_v2 = qi_out.cast::<IGameInputObj>();
            let v2_vtbl = &*(*qi_v2).lp_vtbl.cast::<IGameInputV2Vtbl>();
            assert_eq!(
                (v2_vtbl.v1.QueryInterface)(qi_v2, &IID_IUNKNOWN, &mut id_from_v2),
                S_OK
            );
            assert_eq!(id_from_gi, id_from_v2);
            assert_eq!((gi_vtbl(gi).Release)(gi), 3);
            assert_eq!((gi_vtbl(gi).Release)(gi), 2);
            assert_eq!(
                (gi_vtbl(gi).QueryInterface)(gi, &unknown_iid, &mut qi_out),
                E_NOINTERFACE
            );
            assert!(qi_out.is_null());
            assert_eq!((gi_vtbl(gi).AddRef)(gi), 3);
            assert_eq!((gi_vtbl(gi).Release)(gi), 2);
            assert_eq!((gi_vtbl(gi).Release)(gi), 1);
            assert_eq!((gi_vtbl(gi).Release)(gi), 0);
        }

        let gi = create_gi();
        let t1 = (gi_vtbl(gi).GetCurrentTimestamp)(gi);
        std::thread::sleep(std::time::Duration::from_millis(2));
        let t2 = (gi_vtbl(gi).GetCurrentTimestamp)(gi);
        assert!(t1 > 0 && t2 >= t1);
        assert_eq!((gi_vtbl(gi).Release)(gi), 0);
    }
}

#[test]
fn test_device_discovery_and_info() {
    let _g = lock_global();
    let dev_id = VirtualGamepad::attach();
    unsafe {
        let gi = create_gi();
        let app_id = VirtualGamepad::app_local_device_id(dev_id).expect("app local id");

        let mut d_from_id: *mut IGameInputDeviceObj = ptr::null_mut();
        assert_eq!(
            (gi_vtbl(gi).FindDeviceFromId)(gi, &app_id, &mut d_from_id),
            S_OK
        );
        assert!(!d_from_id.is_null());

        let mut d_from_obj: *mut IGameInputDeviceObj = ptr::null_mut();
        assert_eq!(
            (gi_vtbl(gi).FindDeviceFromObject)(gi, d_from_id.cast(), &mut d_from_obj),
            S_OK
        );
        assert!(!d_from_obj.is_null());

        let mut d_missing: *mut IGameInputDeviceObj = ptr::null_mut();
        let mut fake_obj = 0u64;
        assert_eq!(
            (gi_vtbl(gi).FindDeviceFromObject)(
                gi,
                (&mut fake_obj as *mut u64).cast(),
                &mut d_missing
            ),
            GAMEINPUT_E_DEVICE_NOT_FOUND
        );

        let mut d_from_handle: *mut IGameInputDeviceObj = ptr::null_mut();
        assert_eq!(
            (gi_vtbl(gi).FindDeviceFromPlatformHandle)(
                gi,
                dev_id as usize as *mut c_void,
                &mut d_from_handle
            ),
            S_OK
        );
        assert!(!d_from_handle.is_null());
        assert_eq!(
            (gi_vtbl(gi).FindDeviceFromPlatformHandle)(gi, ptr::null_mut(), &mut d_missing),
            GAMEINPUT_E_DEVICE_NOT_FOUND
        );

        let uri = to_utf16_nul(&format!("krait://device/{dev_id}"));
        let mut d_from_uri: *mut IGameInputDeviceObj = ptr::null_mut();
        assert_eq!(
            (gi_vtbl(gi).FindDeviceFromPlatformString)(gi, uri.as_ptr(), &mut d_from_uri),
            S_OK
        );
        assert!(!d_from_uri.is_null());

        let name = to_utf16_nul("krait virtual xbox controller");
        let mut d_from_name: *mut IGameInputDeviceObj = ptr::null_mut();
        assert_eq!(
            (gi_vtbl(gi).FindDeviceFromPlatformString)(gi, name.as_ptr(), &mut d_from_name),
            S_OK
        );
        assert!(!d_from_name.is_null());

        let info = (dev_vtbl(d_from_id).GetDeviceInfo)(d_from_id);
        assert!(!info.is_null());
        assert_eq!((*info).vendor_id, 0x045E);
        assert_eq!((*info).product_id, 0x0B12);
        assert_eq!((*info).device_id, app_id);
        assert_eq!((*info).device_family, GAMEINPUT_FAMILY_XBOX_ONE);
        assert!(!(*info).display_name.is_null());
        let ds = &*(*info).display_name;
        let bytes = std::slice::from_raw_parts(ds.data, ds.size_in_bytes as usize);
        assert_eq!(
            std::str::from_utf8(bytes).unwrap(),
            "Krait Virtual Xbox Controller"
        );

        let status = (dev_vtbl(d_from_id).GetDeviceStatus)(d_from_id);
        assert_ne!(status & GAMEINPUT_DEVICE_CONNECTED, 0);
        assert_ne!(status & GAMEINPUT_DEVICE_INPUT_ENABLED, 0);

        VirtualGamepad::set_battery_state(
            dev_id,
            GameInputBatteryState {
                charge_rate: 1.5,
                max_charge_rate: 2.0,
                remaining_capacity: 0.75,
                full_charge_capacity: 1.0,
                status: GAMEINPUT_BATTERY_CHARGING,
            },
        );
        let mut bat = GameInputBatteryState::default();
        (dev_vtbl(d_from_id).GetBatteryState)(d_from_id, &mut bat);
        assert_eq!(bat.status, GAMEINPUT_BATTERY_CHARGING);
        assert!((bat.remaining_capacity - 0.75).abs() < 1e-5);

        assert_eq!(
            (gi_vtbl(gi).EnableOemDeviceSupport)(gi, 0x1234, 0x5678, 1, 2),
            S_OK
        );
        (gi_vtbl(gi).SetFocusPolicy)(gi, GAMEINPUT_DISABLE_BACKGROUND_INPUT);
        assert_eq!(
            VirtualGamepad::focus_policy(),
            GAMEINPUT_DISABLE_BACKGROUND_INPUT
        );
        (gi_vtbl(gi).SetFocusPolicy)(gi, GAMEINPUT_DEFAULT_FOCUS_POLICY);

        let mut qi: *mut c_void = ptr::null_mut();
        assert_eq!(
            (dev_vtbl(d_from_id).QueryInterface)(d_from_id, &IID_IGAMEINPUT_DEVICE, &mut qi),
            S_OK
        );
        assert_eq!((dev_vtbl(d_from_id).Release)(d_from_id), 1);
        assert_eq!((dev_vtbl(d_from_id).Release)(d_from_id), 0);
        assert_eq!((dev_vtbl(d_from_obj).Release)(d_from_obj), 0);
        assert_eq!((dev_vtbl(d_from_handle).Release)(d_from_handle), 0);
        assert_eq!((dev_vtbl(d_from_uri).Release)(d_from_uri), 0);
        assert_eq!((dev_vtbl(d_from_name).Release)(d_from_name), 0);
        assert_eq!((gi_vtbl(gi).Release)(gi), 0);
    }
    VirtualGamepad::detach(dev_id);
}

#[test]
fn test_reading_history_navigation_and_temporal() {
    let _g = lock_global();
    let dev_id = VirtualGamepad::attach();
    unsafe {
        let gi = create_gi();
        let mut dev: *mut IGameInputDeviceObj = ptr::null_mut();
        assert_eq!(
            (gi_vtbl(gi).FindDeviceFromPlatformHandle)(
                gi,
                dev_id as usize as *mut c_void,
                &mut dev
            ),
            S_OK
        );

        let base_ts_us = 1_000_000u64;
        for i in 0..5u32 {
            VirtualGamepad::inject_state(
                dev_id,
                KraitGamepadState {
                    buttons: 1 << i,
                    left_trigger: (i as f32) * 0.2,
                    timestamp_ns: (base_ts_us + (i as u64) * 10_000) * 1000,
                    ..Default::default()
                },
            );
        }

        let mut cur: *mut IGameInputReadingObj = ptr::null_mut();
        assert_eq!(
            (gi_vtbl(gi).GetCurrentReading)(gi, GAMEINPUT_KIND_GAMEPAD, dev, &mut cur),
            S_OK
        );
        let mut gp = GameInputGamepadState::default();
        assert_eq!((rd_vtbl(cur).GetGamepadState)(cur, &mut gp), 1);
        assert_eq!(gp.buttons, 1 << 4);

        let mut prev_ptrs = vec![cur];
        for step in (0..4u32).rev() {
            let mut prev: *mut IGameInputReadingObj = ptr::null_mut();
            assert_eq!(
                (gi_vtbl(gi).GetPreviousReading)(
                    gi,
                    *prev_ptrs.last().unwrap(),
                    GAMEINPUT_KIND_GAMEPAD,
                    dev,
                    &mut prev
                ),
                S_OK
            );
            assert_eq!((rd_vtbl(prev).GetGamepadState)(prev, &mut gp), 1);
            assert_eq!(gp.buttons, 1 << step);
            prev_ptrs.push(prev);
        }
        let mut none: *mut IGameInputReadingObj = ptr::null_mut();
        assert_eq!(
            (gi_vtbl(gi).GetPreviousReading)(
                gi,
                *prev_ptrs.last().unwrap(),
                GAMEINPUT_KIND_GAMEPAD,
                dev,
                &mut none
            ),
            GAMEINPUT_E_READING_NOT_FOUND
        );

        let oldest = *prev_ptrs.last().unwrap();
        let mut next: *mut IGameInputReadingObj = ptr::null_mut();
        assert_eq!(
            (gi_vtbl(gi).GetNextReading)(gi, oldest, GAMEINPUT_KIND_GAMEPAD, dev, &mut next),
            S_OK
        );
        assert_eq!((rd_vtbl(next).GetGamepadState)(next, &mut gp), 1);
        assert_eq!(gp.buttons, 1 << 1);
        assert_eq!((rd_vtbl(next).Release)(next), 0);

        let mut temp: *mut IGameInputReadingObj = ptr::null_mut();
        assert_eq!(
            (gi_vtbl(gi).GetTemporalReading)(gi, base_ts_us + 25_000, dev, &mut temp),
            S_OK
        );
        assert_eq!((rd_vtbl(temp).GetGamepadState)(temp, &mut gp), 1);
        assert_eq!(gp.buttons, 1 << 2);
        assert_eq!((rd_vtbl(temp).Release)(temp), 0);

        assert_eq!(
            (gi_vtbl(gi).GetTemporalReading)(gi, base_ts_us - 1, dev, &mut temp),
            GAMEINPUT_E_READING_NOT_FOUND
        );

        for i in 0..(READING_HISTORY_CAPACITY + 5) {
            VirtualGamepad::inject_state(
                dev_id,
                KraitGamepadState {
                    buttons: i as u32,
                    timestamp_ns: (base_ts_us + 100_000 + (i as u64) * 1000) * 1000,
                    ..Default::default()
                },
            );
        }
        assert_eq!(
            (gi_vtbl(gi).GetNextReading)(gi, oldest, GAMEINPUT_KIND_GAMEPAD, dev, &mut next),
            GAMEINPUT_E_REFERENCE_READING_TOO_OLD
        );

        for p in prev_ptrs {
            assert_eq!((rd_vtbl(p).Release)(p), 0);
        }
        assert_eq!((dev_vtbl(dev).Release)(dev), 0);
        assert_eq!((gi_vtbl(gi).Release)(gi), 0);
    }
    VirtualGamepad::detach(dev_id);
}

#[test]
fn test_gamepad_deadzone_clamping_and_rumble_haptics() {
    let _g = lock_global();
    VirtualGamepad::set_deadzone(0.15);
    let dev_id = VirtualGamepad::attach();
    unsafe {
        let gi = create_gi();
        let mut dev: *mut IGameInputDeviceObj = ptr::null_mut();
        assert_eq!(
            (gi_vtbl(gi).FindDeviceFromPlatformHandle)(
                gi,
                dev_id as usize as *mut c_void,
                &mut dev
            ),
            S_OK
        );

        VirtualGamepad::inject_state(
            dev_id,
            KraitGamepadState {
                buttons: KRAIT_BTN_A | KRAIT_BTN_X,
                left_trigger: -0.5,
                right_trigger: 1.8,
                left_thumbstick_x: 0.05,
                left_thumbstick_y: 0.05,
                right_thumbstick_x: 0.575,
                right_thumbstick_y: 0.0,
                timestamp_ns: 0,
            },
        );

        let mut rd: *mut IGameInputReadingObj = ptr::null_mut();
        assert_eq!(
            (gi_vtbl(gi).GetCurrentReading)(gi, GAMEINPUT_KIND_GAMEPAD, dev, &mut rd),
            S_OK
        );
        let mut gp = GameInputGamepadState::default();
        assert_eq!((rd_vtbl(rd).GetGamepadState)(rd, &mut gp), 1);
        assert_eq!(gp.left_trigger, 0.0);
        assert_eq!(gp.right_trigger, 1.0);
        assert_eq!(gp.left_thumbstick_x, 0.0);
        assert_eq!(gp.left_thumbstick_y, 0.0);
        assert!((gp.right_thumbstick_x - 0.5).abs() < 1e-4);
        assert_eq!((rd_vtbl(rd).Release)(rd), 0);

        let rumble = GameInputRumbleParams {
            low_frequency: 1.5,
            high_frequency: -0.2,
            left_trigger: 0.4,
            right_trigger: 0.9,
        };
        (dev_vtbl(dev).SetRumbleState)(dev, &rumble);
        let got = VirtualGamepad::last_rumble(dev_id);
        assert_eq!(got.low_frequency, 1.0);
        assert_eq!(got.high_frequency, 0.0);
        assert!((got.left_trigger - 0.4).abs() < 1e-5);
        assert!((got.right_trigger - 0.9).abs() < 1e-5);

        (dev_vtbl(dev).SetRumbleState)(dev, ptr::null());
        let reset = VirtualGamepad::last_rumble(dev_id);
        assert_eq!(reset.low_frequency, 0.0);
        assert_eq!(reset.right_trigger, 0.0);

        assert_eq!((dev_vtbl(dev).IsForceFeedbackMotorPoweredOn)(dev, 0), 1);
        assert_eq!((dev_vtbl(dev).IsForceFeedbackMotorPoweredOn)(dev, 9), 0);
        (dev_vtbl(dev).SetForceFeedbackMotorGain)(dev, 1, 2.5);
        assert_eq!(VirtualGamepad::motor_gain(dev_id, 1), 1.0);
        (dev_vtbl(dev).SetForceFeedbackMotorGain)(dev, 1, 0.35);
        assert!((VirtualGamepad::motor_gain(dev_id, 1) - 0.35).abs() < 1e-5);

        let hap = GameInputHapticFeedbackParams {
            waveform_index: 3,
            duration: 50_000,
            intensity: 0.8,
            play_count: 2,
            repeat_delay: 1_000,
        };
        assert_eq!((dev_vtbl(dev).SetHapticMotorState)(dev, 2, &hap), S_OK);
        assert_eq!(VirtualGamepad::last_haptic(dev_id, 2), hap);
        assert_eq!(
            (dev_vtbl(dev).SetHapticMotorState)(dev, 10, &hap),
            GAMEINPUT_E_HAPTIC_INFO_NOT_FOUND
        );

        (dev_vtbl(dev).SetInputSynchronizationState)(dev, 1);
        assert!(VirtualGamepad::is_input_sync_enabled(dev_id));
        assert_ne!(
            (dev_vtbl(dev).GetDeviceStatus)(dev) & GAMEINPUT_DEVICE_SYNCHRONIZED,
            0
        );
        (dev_vtbl(dev).SendInputSynchronizationHint)(dev);
        (dev_vtbl(dev).SendInputSynchronizationHint)(dev);
        assert_eq!(VirtualGamepad::sync_hint_count(dev_id), 2);
        (dev_vtbl(dev).SetInputSynchronizationState)(dev, 0);
        assert!(!VirtualGamepad::is_input_sync_enabled(dev_id));

        assert_eq!((dev_vtbl(dev).Release)(dev), 0);
        assert_eq!((gi_vtbl(gi).Release)(gi), 0);
    }
    VirtualGamepad::set_deadzone(0.08);
    VirtualGamepad::detach(dev_id);
}

#[test]
fn test_keyboard_and_mouse_com_readings() {
    let _g = lock_global();
    let dev_id = VirtualGamepad::attach();
    unsafe {
        let gi = create_gi();
        let mut dev: *mut IGameInputDeviceObj = ptr::null_mut();
        assert_eq!(
            (gi_vtbl(gi).FindDeviceFromPlatformHandle)(
                gi,
                dev_id as usize as *mut c_void,
                &mut dev
            ),
            S_OK
        );

        let mut kb = KraitKeyboardState::default();
        kb.keys[0x41] = 1;
        kb.keys[0x20] = 1;
        VirtualGamepad::inject_keyboard_state(dev_id, kb);

        let mut rd: *mut IGameInputReadingObj = ptr::null_mut();
        assert_eq!(
            (gi_vtbl(gi).GetCurrentReading)(gi, GAMEINPUT_KIND_KEYBOARD, dev, &mut rd),
            S_OK
        );
        assert_eq!((rd_vtbl(rd).GetInputKind)(rd), GAMEINPUT_KIND_KEYBOARD);
        assert!((rd_vtbl(rd).GetSequenceNumber)(rd, GAMEINPUT_KIND_KEYBOARD) > 0);
        assert_eq!((rd_vtbl(rd).GetSequenceNumber)(rd, GAMEINPUT_KIND_MOUSE), 0);
        assert_eq!((rd_vtbl(rd).GetKeyCount)(rd), 2);
        let mut keys = [GameInputKeyState::default(); 4];
        assert_eq!((rd_vtbl(rd).GetKeyState)(rd, 4, keys.as_mut_ptr()), 2);
        assert_eq!(keys[0].virtual_key, 0x20);
        assert_eq!(keys[1].virtual_key, 0x41);
        assert_eq!((rd_vtbl(rd).Release)(rd), 0);

        let rich_keys = [GameInputKeyState {
            scan_code: 0x1E,
            code_point: b'a' as u32,
            virtual_key: b'A',
            is_dead_key: 0,
        }];
        VirtualGamepad::inject_key_states(dev_id, &rich_keys);
        assert_eq!(
            (gi_vtbl(gi).GetCurrentReading)(gi, GAMEINPUT_KIND_KEYBOARD, dev, &mut rd),
            S_OK
        );
        assert_eq!((rd_vtbl(rd).GetKeyCount)(rd), 1);
        assert_eq!((rd_vtbl(rd).GetKeyState)(rd, 4, keys.as_mut_ptr()), 1);
        assert_eq!(keys[0], rich_keys[0]);
        assert_eq!((rd_vtbl(rd).Release)(rd), 0);

        VirtualGamepad::inject_mouse_state(
            dev_id,
            KraitMouseState {
                buttons: GAMEINPUT_MOUSE_LEFT_BUTTON | GAMEINPUT_MOUSE_RIGHT_BUTTON,
                position_x: 120,
                position_y: -45,
                wheel_x: 3,
                wheel_y: -6,
            },
        );
        assert_eq!(
            (gi_vtbl(gi).GetCurrentReading)(gi, GAMEINPUT_KIND_MOUSE, dev, &mut rd),
            S_OK
        );
        let mut ms = GameInputMouseState::default();
        assert_eq!((rd_vtbl(rd).GetMouseState)(rd, &mut ms), 1);
        assert_eq!(
            ms.buttons,
            GAMEINPUT_MOUSE_LEFT_BUTTON | GAMEINPUT_MOUSE_RIGHT_BUTTON
        );
        assert_eq!(ms.position_x, 120);
        assert_eq!(ms.position_y, -45);
        assert_eq!(ms.wheel_x, 3);
        assert_eq!(ms.wheel_y, -6);
        assert_eq!((rd_vtbl(rd).Release)(rd), 0);

        assert_eq!((dev_vtbl(dev).Release)(dev), 0);
        assert_eq!((gi_vtbl(gi).Release)(gi), 0);
    }
    VirtualGamepad::detach(dev_id);
}

#[test]
fn test_extended_input_kinds_all_states() {
    let _g = lock_global();
    let dev_id = VirtualGamepad::attach();
    unsafe {
        let gi = create_gi();
        let mut dev: *mut IGameInputDeviceObj = ptr::null_mut();
        assert_eq!(
            (gi_vtbl(gi).FindDeviceFromPlatformHandle)(
                gi,
                dev_id as usize as *mut c_void,
                &mut dev
            ),
            S_OK
        );

        let touch = GameInputTouchState {
            touch_id: 7,
            sensor_index: 0,
            position_x: 0.25,
            position_y: 0.75,
            pressure: 0.5,
            ..Default::default()
        };
        VirtualGamepad::inject_touch_states(dev_id, &[touch]);
        let mut rd: *mut IGameInputReadingObj = ptr::null_mut();
        assert_eq!(
            (gi_vtbl(gi).GetCurrentReading)(gi, GAMEINPUT_KIND_TOUCH, dev, &mut rd),
            S_OK
        );
        assert_eq!((rd_vtbl(rd).GetTouchCount)(rd), 1);
        let mut t_out = [GameInputTouchState::default(); 2];
        assert_eq!((rd_vtbl(rd).GetTouchState)(rd, 2, t_out.as_mut_ptr()), 1);
        assert_eq!(t_out[0], touch);
        let mut gp = GameInputGamepadState::default();
        assert_eq!((rd_vtbl(rd).GetGamepadState)(rd, &mut gp), 0);
        assert_eq!((rd_vtbl(rd).Release)(rd), 0);

        let motion = GameInputMotionState {
            acceleration_in_g_y: -1.0,
            angular_velocity_in_rad_per_sec_z: 0.5,
            heading_in_degrees_from_magnetic_north: 90.0,
            heading_accuracy: GAMEINPUT_SENSOR_ACCURACY_HIGH,
            ..Default::default()
        };
        VirtualGamepad::inject_motion_state(dev_id, motion);
        assert_eq!(
            (gi_vtbl(gi).GetCurrentReading)(gi, GAMEINPUT_KIND_MOTION, dev, &mut rd),
            S_OK
        );
        let mut m_out = GameInputMotionState::default();
        assert_eq!((rd_vtbl(rd).GetMotionState)(rd, &mut m_out), 1);
        assert_eq!(m_out, motion);
        assert_eq!((rd_vtbl(rd).Release)(rd), 0);

        let sensors = GameInputSensorsState {
            acceleration_in_g_z: 1.0,
            orientation_w: 1.0,
            heading_accuracy: GAMEINPUT_SENSOR_ACCURACY_APPROXIMATE,
            ..Default::default()
        };
        VirtualGamepad::inject_sensors_state(dev_id, sensors);
        assert_eq!(
            (gi_vtbl(gi).GetCurrentReading)(gi, GAMEINPUT_KIND_SENSORS, dev, &mut rd),
            S_OK
        );
        let mut s_out = GameInputSensorsState::default();
        assert_eq!((rd_vtbl(rd).GetSensorsState)(rd, &mut s_out), 1);
        assert_eq!(s_out, sensors);
        assert_eq!((rd_vtbl(rd).Release)(rd), 0);

        let arcade = GameInputArcadeStickState {
            buttons: GAMEINPUT_ARCADE_STICK_ACTION1 | GAMEINPUT_ARCADE_STICK_UP,
        };
        VirtualGamepad::inject_arcade_stick_state(dev_id, arcade);
        assert_eq!(
            (gi_vtbl(gi).GetCurrentReading)(gi, GAMEINPUT_KIND_ARCADE_STICK, dev, &mut rd),
            S_OK
        );
        let mut a_out = GameInputArcadeStickState::default();
        assert_eq!((rd_vtbl(rd).GetArcadeStickState)(rd, &mut a_out), 1);
        assert_eq!(a_out, arcade);
        assert_eq!((rd_vtbl(rd).Release)(rd), 0);

        let flight = GameInputFlightStickState {
            buttons: GAMEINPUT_FLIGHT_STICK_FIRE_PRIMARY,
            hat_switch: GAMEINPUT_SWITCH_UP_RIGHT,
            roll: -0.25,
            pitch: 0.5,
            yaw: 0.1,
            throttle: 0.9,
        };
        VirtualGamepad::inject_flight_stick_state(dev_id, flight);
        assert_eq!(
            (gi_vtbl(gi).GetCurrentReading)(gi, GAMEINPUT_KIND_FLIGHT_STICK, dev, &mut rd),
            S_OK
        );
        let mut f_out = GameInputFlightStickState::default();
        assert_eq!((rd_vtbl(rd).GetFlightStickState)(rd, &mut f_out), 1);
        assert_eq!(f_out, flight);
        assert_eq!((rd_vtbl(rd).Release)(rd), 0);

        let wheel = GameInputRacingWheelState {
            buttons: GAMEINPUT_RACING_WHEEL_NEXT_GEAR,
            pattern_shifter_gear: 3,
            wheel: -0.4,
            throttle: 0.85,
            brake: 0.1,
            clutch: 0.0,
            handbrake: 0.0,
        };
        VirtualGamepad::inject_racing_wheel_state(dev_id, wheel);
        assert_eq!(
            (gi_vtbl(gi).GetCurrentReading)(gi, GAMEINPUT_KIND_RACING_WHEEL, dev, &mut rd),
            S_OK
        );
        let mut w_out = GameInputRacingWheelState::default();
        assert_eq!((rd_vtbl(rd).GetRacingWheelState)(rd, &mut w_out), 1);
        assert_eq!(w_out, wheel);
        assert_eq!((rd_vtbl(rd).Release)(rd), 0);

        let ui = GameInputUiNavigationState {
            buttons: GAMEINPUT_UI_NAV_ACCEPT | GAMEINPUT_UI_NAV_DOWN,
        };
        VirtualGamepad::inject_ui_navigation_state(dev_id, ui);
        assert_eq!(
            (gi_vtbl(gi).GetCurrentReading)(gi, GAMEINPUT_KIND_UI_NAVIGATION, dev, &mut rd),
            S_OK
        );
        let mut u_out = GameInputUiNavigationState::default();
        assert_eq!((rd_vtbl(rd).GetUiNavigationState)(rd, &mut u_out), 1);
        assert_eq!(u_out, ui);
        assert_eq!((rd_vtbl(rd).Release)(rd), 0);

        VirtualGamepad::inject_controller_state(
            dev_id,
            &[0.1, -0.5, 1.0],
            &[1, 0, 1, 1],
            &[GAMEINPUT_SWITCH_LEFT],
        );
        assert_eq!(
            (gi_vtbl(gi).GetCurrentReading)(gi, GAMEINPUT_KIND_CONTROLLER, dev, &mut rd),
            S_OK
        );
        assert_eq!((rd_vtbl(rd).GetControllerAxisCount)(rd), 3);
        let mut axes = [0.0f32; 4];
        assert_eq!(
            (rd_vtbl(rd).GetControllerAxisState)(rd, 4, axes.as_mut_ptr()),
            3
        );
        assert_eq!(&axes[..3], &[0.1, -0.5, 1.0]);
        assert_eq!((rd_vtbl(rd).GetControllerButtonCount)(rd), 4);
        let mut btns = [0u8; 4];
        assert_eq!(
            (rd_vtbl(rd).GetControllerButtonState)(rd, 4, btns.as_mut_ptr()),
            4
        );
        assert_eq!(btns, [1, 0, 1, 1]);
        assert_eq!((rd_vtbl(rd).GetControllerSwitchCount)(rd), 1);
        let mut sw = [0i32; 2];
        assert_eq!(
            (rd_vtbl(rd).GetControllerSwitchState)(rd, 2, sw.as_mut_ptr()),
            1
        );
        assert_eq!(sw[0], GAMEINPUT_SWITCH_LEFT);
        assert_eq!((rd_vtbl(rd).Release)(rd), 0);

        assert_eq!((dev_vtbl(dev).Release)(dev), 0);
        assert_eq!((gi_vtbl(gi).Release)(gi), 0);
    }
    VirtualGamepad::detach(dev_id);
}

#[test]
fn test_force_feedback_effect_lifecycle() {
    let _g = lock_global();
    let dev_id = VirtualGamepad::attach();
    unsafe {
        let gi = create_gi();
        let mut dev: *mut IGameInputDeviceObj = ptr::null_mut();
        assert_eq!(
            (gi_vtbl(gi).FindDeviceFromPlatformHandle)(
                gi,
                dev_id as usize as *mut c_void,
                &mut dev
            ),
            S_OK
        );

        let params = GameInputForceFeedbackParams {
            kind: GAMEINPUT_FORCE_FEEDBACK_CONSTANT,
            data: GameInputForceFeedbackParamsData {
                constant: GameInputForceFeedbackConstantParams {
                    envelope: GameInputForceFeedbackEnvelope::default(),
                    magnitude: GameInputForceFeedbackMagnitude {
                        linear_x: 0.7,
                        ..Default::default()
                    },
                },
            },
        };
        let mut eff: *mut IGameInputForceFeedbackEffectObj = ptr::null_mut();
        assert_eq!(
            (dev_vtbl(dev).CreateForceFeedbackEffect)(dev, 99, &params, &mut eff),
            GAMEINPUT_E_FEEDBACK_NOT_SUPPORTED
        );
        assert_eq!(
            (dev_vtbl(dev).CreateForceFeedbackEffect)(dev, 2, &params, &mut eff),
            S_OK
        );

        let mut qi: *mut c_void = ptr::null_mut();
        assert_eq!(
            (ff_vtbl(eff).QueryInterface)(eff, &IID_IGAMEINPUT_FORCE_FEEDBACK_EFFECT, &mut qi),
            S_OK
        );
        assert_eq!((ff_vtbl(eff).Release)(eff), 1);
        assert_eq!((ff_vtbl(eff).GetMotorIndex)(eff), 2);
        assert_eq!((ff_vtbl(eff).GetGain)(eff), 1.0);
        (ff_vtbl(eff).SetGain)(eff, 1.5);
        assert_eq!((ff_vtbl(eff).GetGain)(eff), 1.0);
        (ff_vtbl(eff).SetGain)(eff, 0.4);
        assert!(((ff_vtbl(eff).GetGain)(eff) - 0.4).abs() < 1e-5);

        let mut got_params = GameInputForceFeedbackParams::default();
        (ff_vtbl(eff).GetParams)(eff, &mut got_params);
        assert_eq!(got_params.kind, GAMEINPUT_FORCE_FEEDBACK_CONSTANT);
        assert!((got_params.data.constant.magnitude.linear_x - 0.7).abs() < 1e-5);

        let new_params = GameInputForceFeedbackParams {
            kind: GAMEINPUT_FORCE_FEEDBACK_SINE_WAVE,
            data: GameInputForceFeedbackParamsData {
                sine_wave: GameInputForceFeedbackPeriodicParams {
                    frequency: 12.0,
                    ..Default::default()
                },
            },
        };
        assert_eq!((ff_vtbl(eff).SetParams)(eff, &new_params), 1);
        (ff_vtbl(eff).GetParams)(eff, &mut got_params);
        assert_eq!(got_params.kind, GAMEINPUT_FORCE_FEEDBACK_SINE_WAVE);
        assert_eq!(got_params.data.sine_wave.frequency, 12.0);

        assert_eq!(
            (ff_vtbl(eff).GetState)(eff),
            GAMEINPUT_FEEDBACK_EFFECT_STOPPED
        );
        (ff_vtbl(eff).SetState)(eff, GAMEINPUT_FEEDBACK_EFFECT_RUNNING);
        assert_eq!(
            (ff_vtbl(eff).GetState)(eff),
            GAMEINPUT_FEEDBACK_EFFECT_RUNNING
        );
        (ff_vtbl(eff).SetState)(eff, GAMEINPUT_FEEDBACK_EFFECT_PAUSED);
        assert_eq!(
            (ff_vtbl(eff).GetState)(eff),
            GAMEINPUT_FEEDBACK_EFFECT_PAUSED
        );

        let mut eff_dev: *mut IGameInputDeviceObj = ptr::null_mut();
        (ff_vtbl(eff).GetDevice)(eff, &mut eff_dev);
        assert!(!eff_dev.is_null());
        assert_eq!((dev_vtbl(eff_dev).Release)(eff_dev), 0);

        assert_eq!((ff_vtbl(eff).Release)(eff), 0);
        assert_eq!((dev_vtbl(dev).Release)(dev), 0);
        assert_eq!((gi_vtbl(gi).Release)(gi), 0);
    }
    VirtualGamepad::detach(dev_id);
}

#[test]
fn test_raw_device_reports() {
    let _g = lock_global();
    let dev_id = VirtualGamepad::attach();
    unsafe {
        let gi = create_gi();
        let mut dev: *mut IGameInputDeviceObj = ptr::null_mut();
        assert_eq!(
            (gi_vtbl(gi).FindDeviceFromPlatformHandle)(
                gi,
                dev_id as usize as *mut c_void,
                &mut dev
            ),
            S_OK
        );

        let mut rep: *mut IGameInputRawDeviceReportObj = ptr::null_mut();
        assert_eq!(
            (dev_vtbl(dev).CreateRawDeviceReport)(
                dev,
                0x05,
                GAMEINPUT_RAW_DEVICE_REPORT_FEATURE,
                &mut rep
            ),
            S_OK
        );
        let mut info = GameInputRawDeviceReportInfo::default();
        (rep_vtbl(rep).GetReportInfo)(rep, &mut info);
        assert_eq!(info.id, 0x05);
        assert_eq!(info.kind, GAMEINPUT_RAW_DEVICE_REPORT_FEATURE);
        assert_eq!((rep_vtbl(rep).GetRawDataSize)(rep), 64);

        let mut payload = [0u8; 64];
        payload[..4].copy_from_slice(&[0xAAu8, 0x55, 0x11, 0x22]);
        assert_eq!(
            (rep_vtbl(rep).SetRawData)(rep, 4, payload.as_ptr().cast()),
            0
        );
        assert_eq!(
            (rep_vtbl(rep).SetRawData)(rep, payload.len(), payload.as_ptr().cast()),
            1
        );
        assert_eq!((rep_vtbl(rep).SetItemValue)(rep, 0, -42), 1);
        assert_eq!((rep_vtbl(rep).SetItemValue)(rep, 1, 99), 1);
        let mut val = 0i64;
        assert_eq!((rep_vtbl(rep).GetItemValue)(rep, 0, &mut val), 1);
        assert_eq!(val, -42);
        assert_eq!((rep_vtbl(rep).ResetItemValue)(rep, 0), 1);
        assert_eq!((rep_vtbl(rep).GetItemValue)(rep, 0, &mut val), 1);
        assert_eq!(val, 0);
        assert_eq!((rep_vtbl(rep).ResetAllItems)(rep), 1);
        assert_eq!((rep_vtbl(rep).GetItemValue)(rep, 1, &mut val), 1);
        assert_eq!(val, 0);

        assert_eq!((dev_vtbl(dev).SetRawDeviceFeature)(dev, rep), S_OK);
        let mut feat: *mut IGameInputRawDeviceReportObj = ptr::null_mut();
        assert_eq!(
            (dev_vtbl(dev).GetRawDeviceFeature)(dev, 0x05, &mut feat),
            S_OK
        );
        let mut out_buf = [0u8; 4];
        assert_eq!(
            (rep_vtbl(feat).GetRawData)(feat, 4, out_buf.as_mut_ptr().cast()),
            4
        );
        assert_eq!(out_buf, payload[..4]);
        assert_eq!((rep_vtbl(feat).Release)(feat), 0);

        assert_eq!((dev_vtbl(dev).SendRawDeviceOutput)(dev, rep), S_OK);
        assert_eq!(
            &VirtualGamepad::last_raw_output(dev_id, 0x05).unwrap()[..4],
            &payload[..4]
        );
        assert_eq!((rep_vtbl(rep).Release)(rep), 0);

        VirtualGamepad::inject_raw_report(
            dev_id,
            0x09,
            GAMEINPUT_RAW_DEVICE_REPORT_INPUT,
            &[1, 2, 3],
        );
        let mut rd: *mut IGameInputReadingObj = ptr::null_mut();
        assert_eq!(
            (gi_vtbl(gi).GetCurrentReading)(gi, GAMEINPUT_KIND_RAW_DEVICE_REPORT, dev, &mut rd),
            S_OK
        );
        let mut rd_rep: *mut IGameInputRawDeviceReportObj = ptr::null_mut();
        assert_eq!((rd_vtbl(rd).GetRawReport)(rd, &mut rd_rep), 1);
        let mut rbuf = [0u8; 3];
        assert_eq!(
            (rep_vtbl(rd_rep).GetRawData)(rd_rep, 3, rbuf.as_mut_ptr().cast()),
            3
        );
        assert_eq!(rbuf, [1, 2, 3]);
        assert_eq!((rep_vtbl(rd_rep).Release)(rd_rep), 0);
        assert_eq!((rd_vtbl(rd).Release)(rd), 0);

        assert_eq!((dev_vtbl(dev).Release)(dev), 0);
        assert_eq!((gi_vtbl(gi).Release)(gi), 0);
    }
    VirtualGamepad::detach(dev_id);
}

struct DevCbCtx {
    calls: AtomicU32,
    last_status: AtomicU32,
}

unsafe extern "win64" fn on_device_event(
    _token: u64,
    ctx: *mut c_void,
    device: *mut c_void,
    _ts: u64,
    cur: u32,
    _prev: u32,
) {
    let ctx = &*(ctx.cast::<DevCbCtx>());
    let dev = device.cast::<IGameInputDeviceObj>();
    assert!(!dev.is_null());
    let _ = (dev_vtbl(dev).GetDeviceStatus)(dev);
    ctx.calls.fetch_add(1, Ordering::SeqCst);
    ctx.last_status.store(cur, Ordering::SeqCst);
}

#[test]
fn test_device_callbacks_and_enumeration() {
    let _g = lock_global();
    let dev_id = VirtualGamepad::attach();
    unsafe {
        let gi = create_gi();
        let ctx = DevCbCtx {
            calls: AtomicU32::new(0),
            last_status: AtomicU32::new(0),
        };
        let mut token = 0u64;
        assert_eq!(
            (gi_vtbl(gi).RegisterDeviceCallback)(
                gi,
                ptr::null_mut(),
                GAMEINPUT_KIND_GAMEPAD,
                GAMEINPUT_DEVICE_CONNECTED,
                GAMEINPUT_BLOCKING_ENUMERATION,
                (&ctx as *const DevCbCtx).cast_mut().cast(),
                Some(on_device_event),
                &mut token
            ),
            S_OK
        );
        assert!(ctx.calls.load(Ordering::SeqCst) >= 1);
        assert_ne!(
            ctx.last_status.load(Ordering::SeqCst) & GAMEINPUT_DEVICE_CONNECTED,
            0
        );

        let mut dev: *mut IGameInputDeviceObj = ptr::null_mut();
        assert_eq!(
            (gi_vtbl(gi).FindDeviceFromPlatformHandle)(
                gi,
                dev_id as usize as *mut c_void,
                &mut dev
            ),
            S_OK
        );
        let before = ctx.calls.load(Ordering::SeqCst);
        (dev_vtbl(dev).PowerOff)(dev);
        assert_eq!(ctx.calls.load(Ordering::SeqCst), before + 1);
        assert_eq!(
            ctx.last_status.load(Ordering::SeqCst),
            GAMEINPUT_DEVICE_NO_STATUS
        );
        assert_eq!((dev_vtbl(dev).Release)(dev), 0);

        (gi_vtbl(gi).StopCallback)(gi, token);
        let dev2 = VirtualGamepad::attach();
        assert_eq!(ctx.calls.load(Ordering::SeqCst), before + 1);
        assert_eq!((gi_vtbl(gi).UnregisterCallback)(gi, token, 0), 1);
        assert_eq!((gi_vtbl(gi).UnregisterCallback)(gi, token, 0), 0);
        VirtualGamepad::detach(dev2);
        assert_eq!((gi_vtbl(gi).Release)(gi), 0);
    }
    VirtualGamepad::detach(dev_id);
}

struct ReadCbCtx {
    count: AtomicU32,
    retained: AtomicUsize,
    sleep_us: u64,
}

unsafe extern "win64" fn on_reading_event(
    _token: u64,
    ctx: *mut c_void,
    reading: *mut c_void,
    _overrun: u8,
) {
    let ctx = &*(ctx.cast::<ReadCbCtx>());
    ctx.count.fetch_add(1, Ordering::SeqCst);
    let rd = reading.cast::<IGameInputReadingObj>();
    if ctx.sleep_us > 0 {
        std::thread::sleep(std::time::Duration::from_micros(ctx.sleep_us));
    }
    if ctx.retained.load(Ordering::SeqCst) == 0 {
        (rd_vtbl(rd).AddRef)(rd);
        ctx.retained.store(rd as usize, Ordering::SeqCst);
    }
}

#[test]
fn test_reading_callbacks_and_dispatcher_wait_handle() {
    let _g = lock_global();
    let dev_id = VirtualGamepad::attach();
    unsafe {
        let gi = create_gi();
        let mut disp: *mut IGameInputDispatcherObj = ptr::null_mut();
        assert_eq!((gi_vtbl(gi).CreateDispatcher)(gi, &mut disp), S_OK);
        let mut wh: *mut c_void = ptr::null_mut();
        assert_eq!((disp_vtbl(disp).OpenWaitHandle)(disp, &mut wh), S_OK);
        let fd = GameInputGetWaitHandleFd(wh);
        assert!(fd >= 0);

        let ctx = ReadCbCtx {
            count: AtomicU32::new(0),
            retained: AtomicUsize::new(0),
            sleep_us: 200,
        };
        let mut token = 0u64;
        assert_eq!(
            (gi_vtbl(gi).RegisterReadingCallback)(
                gi,
                ptr::null_mut(),
                GAMEINPUT_KIND_GAMEPAD,
                0.0,
                (&ctx as *const ReadCbCtx).cast_mut().cast(),
                Some(on_reading_event),
                &mut token
            ),
            S_OK
        );

        VirtualGamepad::inject_state(
            dev_id,
            KraitGamepadState {
                buttons: KRAIT_BTN_A,
                ..Default::default()
            },
        );
        VirtualGamepad::inject_state(
            dev_id,
            KraitGamepadState {
                buttons: KRAIT_BTN_B,
                ..Default::default()
            },
        );

        let mut pfd = libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        };
        assert_eq!(libc::poll(&mut pfd, 1, 50), 1);
        let mut val = 0u64;
        assert_eq!(
            libc::read(fd, (&mut val as *mut u64).cast(), size_of::<u64>()),
            size_of::<u64>() as isize
        );
        assert!(val >= 2);

        let more = (disp_vtbl(disp).Dispatch)(disp, 1);
        assert_eq!(more, 1);
        assert_eq!(ctx.count.load(Ordering::SeqCst), 1);

        let more2 = (disp_vtbl(disp).Dispatch)(disp, 0);
        assert_eq!(more2, 0);
        assert_eq!(ctx.count.load(Ordering::SeqCst), 2);

        let retained = ctx.retained.load(Ordering::SeqCst) as *mut IGameInputReadingObj;
        assert!(!retained.is_null());
        let mut gp = GameInputGamepadState::default();
        assert_eq!((rd_vtbl(retained).GetGamepadState)(retained, &mut gp), 1);
        assert_eq!(gp.buttons, KRAIT_BTN_A);
        assert_eq!((rd_vtbl(retained).Release)(retained), 0);

        (gi_vtbl(gi).StopCallback)(gi, token);
        assert_eq!((gi_vtbl(gi).UnregisterCallback)(gi, token, 0), 1);
        GameInputCloseWaitHandle(wh);
        assert_eq!((disp_vtbl(disp).Release)(disp), 0);
        assert_eq!((gi_vtbl(gi).Release)(gi), 0);
    }
    VirtualGamepad::detach(dev_id);
}

struct ValCbCtx {
    calls: AtomicU32,
    last_cur: AtomicU32,
    last_prev: AtomicU32,
}

unsafe extern "win64" fn on_sys_or_layout(
    _token: u64,
    ctx: *mut c_void,
    _device: *mut c_void,
    _ts: u64,
    cur: u32,
    prev: u32,
) {
    let ctx = &*(ctx.cast::<ValCbCtx>());
    ctx.calls.fetch_add(1, Ordering::SeqCst);
    ctx.last_cur.store(cur, Ordering::SeqCst);
    ctx.last_prev.store(prev, Ordering::SeqCst);
}

#[test]
fn test_system_button_and_keyboard_layout_callbacks() {
    let _g = lock_global();
    let dev_id = VirtualGamepad::attach();
    unsafe {
        let gi = create_gi();
        let sys_ctx = ValCbCtx {
            calls: AtomicU32::new(0),
            last_cur: AtomicU32::new(0),
            last_prev: AtomicU32::new(0),
        };
        let kb_ctx = ValCbCtx {
            calls: AtomicU32::new(0),
            last_cur: AtomicU32::new(0),
            last_prev: AtomicU32::new(0),
        };
        let mut sys_tok = 0u64;
        let mut kb_tok = 0u64;
        assert_eq!(
            (gi_vtbl(gi).RegisterSystemButtonCallback)(
                gi,
                ptr::null_mut(),
                GAMEINPUT_SYSTEM_BUTTON_GUIDE | GAMEINPUT_SYSTEM_BUTTON_SHARE,
                (&sys_ctx as *const ValCbCtx).cast_mut().cast(),
                Some(on_sys_or_layout),
                &mut sys_tok
            ),
            S_OK
        );
        assert_eq!(
            (gi_vtbl(gi).RegisterKeyboardLayoutCallback)(
                gi,
                ptr::null_mut(),
                (&kb_ctx as *const ValCbCtx).cast_mut().cast(),
                Some(on_sys_or_layout),
                &mut kb_tok
            ),
            S_OK
        );

        VirtualGamepad::inject_system_buttons(dev_id, GAMEINPUT_SYSTEM_BUTTON_GUIDE);
        assert_eq!(sys_ctx.calls.load(Ordering::SeqCst), 1);
        assert_eq!(
            sys_ctx.last_cur.load(Ordering::SeqCst),
            GAMEINPUT_SYSTEM_BUTTON_GUIDE
        );
        assert_eq!(
            sys_ctx.last_prev.load(Ordering::SeqCst),
            GAMEINPUT_SYSTEM_BUTTON_NONE
        );

        VirtualGamepad::inject_keyboard_layout(dev_id, 0x0411);
        assert_eq!(kb_ctx.calls.load(Ordering::SeqCst), 1);
        assert_eq!(kb_ctx.last_cur.load(Ordering::SeqCst), 0x0411);
        assert_eq!(kb_ctx.last_prev.load(Ordering::SeqCst), 0x0409);

        (gi_vtbl(gi).StopCallback)(gi, sys_tok);
        VirtualGamepad::inject_system_buttons(dev_id, GAMEINPUT_SYSTEM_BUTTON_SHARE);
        assert_eq!(sys_ctx.calls.load(Ordering::SeqCst), 1);

        assert_eq!((gi_vtbl(gi).UnregisterCallback)(gi, sys_tok, 0), 1);
        assert_eq!((gi_vtbl(gi).UnregisterCallback)(gi, kb_tok, 0), 1);
        assert_eq!((gi_vtbl(gi).Release)(gi), 0);
    }
    VirtualGamepad::detach(dev_id);
}

#[test]
fn test_aggregate_device() {
    let _g = lock_global();
    let d1 = VirtualGamepad::attach();
    let d2 = VirtualGamepad::attach();
    unsafe {
        let gi = create_gi();
        let mut agg: *mut IGameInputDeviceObj = ptr::null_mut();
        assert_eq!(
            (gi_vtbl(gi).CreateAggregateDevice)(gi, GAMEINPUT_KIND_GAMEPAD, &mut agg),
            S_OK
        );
        let info = (dev_vtbl(agg).GetDeviceInfo)(agg);
        assert_eq!((*info).device_family, GAMEINPUT_FAMILY_AGGREGATE);

        let params = GameInputForceFeedbackParams::default();
        let mut eff: *mut IGameInputForceFeedbackEffectObj = ptr::null_mut();
        assert_eq!(
            (dev_vtbl(agg).CreateForceFeedbackEffect)(agg, 0, &params, &mut eff),
            GAMEINPUT_E_AGGREGATE_OPERATION_NOT_SUPPORTED
        );

        VirtualGamepad::inject_state(
            d1,
            KraitGamepadState {
                buttons: KRAIT_BTN_A,
                ..Default::default()
            },
        );
        VirtualGamepad::inject_state(
            d2,
            KraitGamepadState {
                buttons: KRAIT_BTN_Y,
                ..Default::default()
            },
        );

        let mut rd: *mut IGameInputReadingObj = ptr::null_mut();
        assert_eq!(
            (gi_vtbl(gi).GetCurrentReading)(gi, GAMEINPUT_KIND_GAMEPAD, agg, &mut rd),
            S_OK
        );
        let mut gp = GameInputGamepadState::default();
        assert_eq!((rd_vtbl(rd).GetGamepadState)(rd, &mut gp), 1);
        assert_eq!(gp.buttons, KRAIT_BTN_A | KRAIT_BTN_Y);
        assert_eq!((rd_vtbl(rd).Release)(rd), 0);

        assert_eq!((dev_vtbl(agg).Release)(agg), 0);
        assert_eq!((gi_vtbl(gi).Release)(gi), 0);
    }
    VirtualGamepad::detach(d1);
    VirtualGamepad::detach(d2);
}

extern "win64" fn legacy_dev_cb(_tok: u64, ctx: *mut c_void, _dev_id: u32, _connected: u32) {
    unsafe {
        (*(ctx.cast::<AtomicU32>())).fetch_add(1, Ordering::SeqCst);
    }
}

extern "win64" fn legacy_read_cb(
    _tok: u64,
    ctx: *mut c_void,
    _dev_id: u32,
    _kind: u32,
    _ts_ns: u64,
) {
    unsafe {
        (*(ctx.cast::<AtomicU32>())).fetch_add(1, Ordering::SeqCst);
    }
}

#[test]
fn test_legacy_c_exports_and_error_paths() {
    let _g = lock_global();
    unsafe {
        let mut gi: KraitGameInputHandle = ptr::null_mut();
        assert_eq!(GameInputCreate(&mut gi), KRAIT_STATUS_SUCCESS);

        let mut info = KraitGameInputDeviceInfo::default();
        assert_eq!(
            GameInputGetDeviceInfo(ptr::null_mut(), 1, &mut info),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        assert_eq!(
            GameInputGetDeviceInfo(gi, 999_999, &mut info),
            KRAIT_STATUS_NOT_FOUND
        );

        let mut gp = KraitGamepadState::default();
        assert_eq!(
            GameInputGetCurrentGamepadReading(gi, 999_999, &mut gp),
            KRAIT_STATUS_NOT_FOUND
        );
        let mut kb = KraitKeyboardState::default();
        assert_eq!(
            GameInputGetCurrentKeyboardReading(gi, 999_999, &mut kb),
            KRAIT_STATUS_NOT_FOUND
        );
        let mut ms = KraitMouseState::default();
        assert_eq!(
            GameInputGetCurrentMouseReading(gi, 999_999, &mut ms),
            KRAIT_STATUS_NOT_FOUND
        );
        let r = KraitRumbleParams::default();
        assert_eq!(
            GameInputSetRumbleState(gi, 999_999, &r),
            KRAIT_STATUS_NOT_FOUND
        );

        let dev_count = AtomicU32::new(0);
        let mut dtok = 0u64;
        assert_eq!(
            GameInputRegisterDeviceCallback(
                gi,
                (&dev_count as *const AtomicU32).cast_mut().cast(),
                Some(legacy_dev_cb),
                &mut dtok
            ),
            KRAIT_STATUS_SUCCESS
        );
        let dev_id = VirtualGamepad::attach();
        assert_eq!(dev_count.load(Ordering::SeqCst), 1);

        let mut disp: KraitGameInputDispatcherHandle = ptr::null_mut();
        assert_eq!(
            GameInputCreateDispatcher(gi, &mut disp),
            KRAIT_STATUS_SUCCESS
        );
        let read_count = AtomicU32::new(0);
        let mut rtok = 0u64;
        assert_eq!(
            GameInputRegisterReadingCallback(
                gi,
                dev_id,
                KRAIT_GAMEINPUT_KIND_GAMEPAD,
                (&read_count as *const AtomicU32).cast_mut().cast(),
                Some(legacy_read_cb),
                &mut rtok
            ),
            KRAIT_STATUS_SUCCESS
        );
        VirtualGamepad::inject_state(dev_id, KraitGamepadState::default());
        let mut dispatched = 0u32;
        assert_eq!(
            GameInputDispatchEvents(disp, 0, &mut dispatched),
            KRAIT_STATUS_SUCCESS
        );
        assert_eq!(dispatched, 1);
        assert_eq!(read_count.load(Ordering::SeqCst), 1);

        GameInputUnregisterReadingCallback(gi, rtok);
        GameInputReleaseDispatcher(disp);
        GameInputUnregisterDeviceCallback(gi, dtok);
        VirtualGamepad::detach(dev_id);

        let mut name = [0 as c_char; 32];
        assert_eq!(
            GameInputProbeBackendName(name.as_mut_ptr(), 32),
            KRAIT_STATUS_SUCCESS
        );
        let s = CStr::from_ptr(name.as_ptr()).to_str().unwrap();
        assert!(s == "evdev" || s == "sdl3");
        assert_eq!(
            GameInputProbeBackendName(ptr::null_mut(), 0),
            KRAIT_STATUS_INVALID_PARAMETER
        );
        let _ = GameInputEnumerateEvdevDevices();
        GameInputRelease(gi);
    }
}

#[test]
fn test_abi_struct_layouts() {
    let ptr_size = size_of::<*const c_void>();
    assert_eq!(size_of::<AppLocalDeviceId>(), 32);
    assert_eq!(size_of::<Guid>(), 16);
    assert_eq!(size_of::<GameInputVersion>(), 8);
    assert_eq!(size_of::<IGameInputVtbl>(), 22 * ptr_size);
    assert_eq!(size_of::<IGameInputDeviceVtbl>(), 19 * ptr_size);
    assert_eq!(size_of::<IGameInputReadingVtbl>(), 27 * ptr_size);
    assert_eq!(size_of::<IGameInputDispatcherVtbl>(), 5 * ptr_size);
    assert_eq!(
        size_of::<IGameInputForceFeedbackEffectVtbl>(),
        11 * ptr_size
    );
    assert_eq!(size_of::<IGameInputRawDeviceReportVtbl>(), 12 * ptr_size);
}

#[test]
fn test_com_reading_retains_device_reference() {
    let _g = lock_global();
    let dev_id = VirtualGamepad::attach();
    unsafe {
        let gi = create_gi();
        VirtualGamepad::inject_state(
            dev_id,
            KraitGamepadState {
                buttons: KRAIT_BTN_MENU,
                ..Default::default()
            },
        );
        let mut rd: *mut IGameInputReadingObj = ptr::null_mut();
        assert_eq!(
            (gi_vtbl(gi).GetCurrentReading)(gi, GAMEINPUT_KIND_GAMEPAD, ptr::null_mut(), &mut rd),
            S_OK
        );
        let mut dev: *mut IGameInputDeviceObj = ptr::null_mut();
        (rd_vtbl(rd).GetDevice)(rd, &mut dev);
        assert!(!dev.is_null());
        assert_eq!((rd_vtbl(rd).Release)(rd), 0);

        let mut qi: *mut c_void = ptr::null_mut();
        assert_eq!(
            (dev_vtbl(dev).QueryInterface)(dev, &IID_IUNKNOWN, &mut qi),
            S_OK
        );
        assert_eq!((dev_vtbl(dev).AddRef)(dev), 3);
        assert_eq!((dev_vtbl(dev).Release)(dev), 2);
        assert_eq!((dev_vtbl(dev).Release)(dev), 1);
        let info = (dev_vtbl(dev).GetDeviceInfo)(dev);
        assert_eq!((*info).vendor_id, 0x045E);
        assert_eq!((dev_vtbl(dev).Release)(dev), 0);
        assert_eq!((gi_vtbl(gi).Release)(gi), 0);
    }
    VirtualGamepad::detach(dev_id);
}

#[test]
fn test_gameinput_v3_and_mapper() {
    let _g = lock_global();
    let dev_id = VirtualGamepad::attach();
    unsafe {
        let mut gi_v3: *mut c_void = ptr::null_mut();
        assert_eq!(GameInputInitialize(&IID_IGAMEINPUT_V3, &mut gi_v3), S_OK);
        assert!(!gi_v3.is_null());
        let gi = gi_v3 as *mut IGameInputObj;

        let mut qi_v3: *mut c_void = ptr::null_mut();
        assert_eq!(
            (gi_vtbl(gi).QueryInterface)(gi, &IID_IGAMEINPUT_V3, &mut qi_v3),
            S_OK
        );
        assert_eq!(qi_v3, gi_v3);
        assert_eq!((gi_vtbl(gi).Release)(gi), 1);

        let app_id = VirtualGamepad::app_local_device_id(dev_id).expect("app local id");
        let gi_v3_vtbl = &*((*gi).lp_vtbl.cast::<IGameInputV3Vtbl>());
        let mut dev: *mut IGameInputDeviceObj = ptr::null_mut();
        assert_eq!(
            (gi_v3_vtbl.v2.v1.FindDeviceFromId)(gi, &app_id, &mut dev),
            S_OK
        );

        let mut mapper: *mut IGameInputMapperObj = ptr::null_mut();
        assert_eq!(
            GameInputDeviceCreateMapper(ptr::null_mut(), &mut mapper),
            E_INVALIDARG
        );
        assert_eq!(GameInputDeviceCreateMapper(dev, ptr::null_mut()), E_POINTER);
        assert_eq!(GameInputDeviceCreateMapper(dev, &mut mapper), S_OK);
        assert!(!mapper.is_null());

        let mvtbl = &*(*mapper).vtbl;
        let mut mqi: *mut c_void = ptr::null_mut();
        assert_eq!(
            (mvtbl.QueryInterface)(mapper, &IID_IGAMEINPUT_MAPPER, &mut mqi),
            S_OK
        );
        assert_eq!((mvtbl.AddRef)(mapper), 3);
        assert_eq!((mvtbl.Release)(mapper), 2);
        assert_eq!((mvtbl.Release)(mapper), 1);

        let mut axis = GameInputAxisMapping::default();
        let mut btn = GameInputButtonMapping::default();
        let mut sw = GameInputSwitchMapping::default();

        assert_eq!((mvtbl.GetGamepadAxisMappingInfo)(mapper, 0, &mut axis), 1);
        assert_eq!(axis.controller_element_kind, GAMEINPUT_ELEMENT_AXIS);
        assert_eq!((mvtbl.GetGamepadAxisMappingInfo)(mapper, 99, &mut axis), 0);
        assert_eq!((mvtbl.GetGamepadButtonMappingInfo)(mapper, 1, &mut btn), 1);
        assert_eq!(btn.controller_element_kind, GAMEINPUT_ELEMENT_BUTTON);
        assert_eq!(
            (mvtbl.GetArcadeStickButtonMappingInfo)(mapper, 0, &mut btn),
            1
        );
        assert_eq!(
            (mvtbl.GetArcadeStickAxisMappingInfo)(mapper, 0, &mut axis),
            1
        );
        assert_eq!(
            (mvtbl.GetFlightStickAxisMappingInfo)(mapper, 0, &mut axis),
            1
        );
        assert_eq!(
            (mvtbl.GetFlightStickButtonMappingInfo)(mapper, 0, &mut btn),
            1
        );
        assert_eq!(
            (mvtbl.GetFlightStickSwitchMappingInfo)(mapper, 0, &mut sw),
            1
        );
        assert_eq!(sw.controller_element_kind, GAMEINPUT_ELEMENT_SWITCH);
        assert_eq!(
            (mvtbl.GetRacingWheelAxisMappingInfo)(mapper, 0, &mut axis),
            1
        );
        assert_eq!(
            (mvtbl.GetRacingWheelButtonMappingInfo)(mapper, 0, &mut btn),
            1
        );
        assert_eq!(
            (mvtbl.GetUiNavigationAxisMappingInfo)(mapper, 0, &mut axis),
            1
        );
        assert_eq!(
            (mvtbl.GetUiNavigationButtonMappingInfo)(mapper, 0, &mut btn),
            1
        );
        assert_eq!((mvtbl.GetRawAxisMappingInfo)(mapper, 0, &mut axis), 1);
        assert_eq!((mvtbl.GetRawButtonMappingInfo)(mapper, 0, &mut btn), 1);
        assert_eq!((mvtbl.GetRawSwitchMappingInfo)(mapper, 0, &mut sw), 1);

        assert_eq!(core::mem::size_of::<GameInputAxisMapping>(), 20);
        assert_eq!(core::mem::size_of::<GameInputButtonMapping>(), 16);
        assert_eq!(core::mem::size_of::<GameInputSwitchMapping>(), 8);

        assert_eq!((mvtbl.Release)(mapper), 0);
        assert_eq!((dev_vtbl(dev).Release)(dev), 0);
        assert_eq!((gi_vtbl(gi).Release)(gi), 0);
    }
    VirtualGamepad::detach(dev_id);
}

#[test]
fn gameinput_hardening_regressions() {
    let _g = lock_global();
    let dev_id = VirtualGamepad::attach();
    unsafe {
        // 1. Exact Win64 ForceFeedbackEnvelope size and IID_IGAMEINPUT_V1 byte 0xC0.
        assert_eq!(size_of::<GameInputForceFeedbackEnvelope>(), 48);
        assert_eq!(IID_IGAMEINPUT_V1.data4[5], 0xC0);

        // 2. GetDeviceInfo pointers remain stable across repeated calls on the same device.
        let gi = create_gi();
        let app_id = VirtualGamepad::app_local_device_id(dev_id).expect("app local id");
        let mut dev: *mut IGameInputDeviceObj = ptr::null_mut();
        assert_eq!((gi_vtbl(gi).FindDeviceFromId)(gi, &app_id, &mut dev), S_OK);
        let p1 = (dev_vtbl(dev).GetDeviceInfo)(dev);
        let p2 = (dev_vtbl(dev).GetDeviceInfo)(dev);
        assert!(!p1.is_null() && !p2.is_null());
        assert_eq!((*p1).vendor_id, 0x045E);
        assert_eq!((*p2).vendor_id, 0x045E);
        assert!(!(*p1).display_name.is_null());
        assert!((*(*p1).display_name).size_in_bytes > 0);

        // 3. StopCallback / UnregisterCallback purge queued dispatcher events.
        let mut disp: *mut IGameInputDispatcherObj = ptr::null_mut();
        assert_eq!((gi_vtbl(gi).CreateDispatcher)(gi, &mut disp), S_OK);
        let ctx = ReadCbCtx {
            count: AtomicU32::new(0),
            retained: AtomicUsize::new(0),
            sleep_us: 0,
        };
        let mut token = 0u64;
        assert_eq!(
            (gi_vtbl(gi).RegisterReadingCallback)(
                gi,
                dev,
                GAMEINPUT_KIND_GAMEPAD,
                0.0,
                (&ctx as *const ReadCbCtx).cast_mut().cast(),
                Some(on_reading_event),
                &mut token
            ),
            S_OK
        );
        VirtualGamepad::inject_state(
            dev_id,
            KraitGamepadState {
                buttons: KRAIT_BTN_X,
                ..Default::default()
            },
        );
        (gi_vtbl(gi).StopCallback)(gi, token);
        assert_eq!((gi_vtbl(gi).UnregisterCallback)(gi, token, 1000), 1);
        assert_eq!((disp_vtbl(disp).Dispatch)(disp, 0), 0);
        assert_eq!(ctx.count.load(Ordering::SeqCst), 0);

        assert_eq!((disp_vtbl(disp).Release)(disp), 0);
        assert_eq!((dev_vtbl(dev).Release)(dev), 0);
        assert_eq!((gi_vtbl(gi).Release)(gi), 0);
    }
    VirtualGamepad::detach(dev_id);
}

struct ReentrantCtx {
    gi: *mut IGameInputObj,
    token: u64,
    unreg_ret: AtomicU32,
}

unsafe extern "win64" fn on_reentrant_reading(
    _token: u64,
    context: *mut c_void,
    _reading: *mut c_void,
    _has_overrun: u8,
) {
    let ctx = &*(context as *const ReentrantCtx);
    let r = (gi_vtbl(ctx.gi).UnregisterCallback)(ctx.gi, ctx.token, 50_000);
    ctx.unreg_ret.store(u32::from(r), Ordering::SeqCst);
}

#[test]
fn test_gameinput_com_vtable_fd_button_filter_and_reentrancy() {
    let _g = lock_global();
    let dev_id = VirtualGamepad::attach();
    unsafe {
        // 1. v0 -> QI(V2) dispatches CreateAggregateDevice cleanly; null this -> E_POINTER.
        let gi = create_gi();
        let mut null_out: *mut c_void = ptr::null_mut();
        assert_eq!(
            (gi_vtbl(gi).QueryInterface)(ptr::null_mut(), &IID_IUNKNOWN, &mut null_out),
            E_POINTER
        );
        let mut v2_ptr: *mut c_void = ptr::null_mut();
        assert_eq!(
            (gi_vtbl(gi).QueryInterface)(gi, &IID_IGAMEINPUT_V2, &mut v2_ptr),
            S_OK
        );
        let v2_obj = v2_ptr.cast::<IGameInputObj>();
        let v2_vtbl = &*(*v2_obj).lp_vtbl.cast::<IGameInputV2Vtbl>();
        let mut agg: *mut IGameInputDeviceObj = ptr::null_mut();
        assert_eq!(
            (v2_vtbl.CreateAggregateDevice)(v2_obj, GAMEINPUT_KIND_GAMEPAD, &mut agg),
            S_OK
        );
        assert!(!agg.is_null());
        assert_eq!((dev_vtbl(agg).Release)(agg), 0);

        // 2. Repeated GetDeviceInfo returns stable identical pointer without rebuilding.
        let app_id = VirtualGamepad::app_local_device_id(dev_id).expect("app local id");
        let mut dev: *mut IGameInputDeviceObj = ptr::null_mut();
        assert_eq!(
            (v2_vtbl.v1.FindDeviceFromId)(v2_obj, &app_id, &mut dev),
            S_OK
        );
        let p1 = (dev_vtbl(dev).GetDeviceInfo)(dev);
        let p2 = (dev_vtbl(dev).GetDeviceInfo)(dev);
        assert_eq!(p1, p2);

        // 3. Releasing dispatcher before GameInputCloseWaitHandle does not double-close.
        let mut disp: *mut IGameInputDispatcherObj = ptr::null_mut();
        assert_eq!((gi_vtbl(gi).CreateDispatcher)(gi, &mut disp), S_OK);
        let mut wh: *mut c_void = ptr::null_mut();
        assert_eq!((disp_vtbl(disp).OpenWaitHandle)(disp, &mut wh), S_OK);
        assert!(!wh.is_null());
        assert_eq!((disp_vtbl(disp).Release)(disp), 0);
        GameInputCloseWaitHandle(wh);

        // 4. System button callback honors button_filter.
        let sys_ctx = ValCbCtx {
            calls: AtomicU32::new(0),
            last_cur: AtomicU32::new(0),
            last_prev: AtomicU32::new(0),
        };
        let mut sys_tok = 0u64;
        assert_eq!(
            (gi_vtbl(gi).RegisterSystemButtonCallback)(
                gi,
                dev,
                GAMEINPUT_SYSTEM_BUTTON_SHARE,
                (&sys_ctx as *const ValCbCtx).cast_mut().cast(),
                Some(on_sys_or_layout),
                &mut sys_tok
            ),
            S_OK
        );
        VirtualGamepad::inject_system_buttons(dev_id, GAMEINPUT_SYSTEM_BUTTON_GUIDE);
        assert_eq!(sys_ctx.calls.load(Ordering::SeqCst), 0);
        VirtualGamepad::inject_system_buttons(
            dev_id,
            GAMEINPUT_SYSTEM_BUTTON_GUIDE | GAMEINPUT_SYSTEM_BUTTON_SHARE,
        );
        assert_eq!(sys_ctx.calls.load(Ordering::SeqCst), 1);
        assert_eq!((gi_vtbl(gi).UnregisterCallback)(gi, sys_tok, 1000), 1);

        // 5. Reentrant UnregisterCallback inside a callback returns 0 without deadlocking.
        let mut rctx = ReentrantCtx {
            gi,
            token: 0,
            unreg_ret: AtomicU32::new(99),
        };
        let mut rtok = 0u64;
        assert_eq!(
            (gi_vtbl(gi).RegisterReadingCallback)(
                gi,
                dev,
                GAMEINPUT_KIND_GAMEPAD,
                0.0,
                (&raw mut rctx).cast(),
                Some(on_reentrant_reading),
                &mut rtok
            ),
            S_OK
        );
        rctx.token = rtok;
        VirtualGamepad::inject_state(
            dev_id,
            KraitGamepadState {
                buttons: KRAIT_BTN_A,
                ..Default::default()
            },
        );
        assert_eq!(rctx.unreg_ret.load(Ordering::SeqCst), 0);

        assert_eq!((dev_vtbl(dev).Release)(dev), 0);
        assert_eq!((v2_vtbl.v1.Release)(v2_obj), 1);
        assert_eq!((gi_vtbl(gi).Release)(gi), 0);
    }
    VirtualGamepad::detach(dev_id);
}

#[test]
fn gameinput_v4_class_factory_system_buttons_pnp_and_evdev_mapper() {
    let _guard = lock_global();
    let dev_id = VirtualGamepad::attach();
    unsafe {
        let mut gi_v4: *mut c_void = ptr::null_mut();
        assert_eq!(GameInputInitialize(&IID_IGAMEINPUT_V4, &mut gi_v4), S_OK);
        assert!(!gi_v4.is_null());

        let mut cf_ptr: *mut c_void = ptr::null_mut();
        assert_eq!(
            DllGetClassObject(&IID_IGAMEINPUT_V4, &IID_ICLASS_FACTORY, &mut cf_ptr),
            S_OK
        );
        assert!(!cf_ptr.is_null());
        let cf = cf_ptr.cast::<IClassFactoryObj>();
        let cf_vtbl = &*(*cf).vtbl;
        let mut gi_from_cf: *mut c_void = ptr::null_mut();
        assert_eq!(
            (cf_vtbl.CreateInstance)(cf, ptr::null_mut(), &IID_IGAMEINPUT_V4, &mut gi_from_cf),
            S_OK
        );
        assert!(!gi_from_cf.is_null());
        assert_eq!((cf_vtbl.LockServer)(cf, 1), S_OK);
        assert_eq!((cf_vtbl.Release)(cf), 0);
        assert_eq!(DllCanUnloadNow(), 1);

        let v3_vtbl = &*(*(gi_v4.cast::<*const IGameInputV3Vtbl>()));
        (v3_vtbl.v2.v1.Release)(gi_from_cf.cast());

        VirtualGamepad::inject_system_buttons(dev_id, GAMEINPUT_SYSTEM_BUTTON_GUIDE);
        let mut rd: *mut IGameInputReadingObj = ptr::null_mut();
        assert_eq!(
            (v3_vtbl.v2.v1.GetCurrentReading)(
                gi_v4.cast(),
                GAMEINPUT_KIND_SYSTEM_BUTTON,
                ptr::null_mut(),
                &mut rd
            ),
            S_OK
        );
        assert!(!rd.is_null());
        let mut sys = GameInputSystemButtonState::default();
        assert_eq!(((*(*rd).lp_vtbl).GetSystemButtonState)(rd, &mut sys), 1);
        assert_eq!(sys.buttons, GAMEINPUT_SYSTEM_BUTTON_GUIDE);

        let mut dev: *mut IGameInputDeviceObj = ptr::null_mut();
        ((*(*rd).lp_vtbl).GetDevice)(rd, &mut dev);
        assert!(!dev.is_null());
        let mut pnp = [0u8; 128];
        assert_eq!(
            ((*(*dev).lp_vtbl).GetPnpPath)(dev, pnp.len() as u32, pnp.as_mut_ptr()),
            S_OK
        );
        let pnp_str = CStr::from_ptr(pnp.as_ptr().cast()).to_str().unwrap();
        assert!(pnp_str.contains("VID_045E&PID_0B12"));
        assert_eq!(
            ((*(*dev).lp_vtbl).GetPnpPath)(dev, 4, pnp.as_mut_ptr()),
            E_INVALIDARG
        );

        ((*(*dev).lp_vtbl).Release)(dev);
        ((*(*rd).lp_vtbl).Release)(rd);
        (v3_vtbl.v2.v1.Release)(gi_v4.cast());

        let mut events_read = 0u32;
        let gi = create_gi();
        assert_eq!(
            GameInputPollEvdev(gi.cast(), &mut events_read),
            KRAIT_STATUS_SUCCESS
        );
        (gi_vtbl(gi).Release)(gi);
    }
    VirtualGamepad::detach(dev_id);

    let mut mapper = EvdevGamepadMapper::new();
    assert!(mapper
        .apply_event(RawInputEvent {
            type_: evdev::EV_KEY,
            code: evdev::BTN_SOUTH,
            value: 1,
            ..Default::default()
        })
        .is_none());
    assert!(mapper
        .apply_event(RawInputEvent {
            type_: evdev::EV_KEY,
            code: evdev::BTN_MODE,
            value: 1,
            ..Default::default()
        })
        .is_none());
    assert!(mapper
        .apply_event(RawInputEvent {
            type_: evdev::EV_ABS,
            code: evdev::ABS_HAT0X,
            value: -1,
            ..Default::default()
        })
        .is_none());
    assert!(mapper
        .apply_event(RawInputEvent {
            type_: evdev::EV_ABS,
            code: evdev::ABS_RZ,
            value: 255,
            ..Default::default()
        })
        .is_none());
    let sample = mapper
        .apply_event(RawInputEvent {
            type_: evdev::EV_SYN,
            code: evdev::SYN_REPORT,
            value: 0,
            ..Default::default()
        })
        .expect("expected sample on SYN_REPORT");
    assert_ne!(sample.gamepad.buttons & KRAIT_BTN_A, 0);
    assert_ne!(sample.gamepad.buttons & KRAIT_BTN_DPAD_LEFT, 0);
    assert!((sample.gamepad.right_trigger - 1.0).abs() < 0.001);
    assert_eq!(sample.system_buttons, GAMEINPUT_SYSTEM_BUTTON_GUIDE);
}

#[test]
fn gameinput_v31_v4_aggregate_merge_and_mapper() {
    struct DetachGuard(u32);
    impl Drop for DetachGuard {
        fn drop(&mut self) {
            VirtualGamepad::detach(self.0);
        }
    }
    let _guard = lock_global();
    let d1 = DetachGuard(VirtualGamepad::attach());
    let d2 = DetachGuard(VirtualGamepad::attach());
    unsafe {
        let gi = create_gi();
        let vt = gi_vtbl(gi);

        // v3.1 and v4 QueryInterface parity
        let mut v31: *mut std::ffi::c_void = ptr::null_mut();
        assert_eq!(
            (vt.QueryInterface)(gi, &IID_IGAMEINPUT_V3_1, &mut v31),
            S_OK
        );
        let mut v4: *mut std::ffi::c_void = ptr::null_mut();
        assert_eq!((vt.QueryInterface)(gi, &IID_IGAMEINPUT_V4, &mut v4), S_OK);

        VirtualGamepad::inject_state(
            d1.0,
            KraitGamepadState {
                buttons: KRAIT_BTN_A,
                left_trigger: 0.25,
                left_thumbstick_x: 1.0,
                ..Default::default()
            },
        );
        VirtualGamepad::inject_state(
            d2.0,
            KraitGamepadState {
                buttons: KRAIT_BTN_B,
                left_trigger: 0.85,
                left_thumbstick_x: -0.3,
                right_thumbstick_y: -1.0,
                ..Default::default()
            },
        );

        let mut agg: *mut IGameInputDeviceObj = ptr::null_mut();
        assert_eq!(
            (vt.CreateAggregateDevice)(gi, GAMEINPUT_KIND_GAMEPAD, &mut agg),
            S_OK
        );
        let mut reading: *mut IGameInputReadingObj = ptr::null_mut();
        assert_eq!(
            (vt.GetCurrentReading)(gi, GAMEINPUT_KIND_GAMEPAD, agg, &mut reading),
            S_OK
        );
        let rvt = rd_vtbl(reading);
        let mut merged = GameInputGamepadState::default();
        assert_eq!((rvt.GetGamepadState)(reading, &mut merged), 1);
        assert_ne!(merged.buttons & GAMEINPUT_GAMEPAD_A, 0);
        assert_ne!(merged.buttons & GAMEINPUT_GAMEPAD_B, 0);
        assert!((merged.left_trigger - 0.85).abs() < 1e-4);
        assert!((merged.left_thumbstick_x - 1.0).abs() < 1e-4);
        assert!((merged.right_thumbstick_y - (-1.0)).abs() < 1e-4);

        // Device/reading v1 QI, battery, haptic state, and IGameInputMapper
        let dvt = dev_vtbl(agg);
        let mut dev_v1: *mut std::ffi::c_void = ptr::null_mut();
        assert_eq!(
            (dvt.QueryInterface)(agg, &IID_IGAMEINPUT_DEVICE_V1, &mut dev_v1),
            S_OK
        );
        let mut rd_v1: *mut std::ffi::c_void = ptr::null_mut();
        assert_eq!(
            (rvt.QueryInterface)(reading, &IID_IGAMEINPUT_READING_V1, &mut rd_v1),
            S_OK
        );
        let mut bat = GameInputBatteryState::default();
        (dvt.GetBatteryState)(agg, &mut bat);
        let hap = GameInputHapticFeedbackParams {
            waveform_index: 1,
            duration: 1000,
            intensity: 0.75,
            play_count: 1,
            repeat_delay: 0,
        };
        let _ = (dvt.SetHapticMotorState)(agg, 0, &hap);

        let mut mapper: *mut IGameInputMapperObj = ptr::null_mut();
        let _ = GameInputDeviceCreateMapper(agg, &mut mapper);
        if !mapper.is_null() {
            let mvt = &*(*mapper).vtbl;
            let mut bm = GameInputButtonMapping::default();
            let _ = (mvt.GetGamepadButtonMappingInfo)(mapper, GAMEINPUT_GAMEPAD_A, &mut bm);
            (mvt.Release)(mapper);
        }

        let v31_vt = &**(v31 as *mut *const IGameInputV2Vtbl);
        let v4_vt = &**(v4 as *mut *const IGameInputV2Vtbl);
        (rvt.Release)(rd_v1 as *mut IGameInputReadingObj);
        (rvt.Release)(reading);
        (dvt.Release)(dev_v1 as *mut IGameInputDeviceObj);
        (dvt.Release)(agg);
        (v4_vt.v1.Release)(v4 as *mut IGameInputObj);
        (v31_vt.v1.Release)(v31 as *mut IGameInputObj);
        (vt.Release)(gi);
    }
}

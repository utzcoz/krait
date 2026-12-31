// SPDX-License-Identifier: GPL-3.0-only
use std::ffi::{c_char, c_void, CStr, CString};
use std::ptr;
use std::sync::atomic::{AtomicI32, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use krait_gamingservices::*;

static TCUI_CALLBACKS: AtomicI32 = AtomicI32::new(0);

unsafe extern "win64" fn tcui_cb(result: i32, _ctx: *mut c_void) {
    assert_eq!(result, S_OK);
    TCUI_CALLBACKS.fetch_add(1, Ordering::Relaxed);
}

fn utf16_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn read_cstr(buf: &[c_char]) -> String {
    unsafe { CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned() }
}

#[test]
fn test_gaming_services_proxy_and_net() {
    unsafe {
        let mut proxy: *mut c_void = ptr::null_mut();
        assert_eq!(GetGamingServicesProxy(ptr::null_mut()), E_POINTER);
        assert_eq!(GetGamingServicesProxy(&mut proxy), S_OK);
        assert!(!proxy.is_null());

        let obj = proxy as *mut ComInspectableObj;
        let vt = &*(*obj).vtbl;
        let mut qi: *mut c_void = ptr::null_mut();
        assert_eq!(
            (vt.QueryInterface)(obj, &IID_IGAMING_SERVICES_PROXY, &mut qi),
            S_OK
        );
        assert_eq!((vt.Release)(obj), 1);
        assert_eq!((vt.Release)(obj), 0);

        assert_eq!(GSProxyInitialize(), S_OK);
        let mut licensed = 0u8;
        assert_eq!(GSProxyCheckLicense(ptr::null(), &mut licensed), S_OK);
        assert_eq!(licensed, 1);
        let mut owned = 0u8;
        assert_eq!(GSProxyQueryEntitlement(ptr::null(), &mut owned), S_OK);
        assert_eq!(owned, 1);
        let mut inst_state = 0u32;
        assert_eq!(
            GSProxyGetInstallationState(ptr::null(), &mut inst_state),
            S_OK
        );
        assert_eq!(inst_state, 2);
        let mut tok_buf = [0 as c_char; 64];
        assert_eq!(GSProxyGetUserToken(tok_buf.as_mut_ptr(), 64), S_OK);
        assert!(!read_cstr(&tok_buf).is_empty());

        unsafe extern "win64" fn pkg_cb(_ctx: *mut c_void, _pkg: *const c_char, _kind: u32) {}
        let mut reg_tok = 0u64;
        assert_eq!(
            GSProxyRegisterPackageChangeCallback(ptr::null_mut(), Some(pkg_cb), &mut reg_tok),
            S_OK
        );
        assert_eq!(GSProxyUnregisterPackageChangeCallback(reg_tok), S_OK);
        assert_eq!(
            GSProxyUnregisterPackageChangeCallback(reg_tok),
            E_INVALIDARG
        );
        assert_eq!(GSProxyUninitialize(), S_OK);

        assert_eq!(GamingServicesInitialize(), S_OK);
        let (mut maj, mut min, mut bld) = (0, 0, 0);
        assert_eq!(GamingServicesGetVersion(&mut maj, &mut min, &mut bld), S_OK);
        assert!(maj >= 1);
        let mut svc_status = 0u32;
        assert_eq!(GamingServicesGetServiceStatus(&mut svc_status), S_OK);
        assert_eq!(svc_status, 4);
        assert_eq!(GamingServicesIsRunning(), 1);
        let mut sb = [0 as c_char; 32];
        assert_eq!(GamingServicesGetSandboxId(sb.as_mut_ptr(), 32), S_OK);
        assert_eq!(read_cstr(&sb), "RETAIL");
        assert_eq!(GamingServicesGetDeviceId(sb.as_mut_ptr(), 32), S_OK);
        assert!(!read_cstr(&sb).is_empty());
        assert_eq!(GamingServicesUninitialize(), S_OK);

        assert_eq!(GamingServicesNetInitialize(), S_OK);
        let mut conn = 0u32;
        assert_eq!(GamingServicesNetGetConnectionState(&mut conn), S_OK);
        assert_eq!(conn, 1);
        let mut sock = 0u64;
        assert_eq!(GamingServicesNetCreateSocket(&mut sock), S_OK);
        assert_eq!(GamingServicesNetCloseSocket(sock), S_OK);
        assert_eq!(GamingServicesNetCloseSocket(sock), E_INVALIDARG);
        assert_eq!(GamingServicesNetUninitialize(), S_OK);
    }
}

#[test]
fn test_tcui_all_20_exports() {
    TCUI_CALLBACKS.store(0, Ordering::Relaxed);
    unsafe {
        let mut has_priv = 0u8;
        assert_eq!(
            CheckGamingPrivilegeSilently(252, ptr::null(), ptr::null(), &mut has_priv),
            S_OK
        );
        assert_eq!(has_priv, 1);
        has_priv = 0;
        assert_eq!(
            CheckGamingPrivilegeWithUI(252, ptr::null(), ptr::null(), ptr::null(), &mut has_priv),
            S_OK
        );
        assert_eq!(has_priv, 1);
        assert_eq!(
            CheckGamingPrivilegeSilently(252, ptr::null(), ptr::null(), ptr::null_mut()),
            E_POINTER
        );

        assert_eq!(
            ShowGameInviteUI(
                ptr::null(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                Some(tcui_cb),
                ptr::null_mut()
            ),
            S_OK
        );
        assert_eq!(
            ShowProfileCardUI(ptr::null(), Some(tcui_cb), ptr::null_mut()),
            S_OK
        );
        assert_eq!(
            ShowChangeFriendRelationshipUI(ptr::null(), Some(tcui_cb), ptr::null_mut()),
            S_OK
        );
        assert_eq!(
            ShowTitleAchievementsUI(0, Some(tcui_cb), ptr::null_mut()),
            S_OK
        );
        assert_eq!(
            ShowPlayerPickerUI(
                ptr::null(),
                ptr::null(),
                0,
                1,
                1,
                Some(tcui_cb),
                ptr::null_mut()
            ),
            S_OK
        );
        assert_eq!(ShowGamerCardUI(1234, Some(tcui_cb), ptr::null_mut()), S_OK);
        assert_eq!(
            ShowMessageDialogUI(
                ptr::null(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                Some(tcui_cb),
                ptr::null_mut()
            ),
            S_OK
        );
        assert_eq!(
            ShowStoreProductUI(ptr::null(), Some(tcui_cb), ptr::null_mut()),
            S_OK
        );
        assert_eq!(ShowAccountPickerUI(Some(tcui_cb), ptr::null_mut()), S_OK);
        assert_eq!(
            ShowGameInviteUIForUser(
                ptr::null_mut(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                Some(tcui_cb),
                ptr::null_mut()
            ),
            S_OK
        );
        assert_eq!(
            ShowProfileCardUIForUser(ptr::null_mut(), ptr::null(), Some(tcui_cb), ptr::null_mut()),
            S_OK
        );
        assert_eq!(
            ShowTitleAchievementsUIForUser(ptr::null_mut(), 0, Some(tcui_cb), ptr::null_mut()),
            S_OK
        );
        assert_eq!(
            ShowPlayerPickerUIForUser(
                ptr::null_mut(),
                ptr::null(),
                1,
                1,
                Some(tcui_cb),
                ptr::null_mut()
            ),
            S_OK
        );
        assert_eq!(
            ShowCustomizeUserProfileUI(Some(tcui_cb), ptr::null_mut()),
            S_OK
        );
        assert_eq!(ShowFindFriendsUI(Some(tcui_cb), ptr::null_mut()), S_OK);
        assert_eq!(ShowGameInfoUI(Some(tcui_cb), ptr::null_mut()), S_OK);
        assert_eq!(ShowUserSettingsUI(Some(tcui_cb), ptr::null_mut()), S_OK);
        assert_eq!(
            ShowVirtualKeyboardUI(
                ptr::null(),
                ptr::null(),
                ptr::null(),
                Some(tcui_cb),
                ptr::null_mut()
            ),
            S_OK
        );
        assert_eq!(TCUI_CALLBACKS.load(Ordering::Relaxed), 18);
    }
}

#[test]
fn test_platform_and_winrt_factories() {
    unsafe {
        assert_eq!(XGamePlatformInitialize(), S_OK);
        let mut dtype = 0u32;
        assert_eq!(XGamePlatformGetDeviceType(&mut dtype), S_OK);
        assert_eq!(dtype, krait_abi::KRAIT_CONSOLE_DEVICE_SERIES_X);
        let (mut ma, mut mi, mut b, mut r) = (0, 0, 0, 0);
        assert_eq!(
            XGamePlatformGetSystemVersion(&mut ma, &mut mi, &mut b, &mut r),
            S_OK
        );
        assert_eq!(ma, 10);
        assert_eq!(XGamePlatformIsGamingServicesAvailable(), 1);
        let mut ps = 0u32;
        assert_eq!(XGamePlatformGetPowerState(&mut ps), S_OK);
        assert_eq!(ps, 1);
        let mut buf = [0 as c_char; 64];
        assert_eq!(XGamePlatformGetDeviceId(buf.as_mut_ptr(), 64), S_OK);
        assert_eq!(XGamePlatformGetSandboxId(buf.as_mut_ptr(), 64), S_OK);
        let mut tid = 0u32;
        assert_eq!(XGamePlatformGetTitleId(&mut tid), S_OK);

        unsafe extern "win64" fn plat_cb(_ctx: *mut c_void) {}
        let (mut t1, mut t2) = (0u64, 0u64);
        assert_eq!(
            XGamePlatformRegisterSuspendHandler(ptr::null_mut(), Some(plat_cb), &mut t1),
            S_OK
        );
        assert_eq!(
            XGamePlatformRegisterConstrainedHandler(ptr::null_mut(), Some(plat_cb), &mut t2),
            S_OK
        );
        assert_eq!(XGamePlatformUnregisterSuspendHandler(t1), S_OK);
        assert_eq!(XGamePlatformUnregisterConstrainedHandler(t2), S_OK);
        assert_eq!(XGamePlatformUninitialize(), S_OK);

        let cls = utf16_null("Windows.Gaming.XboxLive.Storage.GameSaveProvider");
        let mut fac: *mut c_void = ptr::null_mut();
        assert_eq!(KraitGsDllGetActivationFactory(cls.as_ptr(), &mut fac), S_OK);
        assert!(!fac.is_null());
        let fobj = fac as *mut ComInspectableObj;
        let fvt = &*(*fobj).vtbl;
        let mut inst: *mut c_void = ptr::null_mut();
        assert_eq!((fvt.ActivateInstance)(fobj, &mut inst), S_OK);
        assert!(!inst.is_null());
        let iobj = inst as *mut ComInspectableObj;
        assert!(std::ptr::eq((*iobj).vtbl, (*fobj).vtbl));
        assert_eq!((fvt.Release)(iobj), 0);
        assert_eq!((fvt.Release)(fobj), 0);

        let bad_cls = utf16_null("Unknown.Vendor.Class");
        assert_eq!(
            KraitGsDllGetActivationFactory(bad_cls.as_ptr(), &mut fac),
            CLASS_E_CLASSNOTAVAILABLE
        );
        // Inspectable objects must reject IID_ICLASS_FACTORY to prevent vtable confusion.
        let mut cf_bad: *mut c_void = ptr::dangling_mut();
        assert_eq!(KraitGsDllGetActivationFactory(cls.as_ptr(), &mut fac), S_OK);
        let i_chk = fac as *mut ComInspectableObj;
        assert_eq!(
            ((*(*i_chk).vtbl).QueryInterface)(i_chk, &IID_ICLASS_FACTORY, &mut cf_bad),
            E_NOINTERFACE
        );
        assert!(cf_bad.is_null());
        assert_eq!(((*(*i_chk).vtbl).Release)(i_chk), 0);

        // DllGetClassObject with IID_ICLASS_FACTORY must return a real ComClassFactoryObj.
        assert_eq!(
            KraitGsDllGetClassObject(ptr::null(), &IID_ICLASS_FACTORY, &mut fac),
            S_OK
        );
        let cf_obj = fac as *mut ComClassFactoryObj;
        let cf_vt = &*(*cf_obj).vtbl;
        assert_eq!((cf_vt.LockServer)(cf_obj, 1), S_OK);
        let mut created: *mut c_void = ptr::null_mut();
        assert_eq!(
            (cf_vt.CreateInstance)(cf_obj, ptr::null_mut(), &IID_IUNKNOWN, &mut created),
            S_OK
        );
        assert!(!created.is_null());
        let cr_obj = created as *mut ComInspectableObj;
        assert_eq!(((*(*cr_obj).vtbl).Release)(cr_obj), 0);
        assert_eq!((cf_vt.Release)(cf_obj), 0);

        assert_eq!(
            KraitGsDllGetClassObject(ptr::null(), &IID_IUNKNOWN, &mut fac),
            S_OK
        );
        let cobj = fac as *mut ComClassFactoryObj;
        assert_eq!(((*(*cobj).vtbl).Release)(cobj), 0);
        assert_eq!(KraitGsDllCanUnloadNow(), S_FALSE);
    }
}

#[test]
fn test_uwp_storage_round_trip_inproc_era_and_gamebar() {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let save_root = std::env::temp_dir().join(format!("krait_gs_save_{stamp}"));
    std::env::set_var("KRAIT_SAVE_DIR", &save_root);
    unsafe {
        let scid = CString::new("scid-test").unwrap();
        let cname = CString::new("slot1").unwrap();
        let bname = CString::new("save.bin").unwrap();
        let mut prov = ptr::null_mut();
        let mut cont = ptr::null_mut();
        assert_eq!(XblStorageCreateProvider(scid.as_ptr(), &mut prov), S_OK);
        assert_eq!(
            XblStorageGetContainer(prov, cname.as_ptr(), &mut cont),
            S_OK
        );
        let payload = b"krait-save-payload";
        assert_eq!(
            XblStorageWriteBlob(cont, bname.as_ptr(), payload.as_ptr(), payload.len() as u32),
            S_OK
        );
        let mut out = [0u8; 64];
        let mut read_len = 0u32;
        assert_eq!(
            XblStorageReadBlob(
                cont,
                bname.as_ptr(),
                out.as_mut_ptr(),
                out.len() as u32,
                &mut read_len
            ),
            S_OK
        );
        assert_eq!(&out[..read_len as usize], payload);
        let mut quota = 0i64;
        assert_eq!(XblStorageGetRemainingQuota(prov, &mut quota), S_OK);
        assert!(quota > 0);
        assert_eq!(XblStorageDeleteBlob(cont, bname.as_ptr()), S_OK);
        assert_eq!(XblStorageDeleteBlob(cont, bname.as_ptr()), E_NOT_FOUND);
        assert_eq!(XblStorageCloseProvider(prov), S_OK);

        assert_eq!(XblInProcInitialize(), S_OK);
        let mut xuid = 0u64;
        assert_eq!(XblInProcSignInSilently(&mut xuid), S_OK);
        assert_ne!(xuid, 0);
        let mut sbuf = [0 as c_char; 64];
        assert_eq!(XblInProcGetGamertag(sbuf.as_mut_ptr(), 64), S_OK);
        assert_eq!(read_cstr(&sbuf), "KraitPlayer");
        assert_eq!(XblInProcUnlockAchievement(7, 100), S_OK);
        let mut pct = 0u32;
        assert_eq!(XblInProcGetAchievementProgress(7, &mut pct), S_OK);
        assert_eq!(pct, 100);
        let stat_name = CString::new("score").unwrap();
        assert_eq!(XblInProcWriteStat(stat_name.as_ptr(), 42.5), S_OK);
        let mut val = 0.0;
        assert_eq!(XblInProcGetStat(stat_name.as_ptr(), &mut val), S_OK);
        assert_eq!(val, 42.5);
        assert_eq!(XblInProcCleanup(), S_OK);

        assert_eq!(EraAdapterInitialize(), S_OK);
        let mut licensed = 0u8;
        assert_eq!(EraAdapterQueryLicense(&mut licensed), S_OK);
        assert_eq!(licensed, 1);
        let (mut gpu, mut sys) = (0u64, 0u64);
        assert_eq!(EraAdapterGetMemoryBudget(&mut gpu, &mut sys), S_OK);
        assert!(gpu > 0 && sys > 0);
        assert_eq!(EraAdapterUninitialize(), S_OK);

        assert_eq!(XboxGameBarIsEnabled(), 0);
        assert_eq!(XboxGameBarSetVisible(1), S_OK);
        assert_eq!(XboxGameBarIsVisible(), 1);
        let mut w = 0u64;
        assert_eq!(XboxGameBarCreateWidget(&mut w), S_OK);
        assert_eq!(XboxGameBarPinWidget(w, 1), S_OK);
        assert_eq!(XboxGameBarUnpinWidget(w), S_OK);
        assert_eq!(XboxGameBarDestroyWidget(w), S_OK);
    }
    std::env::remove_var("KRAIT_SAVE_DIR");
    let _ = std::fs::remove_dir_all(&save_root);
}

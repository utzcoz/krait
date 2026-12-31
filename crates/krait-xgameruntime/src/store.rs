// SPDX-License-Identifier: GPL-3.0-only
#![allow(non_snake_case, clippy::missing_safety_doc)]

use crate::{
    alloc_token, complete_async, copy_cstr_out, count_local_dlc, lock_or_recover, runtime_state,
    KraitAsyncBlock, KraitStoreContextHandle, KraitStoreLicense,
};
use krait_abi::{KRAIT_STATUS_INVALID_PARAMETER, KRAIT_STATUS_SUCCESS};
use std::ffi::{c_char, c_void};
use std::ptr;

const DEFAULT_PKG_ID: &str = "Krait.LocalPackage_1.0.0.0_x64__krait";
const LICENSE_MAGIC: usize = 0x4C49_4331;

struct ProductsQueryObj {
    _has_more: bool,
}

fn new_query_handle() -> *mut c_void {
    Box::into_raw(Box::new(ProductsQueryObj { _has_more: false })).cast()
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreCloseContextHandle(context: KraitStoreContextHandle) {
    crate::XStoreCloseContext(context);
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreQueryAddOnLicensesAsync(
    context: KraitStoreContextHandle,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if context.is_null() || async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let gdir = lock_or_recover(runtime_state()).game_dir.clone();
    let count = count_local_dlc(gdir.as_deref());
    complete_async(
        async_blk,
        KRAIT_STATUS_SUCCESS,
        Box::into_raw(Box::new(count)).cast(),
    );
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreQueryAddOnLicensesResultCount(
    async_blk: *mut KraitAsyncBlock,
    out_count: *mut u32,
) -> i32 {
    if async_blk.is_null() || out_count.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_count = if (*async_blk).result_ptr.is_null() {
        0
    } else {
        *(*async_blk).result_ptr.cast::<u32>()
    };
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreQueryAddOnLicensesResult(
    async_blk: *mut KraitAsyncBlock,
    count: u32,
    licenses: *mut KraitStoreLicense,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    let stored = if (*async_blk).result_ptr.is_null() {
        0u32
    } else {
        let b = Box::from_raw((*async_blk).result_ptr.cast::<u32>());
        (*async_blk).result_ptr = ptr::null_mut();
        *b
    };
    if !licenses.is_null() && count > 0 {
        let n = count.min(stored) as usize;
        for i in 0..n {
            *licenses.add(i) = KraitStoreLicense {
                is_active: 1,
                is_trial: 0,
                dlc_count: 0,
                reserved: 0,
            };
        }
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreAcquireLicenseForPackageAsync(
    context: KraitStoreContextHandle,
    _pkg_id: *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if context.is_null() || async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    complete_async(
        async_blk,
        KRAIT_STATUS_SUCCESS,
        LICENSE_MAGIC as *mut c_void,
    );
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreAcquireLicenseForPackageResult(
    async_blk: *mut KraitAsyncBlock,
    out_license: *mut *mut c_void,
) -> i32 {
    if async_blk.is_null() || out_license.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_license = LICENSE_MAGIC as *mut c_void;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreIsLicenseValid(license_handle: *mut c_void) -> u8 {
    u8::from(!license_handle.is_null())
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreCloseLicenseHandle(_license_handle: *mut c_void) {}

#[no_mangle]
pub unsafe extern "win64" fn XStoreAcquireLicenseForDurablesAsync(
    context: KraitStoreContextHandle,
    _store_id: *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    XStoreAcquireLicenseForPackageAsync(context, ptr::null(), async_blk)
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreAcquireLicenseForDurablesResult(
    async_blk: *mut KraitAsyncBlock,
    out_license: *mut *mut c_void,
) -> i32 {
    XStoreAcquireLicenseForPackageResult(async_blk, out_license)
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreCanAcquireLicenseForPackageAsync(
    context: KraitStoreContextHandle,
    _pkg_id: *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if context.is_null() || async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    complete_async(async_blk, KRAIT_STATUS_SUCCESS, ptr::null_mut());
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreCanAcquireLicenseForPackageResult(
    _async_blk: *mut KraitAsyncBlock,
    out_status: *mut u32,
) -> i32 {
    if out_status.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_status = 1; // Licensable
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreCanAcquireLicenseForStoreIdAsync(
    context: KraitStoreContextHandle,
    _store_id: *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    XStoreCanAcquireLicenseForPackageAsync(context, ptr::null(), async_blk)
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreCanAcquireLicenseForStoreIdResult(
    async_blk: *mut KraitAsyncBlock,
    out_status: *mut u32,
) -> i32 {
    XStoreCanAcquireLicenseForPackageResult(async_blk, out_status)
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreCloseProductsQueryHandle(query_handle: *mut c_void) {
    if !query_handle.is_null() {
        drop(Box::from_raw(query_handle.cast::<ProductsQueryObj>()));
    }
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreEnumerateProductsQuery(
    query_handle: *mut c_void,
    _ctx: *mut c_void,
    _cb: *mut c_void,
) -> i32 {
    if query_handle.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreProductsQueryHasMorePages(_query_handle: *mut c_void) -> u8 {
    0
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreProductsQueryNextPageAsync(
    query_handle: *mut c_void,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if query_handle.is_null() || async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    complete_async(async_blk, KRAIT_STATUS_SUCCESS, new_query_handle());
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreProductsQueryNextPageResult(
    async_blk: *mut KraitAsyncBlock,
    out_query: *mut *mut c_void,
) -> i32 {
    if async_blk.is_null() || out_query.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_query = if (*async_blk).result_ptr.is_null() {
        new_query_handle()
    } else {
        let q = (*async_blk).result_ptr;
        (*async_blk).result_ptr = ptr::null_mut();
        q
    };
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreQueryAssociatedProductsAsync(
    context: KraitStoreContextHandle,
    _product_kinds: u32,
    _max_items: u8,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if context.is_null() || async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    complete_async(async_blk, KRAIT_STATUS_SUCCESS, new_query_handle());
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreQueryAssociatedProductsResult(
    async_blk: *mut KraitAsyncBlock,
    out_query: *mut *mut c_void,
) -> i32 {
    XStoreProductsQueryNextPageResult(async_blk, out_query)
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreQueryEntitledProductsAsync(
    context: KraitStoreContextHandle,
    product_kinds: u32,
    max_items: u8,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    XStoreQueryAssociatedProductsAsync(context, product_kinds, max_items, async_blk)
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreQueryEntitledProductsResult(
    async_blk: *mut KraitAsyncBlock,
    out_query: *mut *mut c_void,
) -> i32 {
    XStoreProductsQueryNextPageResult(async_blk, out_query)
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreQueryProductForCurrentGameAsync(
    context: KraitStoreContextHandle,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    XStoreQueryAssociatedProductsAsync(context, 0, 1, async_blk)
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreQueryProductForCurrentGameResult(
    async_blk: *mut KraitAsyncBlock,
    out_query: *mut *mut c_void,
) -> i32 {
    XStoreProductsQueryNextPageResult(async_blk, out_query)
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreQueryProductForPackageAsync(
    context: KraitStoreContextHandle,
    product_kinds: u32,
    _pkg_id: *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    XStoreQueryAssociatedProductsAsync(context, product_kinds, 1, async_blk)
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreQueryProductForPackageResult(
    async_blk: *mut KraitAsyncBlock,
    out_query: *mut *mut c_void,
) -> i32 {
    XStoreProductsQueryNextPageResult(async_blk, out_query)
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreQueryProductsAsync(
    context: KraitStoreContextHandle,
    product_kinds: u32,
    _store_ids_count: u32,
    _store_ids: *const *const c_char,
    _action_filters_count: u32,
    _action_filters: *const *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    XStoreQueryAssociatedProductsAsync(context, product_kinds, 16, async_blk)
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreQueryProductsResult(
    async_blk: *mut KraitAsyncBlock,
    out_query: *mut *mut c_void,
) -> i32 {
    XStoreProductsQueryNextPageResult(async_blk, out_query)
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreQueryConsumableBalanceRemainingAsync(
    context: KraitStoreContextHandle,
    _store_id: *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if context.is_null() || async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    complete_async(async_blk, KRAIT_STATUS_SUCCESS, ptr::null_mut());
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreQueryConsumableBalanceRemainingResult(
    _async_blk: *mut KraitAsyncBlock,
    out_balance: *mut u32,
) -> i32 {
    if !out_balance.is_null() {
        *out_balance = 0;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreReportConsumableFulfillmentAsync(
    context: KraitStoreContextHandle,
    _store_id: *const c_char,
    _quantity: u32,
    _tracking_id: *const c_void,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if context.is_null() || async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    complete_async(async_blk, KRAIT_STATUS_SUCCESS, ptr::null_mut());
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreReportConsumableFulfillmentResult(
    _async_blk: *mut KraitAsyncBlock,
    out_remaining: *mut u32,
) -> i32 {
    if !out_remaining.is_null() {
        *out_remaining = 0;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreDownloadAndInstallPackageUpdatesAsync(
    _context: KraitStoreContextHandle,
    _count: u32,
    _pkg_ids: *const *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    complete_async(async_blk, KRAIT_STATUS_SUCCESS, ptr::null_mut());
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreDownloadAndInstallPackageUpdatesResult(
    _async_blk: *mut KraitAsyncBlock,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreDownloadAndInstallPackagesAsync(
    _context: KraitStoreContextHandle,
    _count: u32,
    _store_ids: *const *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    complete_async(async_blk, KRAIT_STATUS_SUCCESS, ptr::null_mut());
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreDownloadAndInstallPackagesResultCount(
    _async_blk: *mut KraitAsyncBlock,
    out_count: *mut u32,
) -> i32 {
    if !out_count.is_null() {
        *out_count = 0;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreDownloadAndInstallPackagesResult(
    _async_blk: *mut KraitAsyncBlock,
    _count: u32,
    _pkg_ids: *mut [c_char; 32],
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreDownloadPackageUpdatesAsync(
    _context: KraitStoreContextHandle,
    _count: u32,
    _pkg_ids: *const *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    complete_async(async_blk, KRAIT_STATUS_SUCCESS, ptr::null_mut());
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreDownloadPackageUpdatesResult(
    _async_blk: *mut KraitAsyncBlock,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreQueryGameAndDlcPackageUpdatesAsync(
    _context: KraitStoreContextHandle,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    complete_async(async_blk, KRAIT_STATUS_SUCCESS, ptr::null_mut());
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreQueryGameAndDlcPackageUpdatesResultCount(
    _async_blk: *mut KraitAsyncBlock,
    out_count: *mut u32,
) -> i32 {
    if !out_count.is_null() {
        *out_count = 0;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreQueryGameAndDlcPackageUpdatesResult(
    _async_blk: *mut KraitAsyncBlock,
    _count: u32,
    _updates: *mut c_void,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreGetUserCollectionsIdAsync(
    _context: KraitStoreContextHandle,
    _service_ticket: *const c_char,
    _publisher_user_id: *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    complete_async(async_blk, KRAIT_STATUS_SUCCESS, ptr::null_mut());
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreGetUserCollectionsIdResultSize(
    _async_blk: *mut KraitAsyncBlock,
    out_size: *mut usize,
) -> i32 {
    if out_size.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_size = "offline-col-id".len() + 1;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreGetUserCollectionsIdResult(
    _async_blk: *mut KraitAsyncBlock,
    size: usize,
    value: *mut c_char,
) -> i32 {
    copy_cstr_out(value, size, "offline-col-id", ptr::null_mut())
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreGetUserPurchaseIdAsync(
    _context: KraitStoreContextHandle,
    _service_ticket: *const c_char,
    _publisher_user_id: *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    complete_async(async_blk, KRAIT_STATUS_SUCCESS, ptr::null_mut());
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreGetUserPurchaseIdResultSize(
    _async_blk: *mut KraitAsyncBlock,
    out_size: *mut usize,
) -> i32 {
    if out_size.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_size = "offline-pur-id".len() + 1;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreGetUserPurchaseIdResult(
    _async_blk: *mut KraitAsyncBlock,
    size: usize,
    value: *mut c_char,
) -> i32 {
    copy_cstr_out(value, size, "offline-pur-id", ptr::null_mut())
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreIsAvailabilityPurchasable(_availability: *const c_void) -> u8 {
    0
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreQueryLicenseTokenAsync(
    _context: KraitStoreContextHandle,
    _count: u32,
    _product_ids: *const *const c_char,
    _custom_dev_string: *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    complete_async(async_blk, KRAIT_STATUS_SUCCESS, ptr::null_mut());
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreQueryLicenseTokenResultSize(
    _async_blk: *mut KraitAsyncBlock,
    out_size: *mut usize,
) -> i32 {
    if out_size.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_size = "offline-lic-tok".len() + 1;
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreQueryLicenseTokenResult(
    _async_blk: *mut KraitAsyncBlock,
    size: usize,
    value: *mut c_char,
) -> i32 {
    copy_cstr_out(value, size, "offline-lic-tok", ptr::null_mut())
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreQueryPackageIdentifier(
    _store_id: *const c_char,
    size: usize,
    pkg_id: *mut c_char,
) -> i32 {
    copy_cstr_out(pkg_id, size, DEFAULT_PKG_ID, ptr::null_mut())
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreRegisterGameLicenseChanged(
    _context: KraitStoreContextHandle,
    _queue: *mut c_void,
    _cb_ctx: *mut c_void,
    _cb: *mut c_void,
    out_token: *mut u64,
) -> i32 {
    if out_token.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_token = alloc_token();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreUnregisterGameLicenseChanged(
    _context: KraitStoreContextHandle,
    token: u64,
    _wait: u8,
) -> u8 {
    u8::from(token != 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreRegisterPackageLicenseLost(
    _license_handle: *mut c_void,
    _queue: *mut c_void,
    _cb_ctx: *mut c_void,
    _cb: *mut c_void,
    out_token: *mut u64,
) -> i32 {
    if out_token.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_token = alloc_token();
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreUnregisterPackageLicenseLost(
    _license_handle: *mut c_void,
    token: u64,
    _wait: u8,
) -> u8 {
    u8::from(token != 0)
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreShowAssociatedProductsUIAsync(
    _context: KraitStoreContextHandle,
    _store_id: *const c_char,
    _product_kinds: u32,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    complete_async(async_blk, KRAIT_STATUS_SUCCESS, ptr::null_mut());
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreShowAssociatedProductsUIResult(
    _async_blk: *mut KraitAsyncBlock,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreShowProductPageUIAsync(
    _context: KraitStoreContextHandle,
    _store_id: *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    complete_async(async_blk, KRAIT_STATUS_SUCCESS, ptr::null_mut());
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreShowProductPageUIResult(
    _async_blk: *mut KraitAsyncBlock,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreShowPurchaseUIAsync(
    _context: KraitStoreContextHandle,
    _store_id: *const c_char,
    _name: *const c_char,
    _extended_json: *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    complete_async(async_blk, KRAIT_STATUS_SUCCESS, ptr::null_mut());
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreShowPurchaseUIResult(_async_blk: *mut KraitAsyncBlock) -> i32 {
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreShowGiftingUIAsync(
    context: KraitStoreContextHandle,
    _store_id: *const c_char,
    _name: *const c_char,
    _extended_json: *const c_char,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if context.is_null() || async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    complete_async(async_blk, KRAIT_STATUS_SUCCESS, ptr::null_mut());
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreShowGiftingUIResult(async_blk: *mut KraitAsyncBlock) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    (*async_blk).status
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreShowRateAndReviewUIAsync(
    _context: KraitStoreContextHandle,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    complete_async(async_blk, KRAIT_STATUS_SUCCESS, ptr::null_mut());
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreShowRateAndReviewUIResult(
    _async_blk: *mut KraitAsyncBlock,
    out_updated: *mut u8,
) -> i32 {
    if !out_updated.is_null() {
        *out_updated = 0;
    }
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreShowRedeemTokenUIAsync(
    _context: KraitStoreContextHandle,
    _token: *const c_char,
    _count: u32,
    _allowed_store_ids: *const *const c_char,
    _disallow_csv: u8,
    async_blk: *mut KraitAsyncBlock,
) -> i32 {
    if async_blk.is_null() {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    complete_async(async_blk, KRAIT_STATUS_SUCCESS, ptr::null_mut());
    KRAIT_STATUS_SUCCESS
}

#[no_mangle]
pub unsafe extern "win64" fn XStoreShowRedeemTokenUIResult(
    _async_blk: *mut KraitAsyncBlock,
) -> i32 {
    KRAIT_STATUS_SUCCESS
}

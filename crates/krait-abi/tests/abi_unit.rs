// SPDX-License-Identifier: GPL-3.0-only
use core::mem::{align_of, offset_of, size_of};
use krait_abi::{
    KraitUmaQueryParams, KraitUmaRangeParams, KraitUmaRegisterParams,
    KRAIT_CONSOLE_DEVICE_SERIES_S, KRAIT_CONSOLE_DEVICE_SERIES_X, KRAIT_IMAGE_SUBSYSTEM_XBOX,
    KRAIT_KX_INIT, KRAIT_KX_UFFD_ENABLE, KRAIT_KX_UMA_PRE_KERNEL_IO, KRAIT_KX_UMA_PROTECT,
    KRAIT_KX_UMA_QUERY, KRAIT_KX_UMA_REGISTER, KRAIT_KX_UMA_UNREGISTER, KRAIT_MEM_COMMIT,
    KRAIT_MEM_GRAPHICS, KRAIT_MEM_LARGE_PAGES, KRAIT_MEM_RELEASE, KRAIT_MEM_RESERVE,
    KRAIT_PAGE_EXECUTE_READ, KRAIT_PAGE_EXECUTE_READWRITE, KRAIT_PAGE_GPU_COHERENT,
    KRAIT_PAGE_GPU_READONLY, KRAIT_PAGE_NOACCESS, KRAIT_PAGE_READONLY, KRAIT_PAGE_READWRITE,
    KRAIT_PAGE_WRITECOMBINE, KRAIT_STATUS_ABI_MISMATCH, KRAIT_STATUS_INVALID_PARAMETER,
    KRAIT_STATUS_NOT_FOUND, KRAIT_STATUS_NOT_SUPPORTED, KRAIT_STATUS_NO_MEMORY,
    KRAIT_STATUS_SUCCESS, KRAIT_UMA_GPU_COHERENT, KRAIT_UMA_GPU_OPTIMAL, KRAIT_UMA_GPU_READONLY,
    KRAIT_UMA_MEM_GRAPHICS, KRAIT_UMA_NONE, KRAIT_UMA_PAGE_2M, KRAIT_UMA_PAGE_64K,
    KRAIT_UMA_WRITE_COMBINE, KRAIT_UNIX_ABI_VERSION,
};

#[test]
fn abi_struct_sizes_alignments_and_offsets() {
    assert_eq!(size_of::<KraitUmaRegisterParams>(), 40);
    assert_eq!(align_of::<KraitUmaRegisterParams>(), 8);
    assert_eq!(offset_of!(KraitUmaRegisterParams, abi_version), 0);
    assert_eq!(offset_of!(KraitUmaRegisterParams, flags), 4);
    assert_eq!(offset_of!(KraitUmaRegisterParams, base_va), 8);
    assert_eq!(offset_of!(KraitUmaRegisterParams, size), 16);
    assert_eq!(offset_of!(KraitUmaRegisterParams, page_size_bytes), 24);
    assert_eq!(offset_of!(KraitUmaRegisterParams, win_protect), 28);
    assert_eq!(offset_of!(KraitUmaRegisterParams, out_status), 32);
    assert_eq!(offset_of!(KraitUmaRegisterParams, reserved), 36);

    assert_eq!(size_of::<KraitUmaQueryParams>(), 48);
    assert_eq!(align_of::<KraitUmaQueryParams>(), 8);
    assert_eq!(offset_of!(KraitUmaQueryParams, abi_version), 0);
    assert_eq!(offset_of!(KraitUmaQueryParams, out_found), 4);
    assert_eq!(offset_of!(KraitUmaQueryParams, query_va), 8);
    assert_eq!(offset_of!(KraitUmaQueryParams, out_base_va), 16);
    assert_eq!(offset_of!(KraitUmaQueryParams, out_size), 24);
    assert_eq!(offset_of!(KraitUmaQueryParams, out_flags), 32);
    assert_eq!(offset_of!(KraitUmaQueryParams, out_page_size_bytes), 36);
    assert_eq!(offset_of!(KraitUmaQueryParams, out_win_protect), 40);
    assert_eq!(offset_of!(KraitUmaQueryParams, out_status), 44);

    assert_eq!(size_of::<KraitUmaRangeParams>(), 32);
    assert_eq!(align_of::<KraitUmaRangeParams>(), 8);
    assert_eq!(offset_of!(KraitUmaRangeParams, abi_version), 0);
    assert_eq!(offset_of!(KraitUmaRangeParams, win_protect), 4);
    assert_eq!(offset_of!(KraitUmaRangeParams, base_va), 8);
    assert_eq!(offset_of!(KraitUmaRangeParams, size), 16);
    assert_eq!(offset_of!(KraitUmaRangeParams, out_status), 24);
    assert_eq!(offset_of!(KraitUmaRangeParams, reserved), 28);
}

#[test]
fn abi_constants_flags_and_status_codes() {
    assert_eq!(KRAIT_IMAGE_SUBSYSTEM_XBOX, 14);
    assert_eq!(KRAIT_CONSOLE_DEVICE_SERIES_X, 1);
    assert_eq!(KRAIT_CONSOLE_DEVICE_SERIES_S, 2);
    assert_eq!(KRAIT_UNIX_ABI_VERSION, 1);

    assert_eq!(KRAIT_STATUS_SUCCESS, 0);
    const {
        assert!(KRAIT_STATUS_INVALID_PARAMETER < 0);
        assert!(KRAIT_STATUS_NO_MEMORY < 0);
        assert!(KRAIT_STATUS_NOT_FOUND < 0);
        assert!(KRAIT_STATUS_NOT_SUPPORTED < 0);
        assert!(KRAIT_STATUS_ABI_MISMATCH < 0);
    }

    let mem_flags = [
        KRAIT_MEM_COMMIT,
        KRAIT_MEM_RESERVE,
        KRAIT_MEM_RELEASE,
        KRAIT_MEM_GRAPHICS,
        KRAIT_MEM_LARGE_PAGES,
    ];
    for (i, &a) in mem_flags.iter().enumerate() {
        assert_ne!(a, 0);
        for &b in &mem_flags[i + 1..] {
            assert_eq!(a & b, 0);
        }
    }

    let uma_flags = [
        KRAIT_UMA_MEM_GRAPHICS,
        KRAIT_UMA_GPU_COHERENT,
        KRAIT_UMA_GPU_READONLY,
        KRAIT_UMA_GPU_OPTIMAL,
        KRAIT_UMA_PAGE_64K,
        KRAIT_UMA_PAGE_2M,
        KRAIT_UMA_WRITE_COMBINE,
    ];
    assert_eq!(KRAIT_UMA_NONE, 0);
    for (i, &a) in uma_flags.iter().enumerate() {
        assert!(a.is_power_of_two());
        for &b in &uma_flags[i + 1..] {
            assert_eq!(a & b, 0);
        }
    }

    assert_eq!(
        [
            KRAIT_KX_INIT,
            KRAIT_KX_UMA_REGISTER,
            KRAIT_KX_UMA_UNREGISTER,
            KRAIT_KX_UMA_PROTECT,
            KRAIT_KX_UMA_QUERY,
            KRAIT_KX_UMA_PRE_KERNEL_IO,
            KRAIT_KX_UFFD_ENABLE
        ],
        [0, 1, 2, 3, 4, 5, 6]
    );

    assert_eq!(KRAIT_PAGE_NOACCESS, 0x01);
    assert_eq!(KRAIT_PAGE_READONLY, 0x02);
    assert_eq!(KRAIT_PAGE_READWRITE, 0x04);
    assert_eq!(KRAIT_PAGE_EXECUTE_READ, 0x20);
    assert_eq!(KRAIT_PAGE_EXECUTE_READWRITE, 0x40);
    assert_eq!(KRAIT_PAGE_WRITECOMBINE, 0x400);
    assert_eq!(KRAIT_PAGE_GPU_COHERENT, 0x4000);
    assert_eq!(KRAIT_PAGE_GPU_READONLY, 0x8000);
}

#[test]
fn abi_defaults_are_zeroed() {
    let r = KraitUmaRegisterParams::default();
    assert_eq!(r.abi_version, 0);
    assert_eq!(r.base_va, 0);
    let q = KraitUmaQueryParams::default();
    assert_eq!(q.out_found, 0);
    assert_eq!(q.out_status, 0);
    let rng = KraitUmaRangeParams::default();
    assert_eq!(rng.size, 0);
    assert_eq!(rng.out_status, 0);
}

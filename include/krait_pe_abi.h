// SPDX-License-Identifier: GPL-3.0-only
#ifndef KRAIT_PE_ABI_H
#define KRAIT_PE_ABI_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define KRAIT_IMAGE_SUBSYSTEM_XBOX 14u

#define KRAIT_CONSOLE_DEVICE_SERIES_X 1u
#define KRAIT_CONSOLE_DEVICE_SERIES_S 2u

#define KRAIT_STATUS_SUCCESS ((int32_t)0x00000000)
#define KRAIT_STATUS_INVALID_PARAMETER ((int32_t)0xC000000D)
#define KRAIT_STATUS_NO_MEMORY ((int32_t)0xC0000017)
#define KRAIT_STATUS_NOT_FOUND ((int32_t)0xC0000225)
#define KRAIT_STATUS_NOT_SUPPORTED ((int32_t)0xC00000BB)
#define KRAIT_STATUS_ABI_MISMATCH ((int32_t)0xC0000059)

#define KRAIT_MEM_COMMIT 0x00001000u
#define KRAIT_MEM_RESERVE 0x00002000u
#define KRAIT_MEM_RELEASE 0x00008000u
#define KRAIT_MEM_GRAPHICS 0x10000000u
#define KRAIT_MEM_LARGE_PAGES 0x20000000u

#define KRAIT_PAGE_NOACCESS 0x01u
#define KRAIT_PAGE_READONLY 0x02u
#define KRAIT_PAGE_READWRITE 0x04u
#define KRAIT_PAGE_WRITECOPY 0x08u
#define KRAIT_PAGE_EXECUTE 0x10u
#define KRAIT_PAGE_EXECUTE_READ 0x20u
#define KRAIT_PAGE_EXECUTE_READWRITE 0x40u
#define KRAIT_PAGE_EXECUTE_WRITECOPY 0x80u
#define KRAIT_PAGE_GUARD 0x100u
#define KRAIT_PAGE_WRITECOMBINE 0x00000400u
#define KRAIT_PAGE_GPU_COHERENT 0x4000u
#define KRAIT_PAGE_GPU_READONLY 0x8000u

#if defined(_MSC_VER)
#define KRAIT_MS_ABI
#define KRAIT_DLLEXPORT __declspec(dllexport)
#define KRAIT_DLLIMPORT __declspec(dllimport)
#elif defined(__x86_64__)
#define KRAIT_MS_ABI __attribute__((ms_abi))
#if defined(_WIN32)
#define KRAIT_DLLEXPORT __declspec(dllexport)
#define KRAIT_DLLIMPORT __declspec(dllimport)
#else
#define KRAIT_DLLEXPORT __attribute__((visibility("default")))
#define KRAIT_DLLIMPORT
#endif
#else
#define KRAIT_MS_ABI
#define KRAIT_DLLEXPORT __attribute__((visibility("default")))
#define KRAIT_DLLIMPORT
#endif

#ifdef __cplusplus
}
#endif

#endif /* KRAIT_PE_ABI_H */

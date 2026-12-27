// SPDX-License-Identifier: GPL-3.0-only
#include <stdint.h>

__declspec(dllimport) uint32_t XSystemGetDeviceType(void);
__declspec(dllimport) void *XMemVirtualAlloc(void *base, uint64_t size, uint32_t alloc_type, uint32_t protect);
__declspec(dllimport) int32_t XMemVirtualFree(void *base, uint64_t size, uint32_t free_type);
__declspec(dllimport) uint32_t KraitOrdinalPing(void);
__declspec(dllimport) int32_t KraitTestReport(uint64_t result);

#define MEM_COMMIT_RESERVE 0x00003000u
#define MEM_RELEASE_FLAG   0x00008000u
#define MEM_GRAPHICS_FLAG  0x10000000u
#define PAGE_READWRITE_VAL 0x00000004u

int32_t XboxEntry(void) {
    const uint32_t dev_type = XSystemGetDeviceType();
    uint64_t *buf = (uint64_t *)XMemVirtualAlloc(
        (void *)0,
        65536ULL,
        MEM_COMMIT_RESERVE | MEM_GRAPHICS_FLAG,
        PAGE_READWRITE_VAL);

    uint64_t signature = (uint64_t)dev_type;
    if (buf != (void *)0) {
        buf[0] = 0x4B52414954ULL;
        signature ^= buf[0];
        XMemVirtualFree(buf, 0ULL, MEM_RELEASE_FLAG);
    }

    signature ^= (uint64_t)KraitOrdinalPing();
    return KraitTestReport(signature);
}

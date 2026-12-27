// SPDX-License-Identifier: GPL-3.0-only
#include <stdint.h>

__declspec(dllimport) int32_t DStorageGetFactory(void **out_factory);
__declspec(dllimport) void DStorageReleaseFactory(void *factory);
__declspec(dllimport) int32_t DStorageSetStagingBufferSize(void *factory, uint32_t size_bytes);
__declspec(dllimport) int32_t DStorageCreateStatusArray(void *factory, uint32_t cap, void **out_status);
__declspec(dllimport) void DStorageReleaseStatusArray(void *status);

int32_t XboxDStorageEntry(void) {
    void *factory = 0;
    if (DStorageGetFactory(&factory) != 0 || factory == 0) {
        return 1;
    }
    if (DStorageSetStagingBufferSize(factory, 16u * 1024u * 1024u) != 0) {
        DStorageReleaseFactory(factory);
        return 2;
    }
    void *status = 0;
    if (DStorageCreateStatusArray(factory, 4u, &status) != 0 || status == 0) {
        DStorageReleaseFactory(factory);
        return 3;
    }
    DStorageReleaseStatusArray(status);
    DStorageReleaseFactory(factory);
    return 0;
}

// SPDX-License-Identifier: GPL-3.0-only
#include <stdint.h>

struct KraitD3D12XCapsPe {
    uint32_t api_version_major;
    uint32_t api_version_minor;
    uint32_t vendor_id;
    uint32_t device_id;
    char device_name[128];
    uint32_t uma_tier;
    uint32_t uma_tracker;
    uint8_t flags[12];
    uint32_t min_subgroup_size;
    uint32_t max_subgroup_size;
};

__declspec(dllimport) int32_t D3D12XboxCreateDevice(uint32_t gpu_index, uint32_t device_type, void **out_dev);
__declspec(dllimport) int32_t D3D12XGetCaps(void *dev, struct KraitD3D12XCapsPe *out_caps);
__declspec(dllimport) uint32_t D3D12XRelease(void *obj);
__declspec(dllimport) uint32_t XGSuggestSwizzleMode(uint32_t format, uint32_t bind_flags, uint32_t sample_count);

int32_t XboxD3D12XEntry(void) {
    if (XGSuggestSwizzleMode(13, 1, 1) != 25) {
        return 1;
    }
    void *dev = 0;
    if (D3D12XboxCreateDevice(0, 1, &dev) != 0 || dev == 0) {
        return 2;
    }
    struct KraitD3D12XCapsPe caps;
    for (unsigned i = 0; i < sizeof(caps); ++i) {
        ((unsigned char *)&caps)[i] = 0;
    }
    if (D3D12XGetCaps(dev, &caps) != 0 || caps.api_version_major < 1) {
        D3D12XRelease(dev);
        return 3;
    }
    D3D12XRelease(dev);
    return 0;
}

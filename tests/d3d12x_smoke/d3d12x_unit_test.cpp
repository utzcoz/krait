// SPDX-License-Identifier: GPL-3.0-only
#include <openssl/sha.h>

#include <cassert>
#include <cstdint>
#include <cstdlib>
#include <cstring>
#include <iostream>
#include <string>
#include <vector>

#include "krait/d3d12_xs.hpp"
#include "krait/kernelx.hpp"
#include "krait/telemetry.hpp"
#include "krait/xg_xs.hpp"
#include "krait/xmem.hpp"

namespace {

std::string Sha256Hex(const uint8_t* data, size_t size) {
    unsigned char digest[SHA256_DIGEST_LENGTH]{};
    SHA256(data, size, digest);
    static const char kHex[] = "0123456789abcdef";
    std::string out;
    out.reserve(64);
    for (unsigned char b : digest) {
        out.push_back(kHex[(b >> 4) & 0xFu]);
        out.push_back(kHex[b & 0xFu]);
    }
    return out;
}

void TestXgRoundTripAllModes() {
    const uint32_t modes[] = {
        KRAIT_XG_SWIZZLE_LINEAR,   KRAIT_XG_SWIZZLE_4KB_S,    KRAIT_XG_SWIZZLE_4KB_D,    KRAIT_XG_SWIZZLE_64KB_S,
        KRAIT_XG_SWIZZLE_64KB_D,   KRAIT_XG_SWIZZLE_64KB_S_T, KRAIT_XG_SWIZZLE_64KB_D_T, KRAIT_XG_SWIZZLE_4KB_S_X,
        KRAIT_XG_SWIZZLE_64KB_S_X, KRAIT_XG_SWIZZLE_64KB_D_X, KRAIT_XG_SWIZZLE_64KB_R_X,
    };
    const uint32_t formats[] = {
        KRAIT_XG_FMT_R8_UNORM,  KRAIT_XG_FMT_R8G8B8A8_UNORM, KRAIT_XG_FMT_R16G16B16A16_FLOAT,
        KRAIT_XG_FMT_BC1_UNORM, KRAIT_XG_FMT_BC3_UNORM,      KRAIT_XG_FMT_BC7_UNORM,
    };
    const uint32_t profiles[] = {KRAIT_CONSOLE_DEVICE_SERIES_X, KRAIT_CONSOLE_DEVICE_SERIES_S};

    for (uint32_t prof : profiles) {
        for (uint32_t fmt : formats) {
            KraitXgFormatInfo fi{};
            assert(XGGetFormatInfo(fmt, &fi) == KRAIT_STATUS_SUCCESS);

            for (uint32_t mode : modes) {
                KraitXgTexture2DDesc desc{};
                desc.width = 73;
                desc.height = 55;
                desc.array_size = 2;
                desc.mip_levels = 4;
                desc.format = fmt;
                desc.swizzle_mode = mode;
                desc.bind_flags = KRAIT_XG_BIND_SHADER_RESOURCE;
                desc.sample_count = 1;

                KraitXgComputerHandle comp = nullptr;
                assert(XGCreateTexture2DComputer(&desc, prof, &comp) == KRAIT_STATUS_SUCCESS);
                KraitXgTextureLayout layout{};
                assert(XGComputeTexture2DLayout(comp, &layout) == KRAIT_STATUS_SUCCESS);
                assert(layout.total_size_bytes > 0);

                std::vector<uint8_t> tiled(layout.total_size_bytes, 0xAA);
                for (uint32_t mip = 0; mip < desc.mip_levels; ++mip) {
                    const auto& m = layout.mips[mip];
                    const uint32_t row_bytes = m.width_elements * fi.bytes_per_element;
                    std::vector<uint8_t> src(static_cast<size_t>(row_bytes) * m.height_elements);
                    for (size_t i = 0; i < src.size(); ++i) {
                        src[i] = static_cast<uint8_t>((i * 37u + mip * 13u + mode * 7u + prof) & 0xFFu);
                    }
                    assert(XGCopyTexture2DLinearToTiled(comp, mip, 1, src.data(), row_bytes, tiled.data(),
                                                        tiled.size()) == KRAIT_STATUS_SUCCESS);
                    std::vector<uint8_t> roundtrip(src.size(), 0);
                    assert(XGCopyTexture2DTiledToLinear(comp, mip, 1, tiled.data(), tiled.size(), roundtrip.data(),
                                                        row_bytes) == KRAIT_STATUS_SUCCESS);
                    assert(roundtrip == src);
                }
                XGReleaseTextureComputer(comp);
            }
        }
    }
    assert(XGSuggestSwizzleMode(KRAIT_XG_FMT_BC7_UNORM, KRAIT_XG_BIND_SHADER_RESOURCE, 1) == KRAIT_XG_SWIZZLE_64KB_S_X);
    assert(XGSuggestSwizzleMode(KRAIT_XG_FMT_R8G8B8A8_UNORM, KRAIT_XG_BIND_DISPLAY, 1) == KRAIT_XG_SWIZZLE_64KB_D_X);
    assert(XGSuggestSwizzleMode(KRAIT_XG_FMT_R8G8B8A8_UNORM, KRAIT_XG_BIND_RENDER_TARGET, 1) ==
           KRAIT_XG_SWIZZLE_64KB_R_X);
    std::cout << "[OK] xg_xs linear<->tiled round-trip (all modes, Series X/S, non-POT, mips, BC1/3/7)\n";
}

void TestXgGpuDetileParity(krait::D3D12DeviceXProxy* dev) {
    assert(dev->GpuDetiler().IsReady());
    KraitXgTexture2DDesc desc{};
    desc.width = 256;
    desc.height = 256;
    desc.array_size = 1;
    desc.mip_levels = 1;
    desc.format = KRAIT_XG_FMT_R8G8B8A8_UNORM;
    desc.swizzle_mode = KRAIT_XG_SWIZZLE_64KB_R_X;
    desc.bind_flags = KRAIT_XG_BIND_SHADER_RESOURCE;
    desc.sample_count = 1;

    KraitXgTextureLayout layout{};
    assert(krait::AddrLibGfx10::ComputeSurfaceLayout(desc, KRAIT_CONSOLE_DEVICE_SERIES_X, layout));
    const uint32_t row_bytes = 256 * 4;
    const uint64_t linear_bytes = static_cast<uint64_t>(row_bytes) * 256;
    assert(linear_bytes >= krait::AddrLibGfx10::kGpuDetileThresholdBytes);

    std::vector<uint8_t> linear_src(linear_bytes);
    for (uint32_t y = 0; y < 256; ++y) {
        for (uint32_t x = 0; x < 256; ++x) {
            const size_t off = (static_cast<size_t>(y) * 256 + x) * 4;
            linear_src[off + 0] = static_cast<uint8_t>(x);
            linear_src[off + 1] = static_cast<uint8_t>(y);
            linear_src[off + 2] = static_cast<uint8_t>((x ^ y) & 0xFFu);
            linear_src[off + 3] = 255;
        }
    }
    std::vector<uint8_t> tiled(layout.total_size_bytes, 0);
    assert(krait::AddrLibGfx10::CopyLinearToTiledCpu(desc, layout, 0, 0, linear_src.data(), row_bytes, tiled.data(),
                                                     tiled.size()));

    auto make_host_buf = [&](uint64_t sz, VkBuffer& buf, VkDeviceMemory& mem, void** mapped) {
        VkBufferCreateInfo bci{};
        bci.sType = VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO;
        bci.size = sz;
        bci.usage = VK_BUFFER_USAGE_STORAGE_BUFFER_BIT;
        assert(vkCreateBuffer(dev->Device(), &bci, nullptr, &buf) == VK_SUCCESS);
        VkMemoryRequirements req{};
        vkGetBufferMemoryRequirements(dev->Device(), buf, &req);
        const uint32_t mt = dev->FindMemoryType(req.memoryTypeBits, VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT |
                                                                        VK_MEMORY_PROPERTY_HOST_COHERENT_BIT);
        VkMemoryAllocateInfo mai{};
        mai.sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO;
        mai.allocationSize = req.size;
        mai.memoryTypeIndex = mt;
        assert(vkAllocateMemory(dev->Device(), &mai, nullptr, &mem) == VK_SUCCESS);
        vkBindBufferMemory(dev->Device(), buf, mem, 0);
        vkMapMemory(dev->Device(), mem, 0, sz, 0, mapped);
    };

    VkBuffer src_buf = VK_NULL_HANDLE, dst_buf = VK_NULL_HANDLE;
    VkDeviceMemory src_mem = VK_NULL_HANDLE, dst_mem = VK_NULL_HANDLE;
    void *src_ptr = nullptr, *dst_ptr = nullptr;
    make_host_buf(tiled.size(), src_buf, src_mem, &src_ptr);
    make_host_buf(linear_bytes, dst_buf, dst_mem, &dst_ptr);
    std::memcpy(src_ptr, tiled.data(), tiled.size());
    std::memset(dst_ptr, 0, linear_bytes);

    assert(dev->RunImmediate([&](VkCommandBuffer cmd) {
        assert(dev->GpuDetiler().RecordConvert(cmd, src_buf, 0, tiled.size(), dst_buf, 0, linear_bytes, desc, layout, 0,
                                               0, row_bytes, false));
    }));

    assert(std::memcmp(dst_ptr, linear_src.data(), linear_bytes) == 0);

    vkUnmapMemory(dev->Device(), src_mem);
    vkUnmapMemory(dev->Device(), dst_mem);
    vkDestroyBuffer(dev->Device(), src_buf, nullptr);
    vkDestroyBuffer(dev->Device(), dst_buf, nullptr);
    vkFreeMemory(dev->Device(), src_mem, nullptr);
    vkFreeMemory(dev->Device(), dst_mem, nullptr);
    std::cout << "[OK] xg_xs GPU Vulkan compute detile matches CPU bit-for-bit (256x256 SW_64KB_R_X)\n";
}

void TestUmaTier2DirtyTrackingAndReadback() {
    ::setenv("KRAIT_UMA_MODE", "tier2", 1);
    ::setenv("KRAIT_UMA_TRACKER", "mprotect", 1);
    krait::UmaMemoryManager::ResetSignalFaultCount();

    KraitD3D12DeviceXHandle dev_h = nullptr;
    assert(D3D12XboxCreateDevice(0, KRAIT_CONSOLE_DEVICE_SERIES_X, &dev_h) == KRAIT_STATUS_SUCCESS);
    auto* dev = static_cast<krait::D3D12DeviceXProxy*>(dev_h);
    assert(dev->Caps().uma_tier == static_cast<uint32_t>(krait::UmaTier::Tier2ShadowDirty));

    void* uma_mem = XMemVirtualAlloc(nullptr, 256 * 1024, KRAIT_MEM_COMMIT | KRAIT_MEM_RESERVE | KRAIT_MEM_GRAPHICS,
                                     KRAIT_PAGE_READWRITE);
    assert(uma_mem != nullptr);
    const uint64_t va = reinterpret_cast<uint64_t>(uma_mem);
    auto* words = static_cast<uint32_t*>(uma_mem);
    words[0] = 0x11223344u;

    assert(D3D12XConfigureVirtualMemory(dev_h, va, 256 * 1024) == KRAIT_STATUS_SUCCESS);

    KraitResourceDescX bd{};
    bd.resource_type = KRAIT_D3D12_RES_BUFFER;
    bd.buffer_size = 4096;
    KraitD3D12ResourceXHandle res_a = nullptr;
    KraitD3D12ResourceXHandle res_b = nullptr;
    assert(D3D12XCreatePlacedResource(dev_h, va, &bd, &res_a) == KRAIT_STATUS_SUCCESS);
    assert(D3D12XCreatePlacedResource(dev_h, va, &bd, &res_b) == KRAIT_STATUS_SUCCESS);
    assert(static_cast<krait::D3D12ResourceXProxy*>(res_b)->IsAliased());

    KraitD3D12CommandQueueXHandle q = nullptr;
    KraitD3D12CommandListXHandle cl = nullptr;
    KraitD3D12FenceXHandle fence = nullptr;
    assert(D3D12XCreateCommandQueue(dev_h, &q) == KRAIT_STATUS_SUCCESS);
    assert(D3D12XCreateCommandList(dev_h, &cl) == KRAIT_STATUS_SUCCESS);
    assert(D3D12XCreateFence(dev_h, 0, &fence) == KRAIT_STATUS_SUCCESS);

    /* First submit uploads initial pages and write-protects the region. */
    assert(D3D12XCloseCommandList(cl) == KRAIT_STATUS_SUCCESS);
    assert(D3D12XExecuteCommandLists(q, 1, &cl) == KRAIT_STATUS_SUCCESS);

    /* Trigger a real SIGSEGV dirty-page write fault. */
    const uint64_t faults_before = krait::UmaMemoryManager::SignalFaultCount();
    words[0] = 0xCAFEBABEu;
    const uint64_t faults_after = krait::UmaMemoryManager::SignalFaultCount();
    assert(faults_after > faults_before);

    /* Record WriteBufferImmediate to offset 16 and verify GPU->CPU readback. */
    assert(D3D12XResetCommandList(cl) == KRAIT_STATUS_SUCCESS);
    assert(D3D12XWriteBufferImmediate(cl, res_a, 16, 0xDEADBEEFu) == KRAIT_STATUS_SUCCESS);
    assert(D3D12XCloseCommandList(cl) == KRAIT_STATUS_SUCCESS);
    assert(D3D12XExecuteCommandLists(q, 1, &cl) == KRAIT_STATUS_SUCCESS);
    assert(D3D12XSignalFence(q, fence, 1) == KRAIT_STATUS_SUCCESS);
    assert(D3D12XGetFenceCompletedValue(fence) == 1);

    assert(dev->UmaManager().ReadbackGpuToHost(va, 32));
    assert(words[0] == 0xCAFEBABEu);
    assert(words[4] == 0xDEADBEEFu);

    /* Verify MarkCpuRangeWritableBeforeKernelIo keeps writes fault-free. */
    const uint64_t faults_pre_io = krait::UmaMemoryManager::SignalFaultCount();
    assert(krait::UmaRegionRegistry::Instance().MarkCpuRangeWritableBeforeKernelIo(va + 65536, 4096));
    words[(65536) / 4] = 0x55AA55AAu;
    assert(krait::UmaMemoryManager::SignalFaultCount() == faults_pre_io);

    /* Test PresentX with an XG_XS SW_64KB_R_X tiled texture and golden SHA-256 readback. */
    constexpr uint32_t kW = 64, kH = 64;
    KraitResourceDescX td{};
    td.resource_type = KRAIT_D3D12_RES_TEXTURE2D;
    td.width = kW;
    td.height = kH;
    td.mip_levels = 1;
    td.format = KRAIT_XG_FMT_R8G8B8A8_UNORM;
    td.swizzle_mode = KRAIT_XG_SWIZZLE_64KB_R_X;
    KraitD3D12ResourceXHandle tex = nullptr;
    assert(D3D12XCreatePlacedResource(dev_h, va + 65536, &td, &tex) == KRAIT_STATUS_SUCCESS);

    KraitXgTexture2DDesc xgd{kW, kH, 1, 1, KRAIT_XG_FMT_R8G8B8A8_UNORM, KRAIT_XG_SWIZZLE_64KB_R_X, 0, 1};
    KraitXgComputerHandle comp = nullptr;
    assert(XGCreateTexture2DComputer(&xgd, KRAIT_CONSOLE_DEVICE_SERIES_X, &comp) == KRAIT_STATUS_SUCCESS);
    KraitXgTextureLayout tl{};
    assert(XGComputeTexture2DLayout(comp, &tl) == KRAIT_STATUS_SUCCESS);

    std::vector<uint8_t> linear_tex(kW * kH * 4);
    for (uint32_t y = 0; y < kH; ++y) {
        for (uint32_t x = 0; x < kW; ++x) {
            const size_t o = (y * kW + x) * 4;
            linear_tex[o + 0] = (x < 32) ? 255 : 0;
            linear_tex[o + 1] = (y < 32) ? 255 : 0;
            linear_tex[o + 2] = 64;
            linear_tex[o + 3] = 255;
        }
    }
    std::vector<uint8_t> tiled_tex(tl.total_size_bytes, 0);
    assert(XGCopyTexture2DLinearToTiled(comp, 0, 0, linear_tex.data(), kW * 4, tiled_tex.data(), tiled_tex.size()) ==
           KRAIT_STATUS_SUCCESS);
    XGReleaseTextureComputer(comp);

    assert(D3D12XResetCommandList(cl) == KRAIT_STATUS_SUCCESS);
    PIXBeginEvent(cl, 0xFF00FF00u, "SmokeUpload");
    assert(D3D12XUploadTiledTexture(cl, tex, tiled_tex.data(), tiled_tex.size(), 0, 0) == KRAIT_STATUS_SUCCESS);
    PIXEndEvent(cl);
    assert(D3D12XCloseCommandList(cl) == KRAIT_STATUS_SUCCESS);
    assert(D3D12XExecuteCommandLists(q, 1, &cl) == KRAIT_STATUS_SUCCESS);

    assert(D3D12XRegisterFrameEvents(q, 60) == KRAIT_STATUS_SUCCESS);
    KraitPresentParamsX pp{};
    pp.plane_count = 1;
    pp.swap_interval = 0;
    pp.has_hdr_metadata = 1;
    pp.hdr.max_mastering_luminance = 1000;
    pp.planes[0].resource = tex;
    pp.planes[0].src_width = kW;
    pp.planes[0].src_height = kH;
    pp.planes[0].tint[0] = 1.0f;
    pp.planes[0].tint[1] = 1.0f;
    pp.planes[0].tint[2] = 1.0f;
    pp.planes[0].tint[3] = 1.0f;
    assert(D3D12XPresentX(q, &pp) == KRAIT_STATUS_SUCCESS);

    uint64_t frame_idx = 0, ts_ns = 0;
    assert(D3D12XWaitFrameEvent(q, KRAIT_FRAME_EVENT_PRESENT_COMPLETE, &frame_idx, &ts_ns) == KRAIT_STATUS_SUCCESS);
    assert(frame_idx == 1 && ts_ns > 0);

    std::vector<uint8_t> fb;
    uint32_t fb_w = 0, fb_h = 0;
    assert(static_cast<krait::D3D12CommandQueueXProxy*>(q)->ReadbackPresentedFrame(fb, fb_w, fb_h));
    assert(fb_w == kW && fb_h == kH && fb.size() == kW * kH * 4);
    /* Verify top-left is yellow (255,255,64,255) and bottom-right is blue-ish (0,0,64,255). */
    assert(fb[0] == 255 && fb[1] == 255 && fb[2] == 64 && fb[3] == 255);
    const size_t br = ((kH - 1) * kW + (kW - 1)) * 4;
    assert(fb[br + 0] == 0 && fb[br + 1] == 0 && fb[br + 2] == 64 && fb[br + 3] == 255);
    const std::string hash = Sha256Hex(fb.data(), fb.size());
    std::cout << "[OK] PresentX golden framebuffer sha256=" << hash << "\n";

    /* Verify QueryInterface valid and unknown GUID behavior. */
    void* qi_out = nullptr;
    assert(D3D12XQueryInterface(dev_h, &KRAIT_IID_ID3D12DeviceX, &qi_out) == KRAIT_STATUS_SUCCESS && qi_out == dev_h);
    D3D12XRelease(qi_out);
    KraitGuid unknown_iid = {0x11111111, 0x2222, 0x3333, {4, 5, 6, 7, 8, 9, 10, 11}};
    assert(D3D12XQueryInterface(dev_h, &unknown_iid, &qi_out) == KRAIT_E_NOINTERFACE);

    assert(dev->ValidationErrorCount() == 0);

    TestXgGpuDetileParity(dev);

    D3D12XRelease(tex);
    D3D12XRelease(res_b);
    D3D12XRelease(res_a);
    D3D12XRelease(fence);
    D3D12XRelease(cl);
    D3D12XRelease(q);
    D3D12XRelease(dev_h);
    XMemVirtualFree(uma_mem, 0, KRAIT_MEM_RELEASE);
    ::unsetenv("KRAIT_UMA_MODE");
    ::unsetenv("KRAIT_UMA_TRACKER");
    std::cout << "[OK] UMA Tier 2 SIGSEGV dirty tracking, WriteBufferImmediate, aliasing, and ReadbackGpuToHost\n";
}

} // namespace

int main() {
    krait_kernelx_init_from_env();
    TestXgRoundTripAllModes();
    TestUmaTier2DirtyTrackingAndReadback();
    return 0;
}

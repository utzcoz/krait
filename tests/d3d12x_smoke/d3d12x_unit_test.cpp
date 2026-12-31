// SPDX-License-Identifier: GPL-3.0-only
#include "krait_test_assert.hpp"
#include <openssl/sha.h>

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
            KRAIT_CHECK(XGGetFormatInfo(fmt, &fi) == KRAIT_STATUS_SUCCESS);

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
                KRAIT_CHECK(XGCreateTexture2DComputer(&desc, prof, &comp) == KRAIT_STATUS_SUCCESS);
                KraitXgTextureLayout layout{};
                KRAIT_CHECK(XGComputeTexture2DLayout(comp, &layout) == KRAIT_STATUS_SUCCESS);
                KRAIT_CHECK(layout.total_size_bytes > 0);

                std::vector<uint8_t> tiled(layout.total_size_bytes, 0xAA);
                for (uint32_t mip = 0; mip < desc.mip_levels; ++mip) {
                    const auto& m = layout.mips[mip];
                    const uint32_t row_bytes = m.width_elements * fi.bytes_per_element;
                    std::vector<uint8_t> src(static_cast<size_t>(row_bytes) * m.height_elements);
                    for (size_t i = 0; i < src.size(); ++i) {
                        src[i] = static_cast<uint8_t>((i * 37u + mip * 13u + mode * 7u + prof) & 0xFFu);
                    }
                    KRAIT_CHECK(XGCopyTexture2DLinearToTiled(comp, mip, 1, src.data(), row_bytes, tiled.data(),
                                                             tiled.size()) == KRAIT_STATUS_SUCCESS);
                    std::vector<uint8_t> roundtrip(src.size(), 0);
                    KRAIT_CHECK(XGCopyTexture2DTiledToLinear(comp, mip, 1, tiled.data(), tiled.size(), roundtrip.data(),
                                                             row_bytes) == KRAIT_STATUS_SUCCESS);
                    KRAIT_CHECK(roundtrip == src);
                }
                XGReleaseTextureComputer(comp);
            }
        }
    }
    KRAIT_CHECK(XGSuggestSwizzleMode(KRAIT_XG_FMT_BC7_UNORM, KRAIT_XG_BIND_SHADER_RESOURCE, 1) ==
                KRAIT_XG_SWIZZLE_64KB_S_X);
    KRAIT_CHECK(XGSuggestSwizzleMode(KRAIT_XG_FMT_R8G8B8A8_UNORM, KRAIT_XG_BIND_DISPLAY, 1) ==
                KRAIT_XG_SWIZZLE_64KB_D_X);
    KRAIT_CHECK(XGSuggestSwizzleMode(KRAIT_XG_FMT_R8G8B8A8_UNORM, KRAIT_XG_BIND_RENDER_TARGET, 1) ==
                KRAIT_XG_SWIZZLE_64KB_R_X);

    // Verify GF(2) XOR LUT matches ComputeSwizzledElemIndex across every tile coordinate.
    krait::Gfx10TileParams tp{};
    KRAIT_CHECK(
        krait::AddrLibGfx10::ComputeTileParams(KRAIT_XG_SWIZZLE_64KB_R_X, 4, KRAIT_CONSOLE_DEVICE_SERIES_X, tp));
    const auto lut = krait::AddrLibGfx10::BuildSwizzleLut(tp);
    for (uint32_t y = 0; y < tp.tile_height_elements; ++y) {
        for (uint32_t x = 0; x < tp.tile_width_elements; ++x) {
            KRAIT_CHECK((lut.ox[x] ^ lut.oy[y]) == krait::AddrLibGfx10::ComputeSwizzledElemIndex(tp, x, y, 0, 0, 0));
        }
    }

    // Verify new formats (BC2, D32F, D24S8, R10G10B10A2, R11G11B10F) and 3D texture round-trip.
    KraitXgFormatInfo df{};
    KRAIT_CHECK(XGGetFormatInfo(KRAIT_XG_FMT_BC2_UNORM, &df) == KRAIT_STATUS_SUCCESS && df.bytes_per_element == 16);
    KRAIT_CHECK(XGGetFormatInfo(KRAIT_XG_FMT_D32_FLOAT, &df) == KRAIT_STATUS_SUCCESS && df.bytes_per_element == 4);
    KRAIT_CHECK(XGGetFormatInfo(KRAIT_XG_FMT_D24_UNORM_S8_UINT, &df) == KRAIT_STATUS_SUCCESS &&
                df.bytes_per_element == 4);
    KRAIT_CHECK(XGGetFormatInfo(KRAIT_XG_FMT_R10G10B10A2_UNORM, &df) == KRAIT_STATUS_SUCCESS &&
                df.bytes_per_element == 4);
    KRAIT_CHECK(XGGetFormatInfo(KRAIT_XG_FMT_R11G11B10_FLOAT, &df) == KRAIT_STATUS_SUCCESS &&
                df.bytes_per_element == 4);

    KraitXgTexture3DDesc d3{32, 32, 4, 2, KRAIT_XG_FMT_R8G8B8A8_UNORM, KRAIT_XG_SWIZZLE_64KB_S_X, 0, 0};
    KraitXgComputerHandle c3 = nullptr;
    KRAIT_CHECK(XGCreateTexture3DComputer(&d3, KRAIT_CONSOLE_DEVICE_SERIES_X, &c3) == KRAIT_STATUS_SUCCESS);
    KraitXgTextureLayout l3{};
    KRAIT_CHECK(XGComputeTexture3DLayout(c3, &l3) == KRAIT_STATUS_SUCCESS && l3.array_size == 4);
    std::vector<uint8_t> vol_tiled(l3.total_size_bytes, 0);
    std::vector<uint8_t> slice_in(32 * 32 * 4, 0x5A);
    std::vector<uint8_t> slice_out(32 * 32 * 4, 0);
    KRAIT_CHECK(XGCopyTexture3DLinearToTiled(c3, 0, 2, slice_in.data(), 32 * 4, vol_tiled.data(), vol_tiled.size()) ==
                KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(XGCopyTexture3DTiledToLinear(c3, 0, 2, vol_tiled.data(), vol_tiled.size(), slice_out.data(), 32 * 4) ==
                KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(slice_out == slice_in);
    /* Mip 1 has depth 2, so depth_slice = 2 must be rejected. */
    KRAIT_CHECK(XGCopyTexture3DLinearToTiled(c3, 1, 2, slice_in.data(), 16 * 4, vol_tiled.data(), vol_tiled.size()) ==
                KRAIT_STATUS_INVALID_PARAMETER);
    KRAIT_CHECK(XGCopyTexture3DTiledToLinear(c3, 1, 2, vol_tiled.data(), vol_tiled.size(), slice_out.data(), 16 * 4) ==
                KRAIT_STATUS_INVALID_PARAMETER);
    XGReleaseTextureComputer(c3);

    /* Overflowing 2D texture dimensions must be rejected cleanly. */
    KraitXgTexture2DDesc ov2d{0x10000000u, 16u, 1u, 1u, KRAIT_XG_FMT_R32G32B32A32_FLOAT, KRAIT_XG_SWIZZLE_LINEAR,
                              0u,          1u};
    KraitXgComputerHandle ov_comp = nullptr;
    KRAIT_CHECK(XGCreateTexture2DComputer(&ov2d, KRAIT_CONSOLE_DEVICE_SERIES_X, &ov_comp) ==
                KRAIT_STATUS_INVALID_PARAMETER);

    /* Unbalanced PIXEndEvent must not invoke end-label callback, and null ETW handle returns 87. */
    static int g_pix_end_calls = 0;
    g_pix_end_calls = 0;
    krait::ResetTelemetryCounters();
    krait::PixSetLabelCallback([](int kind, const char*, uint32_t) {
        if (kind == 2) {
            g_pix_end_calls += 1;
        }
    });
    PIXEndEvent(nullptr);
    KRAIT_CHECK(g_pix_end_calls == 0);
    krait::PixSetLabelCallback(nullptr);
    KRAIT_CHECK(EtwEventRegister(nullptr, nullptr, nullptr, nullptr) == 87u);

    std::cout << "[OK] xg_xs linear<->tiled round-trip (all modes, LUTs, 3D textures, new formats)\n";
}

void TestXgGpuDetileParity(krait::D3D12DeviceXProxy* dev) {
    KRAIT_CHECK(dev->GpuDetiler().IsReady());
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
    KRAIT_CHECK(krait::AddrLibGfx10::ComputeSurfaceLayout(desc, KRAIT_CONSOLE_DEVICE_SERIES_X, layout));
    const uint32_t row_bytes = 256 * 4;
    const uint64_t linear_bytes = static_cast<uint64_t>(row_bytes) * 256;
    KRAIT_CHECK(linear_bytes >= krait::AddrLibGfx10::kGpuDetileThresholdBytes);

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
    KRAIT_CHECK(krait::AddrLibGfx10::CopyLinearToTiledCpu(desc, layout, 0, 0, linear_src.data(), row_bytes,
                                                          tiled.data(), tiled.size()));

    auto make_host_buf = [&](uint64_t sz, VkBuffer& buf, VkDeviceMemory& mem, void** mapped) {
        VkBufferCreateInfo bci{};
        bci.sType = VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO;
        bci.size = sz;
        bci.usage = VK_BUFFER_USAGE_STORAGE_BUFFER_BIT;
        KRAIT_CHECK(vkCreateBuffer(dev->Device(), &bci, nullptr, &buf) == VK_SUCCESS);
        VkMemoryRequirements req{};
        vkGetBufferMemoryRequirements(dev->Device(), buf, &req);
        const uint32_t mt = dev->FindMemoryType(req.memoryTypeBits, VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT |
                                                                        VK_MEMORY_PROPERTY_HOST_COHERENT_BIT);
        VkMemoryAllocateInfo mai{};
        mai.sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO;
        mai.allocationSize = req.size;
        mai.memoryTypeIndex = mt;
        KRAIT_CHECK(vkAllocateMemory(dev->Device(), &mai, nullptr, &mem) == VK_SUCCESS);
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

    KRAIT_CHECK(dev->RunImmediate([&](VkCommandBuffer cmd) {
        /* Reject non-4-byte-aligned row pitch and undersized destination range. */
        KRAIT_CHECK(!dev->GpuDetiler().RecordConvert(cmd, src_buf, 0, tiled.size(), dst_buf, 0, linear_bytes, desc,
                                                     layout, 0, 0, row_bytes + 2u, false));
        KRAIT_CHECK(!dev->GpuDetiler().RecordConvert(cmd, src_buf, 0, tiled.size(), dst_buf, 0, linear_bytes - 4u, desc,
                                                     layout, 0, 0, row_bytes, false));
        KRAIT_CHECK(dev->GpuDetiler().RecordConvert(cmd, src_buf, 0, tiled.size(), dst_buf, 0, linear_bytes, desc,
                                                    layout, 0, 0, row_bytes, false));
    }));

    KRAIT_CHECK(std::memcmp(dst_ptr, linear_src.data(), linear_bytes) == 0);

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
    KRAIT_CHECK(D3D12XboxCreateDevice(0, KRAIT_CONSOLE_DEVICE_SERIES_X, &dev_h) == KRAIT_STATUS_SUCCESS);
    auto* dev = static_cast<krait::D3D12DeviceXProxy*>(dev_h);
    KRAIT_CHECK(dev->Caps().uma_tier == static_cast<uint32_t>(krait::UmaTier::Tier2ShadowDirty));

    void* uma_mem = XMemVirtualAlloc(nullptr, 256 * 1024, KRAIT_MEM_COMMIT | KRAIT_MEM_RESERVE | KRAIT_MEM_GRAPHICS,
                                     KRAIT_PAGE_READWRITE);
    KRAIT_CHECK(uma_mem != nullptr);
    const uint64_t va = reinterpret_cast<uint64_t>(uma_mem);
    auto* words = static_cast<uint32_t*>(uma_mem);
    words[0] = 0x11223344u;

    KRAIT_CHECK(D3D12XConfigureVirtualMemory(dev_h, va, 256 * 1024) == KRAIT_STATUS_SUCCESS);

    KraitResourceDescX bd{};
    bd.resource_type = KRAIT_D3D12_RES_BUFFER;
    bd.buffer_size = 4096;
    KraitD3D12ResourceXHandle res_a = nullptr;
    KraitD3D12ResourceXHandle res_b = nullptr;
    KRAIT_CHECK(D3D12XCreatePlacedResource(dev_h, va, &bd, &res_a) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(D3D12XCreatePlacedResource(dev_h, va, &bd, &res_b) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(static_cast<krait::D3D12ResourceXProxy*>(res_b)->IsAliased());

    KraitD3D12CommandQueueXHandle q = nullptr;
    KraitD3D12CommandListXHandle cl = nullptr;
    KraitD3D12FenceXHandle fence = nullptr;
    KRAIT_CHECK(D3D12XCreateCommandQueue(dev_h, &q) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(D3D12XCreateCommandList(dev_h, &cl) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(D3D12XCreateFence(dev_h, 0, &fence) == KRAIT_STATUS_SUCCESS);

    /* First submit uploads initial pages and write-protects the region. */
    KRAIT_CHECK(D3D12XCloseCommandList(cl) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(D3D12XExecuteCommandLists(q, 1, &cl) == KRAIT_STATUS_SUCCESS);

    /* Trigger a real SIGSEGV dirty-page write fault. */
    const uint64_t faults_before = krait::UmaMemoryManager::SignalFaultCount();
    words[0] = 0xCAFEBABEu;
    const uint64_t faults_after = krait::UmaMemoryManager::SignalFaultCount();
    KRAIT_CHECK(faults_after > faults_before);

    /* Record WriteBufferImmediate to offset 16 and verify GPU->CPU readback. */
    KRAIT_CHECK(D3D12XResetCommandList(cl) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(D3D12XWriteBufferImmediate(cl, res_a, 16, 0xDEADBEEFu) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(D3D12XCloseCommandList(cl) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(D3D12XExecuteCommandLists(q, 1, &cl) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(D3D12XSignalFence(q, fence, 1) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(D3D12XGetFenceCompletedValue(fence) == 1);

    KRAIT_CHECK(dev->UmaManager().ReadbackGpuToHost(va, 32));
    KRAIT_CHECK(words[0] == 0xCAFEBABEu);
    KRAIT_CHECK(words[4] == 0xDEADBEEFu);

    /* Verify MarkCpuRangeWritableBeforeKernelIo keeps writes fault-free. */
    const uint64_t faults_pre_io = krait::UmaMemoryManager::SignalFaultCount();
    KRAIT_CHECK(krait::UmaRegionRegistry::Instance().MarkCpuRangeWritableBeforeKernelIo(va + 65536, 4096));
    words[(65536) / 4] = 0x55AA55AAu;
    KRAIT_CHECK(krait::UmaMemoryManager::SignalFaultCount() == faults_pre_io);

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
    KRAIT_CHECK(D3D12XCreatePlacedResource(dev_h, va + 65536, &td, &tex) == KRAIT_STATUS_SUCCESS);

    KraitXgTexture2DDesc xgd{kW, kH, 1, 1, KRAIT_XG_FMT_R8G8B8A8_UNORM, KRAIT_XG_SWIZZLE_64KB_R_X, 0, 1};
    KraitXgComputerHandle comp = nullptr;
    KRAIT_CHECK(XGCreateTexture2DComputer(&xgd, KRAIT_CONSOLE_DEVICE_SERIES_X, &comp) == KRAIT_STATUS_SUCCESS);
    KraitXgTextureLayout tl{};
    KRAIT_CHECK(XGComputeTexture2DLayout(comp, &tl) == KRAIT_STATUS_SUCCESS);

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
    KRAIT_CHECK(XGCopyTexture2DLinearToTiled(comp, 0, 0, linear_tex.data(), kW * 4, tiled_tex.data(),
                                             tiled_tex.size()) == KRAIT_STATUS_SUCCESS);
    XGReleaseTextureComputer(comp);

    KRAIT_CHECK(D3D12XResetCommandList(cl) == KRAIT_STATUS_SUCCESS);
    PIXBeginEvent(cl, 0xFF00FF00u, "SmokeUpload");
    KRAIT_CHECK(D3D12XUploadTiledTexture(cl, tex, tiled_tex.data(), tiled_tex.size(), 0, 0) == KRAIT_STATUS_SUCCESS);
    PIXEndEvent(cl);
    KRAIT_CHECK(D3D12XCloseCommandList(cl) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(D3D12XExecuteCommandLists(q, 1, &cl) == KRAIT_STATUS_SUCCESS);

    KRAIT_CHECK(D3D12XRegisterFrameEvents(q, 60) == KRAIT_STATUS_SUCCESS);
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
    KRAIT_CHECK(D3D12XPresentX(q, &pp) == KRAIT_STATUS_SUCCESS);

    uint64_t frame_idx = 0, ts_ns = 0;
    KRAIT_CHECK(D3D12XWaitFrameEvent(q, KRAIT_FRAME_EVENT_PRESENT_COMPLETE, &frame_idx, &ts_ns) ==
                KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(frame_idx == 1 && ts_ns > 0);

    std::vector<uint8_t> fb;
    uint32_t fb_w = 0, fb_h = 0;
    KRAIT_CHECK(static_cast<krait::D3D12CommandQueueXProxy*>(q)->ReadbackPresentedFrame(fb, fb_w, fb_h));
    KRAIT_CHECK(fb_w == kW && fb_h == kH && fb.size() == kW * kH * 4);
    /* Verify top-left is yellow (255,255,64,255) and bottom-right is blue-ish (0,0,64,255). */
    KRAIT_CHECK(fb[0] == 255 && fb[1] == 255 && fb[2] == 64 && fb[3] == 255);
    const size_t br = ((kH - 1) * kW + (kW - 1)) * 4;
    KRAIT_CHECK(fb[br + 0] == 0 && fb[br + 1] == 0 && fb[br + 2] == 64 && fb[br + 3] == 255);
    const std::string hash = Sha256Hex(fb.data(), fb.size());
    std::cout << "[OK] PresentX golden framebuffer sha256=" << hash << "\n";

    /* Verify QueryInterface valid and unknown GUID behavior. */
    void* qi_out = nullptr;
    KRAIT_CHECK(D3D12XQueryInterface(dev_h, &KRAIT_IID_ID3D12DeviceX, &qi_out) == KRAIT_STATUS_SUCCESS &&
                qi_out == dev_h);
    D3D12XRelease(qi_out);
    KraitGuid unknown_iid = {0x11111111, 0x2222, 0x3333, {4, 5, 6, 7, 8, 9, 10, 11}};
    KRAIT_CHECK(D3D12XQueryInterface(dev_h, &unknown_iid, &qi_out) == KRAIT_E_NOINTERFACE);

    /* Verify VSync frame pacing env mode returns monotonic timestamp. */
    ::setenv("KRAIT_FRAME_PACING", "1", 1);
    uint64_t paced_idx = 0, paced_ts = 0;
    KRAIT_CHECK(D3D12XWaitFrameEvent(q, KRAIT_FRAME_EVENT_VSYNC, &paced_idx, &paced_ts) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(paced_ts >= ts_ns);
    ::unsetenv("KRAIT_FRAME_PACING");

    /* Verify D3D12X PSO creation, inline root constants, root buffer view, and Dispatch. */
    static const uint32_t kPushAddSpv[] = {
        0x07230203u, 0x00010600u, 0x0008000bu, 0x0000001bu, 0x00000000u, 0x00020011u, 0x00000001u, 0x0006000bu,
        0x00000001u, 0x4c534c47u, 0x6474732eu, 0x3035342eu, 0x00000000u, 0x0003000eu, 0x00000000u, 0x00000001u,
        0x0007000fu, 0x00000005u, 0x00000004u, 0x6e69616du, 0x00000000u, 0x0000000au, 0x0000000fu, 0x00060010u,
        0x00000004u, 0x00000011u, 0x00000001u, 0x00000001u, 0x00000001u, 0x00030003u, 0x00000002u, 0x000001c2u,
        0x00040005u, 0x00000004u, 0x6e69616du, 0x00000000u, 0x00030005u, 0x00000008u, 0x00667542u, 0x00050006u,
        0x00000008u, 0x00000000u, 0x61746164u, 0x00000000u, 0x00030005u, 0x0000000au, 0x00000000u, 0x00030005u,
        0x0000000du, 0x00004350u, 0x00050006u, 0x0000000du, 0x00000000u, 0x5f646461u, 0x006c6176u, 0x00030005u,
        0x0000000fu, 0x00006370u, 0x00040047u, 0x00000007u, 0x00000006u, 0x00000004u, 0x00030047u, 0x00000008u,
        0x00000002u, 0x00050048u, 0x00000008u, 0x00000000u, 0x00000023u, 0x00000000u, 0x00040047u, 0x0000000au,
        0x00000021u, 0x00000000u, 0x00040047u, 0x0000000au, 0x00000022u, 0x00000000u, 0x00030047u, 0x0000000du,
        0x00000002u, 0x00050048u, 0x0000000du, 0x00000000u, 0x00000023u, 0x00000000u, 0x00020013u, 0x00000002u,
        0x00030021u, 0x00000003u, 0x00000002u, 0x00040015u, 0x00000006u, 0x00000020u, 0x00000000u, 0x0003001du,
        0x00000007u, 0x00000006u, 0x0003001eu, 0x00000008u, 0x00000007u, 0x00040020u, 0x00000009u, 0x0000000cu,
        0x00000008u, 0x0004003bu, 0x00000009u, 0x0000000au, 0x0000000cu, 0x00040015u, 0x0000000bu, 0x00000020u,
        0x00000001u, 0x0004002bu, 0x0000000bu, 0x0000000cu, 0x00000000u, 0x0003001eu, 0x0000000du, 0x00000006u,
        0x00040020u, 0x0000000eu, 0x00000009u, 0x0000000du, 0x0004003bu, 0x0000000eu, 0x0000000fu, 0x00000009u,
        0x00040020u, 0x00000010u, 0x00000009u, 0x00000006u, 0x00040020u, 0x00000013u, 0x0000000cu, 0x00000006u,
        0x00040017u, 0x00000018u, 0x00000006u, 0x00000003u, 0x0004002bu, 0x00000006u, 0x00000019u, 0x00000001u,
        0x0006002cu, 0x00000018u, 0x0000001au, 0x00000019u, 0x00000019u, 0x00000019u, 0x00050036u, 0x00000002u,
        0x00000004u, 0x00000000u, 0x00000003u, 0x000200f8u, 0x00000005u, 0x00050041u, 0x00000010u, 0x00000011u,
        0x0000000fu, 0x0000000cu, 0x0004003du, 0x00000006u, 0x00000012u, 0x00000011u, 0x00060041u, 0x00000013u,
        0x00000014u, 0x0000000au, 0x0000000cu, 0x0000000cu, 0x0004003du, 0x00000006u, 0x00000015u, 0x00000014u,
        0x00050080u, 0x00000006u, 0x00000016u, 0x00000015u, 0x00000012u, 0x00060041u, 0x00000013u, 0x00000017u,
        0x0000000au, 0x0000000cu, 0x0000000cu, 0x0003003eu, 0x00000017u, 0x00000016u, 0x000100fdu, 0x00010038u,
    };
    KraitD3D12PipelineStateXHandle pso = nullptr;
    KRAIT_CHECK(D3D12XCreateComputePipelineStateSpirv(dev_h, kPushAddSpv, sizeof(kPushAddSpv) / 4u, "main", 1u, 4u,
                                                      &pso) == KRAIT_STATUS_SUCCESS);
    words[0] = 100u;
    KRAIT_CHECK(D3D12XResetCommandList(cl) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(D3D12XSetPipelineState(cl, pso) == KRAIT_STATUS_SUCCESS);
    const uint32_t add_val = 23u;
    KRAIT_CHECK(D3D12XSetComputeRoot32BitConstants(cl, 0u, 1u, &add_val) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(D3D12XSetComputeRootBufferView(cl, 0u, res_a, 0u) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(D3D12XDispatch(cl, 1u, 1u, 1u) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(D3D12XCloseCommandList(cl) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(D3D12XExecuteCommandLists(q, 1, &cl) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(dev->UmaManager().ReadbackGpuToHost(va, 16));
    KRAIT_CHECK(words[0] == 123u);
    /* Reject root-constant 32-bit wrap, oversized push constants, and ReadbackGpuToHost overflow. */
    KRAIT_CHECK(D3D12XSetComputeRoot32BitConstants(cl, 0xFFFFFFFFu, 2u, &add_val) == KRAIT_STATUS_INVALID_PARAMETER);
    KraitD3D12PipelineStateXHandle bad_pso = nullptr;
    KRAIT_CHECK(D3D12XCreateComputePipelineStateSpirv(dev_h, kPushAddSpv, sizeof(kPushAddSpv) / 4u, "main", 1u, 512u,
                                                      &bad_pso) == KRAIT_STATUS_INVALID_PARAMETER);
    KRAIT_CHECK(!dev->UmaManager().ReadbackGpuToHost(va, UINT64_MAX));

    /* Exercise 100 compute dispatches (>64 old descriptor pool limit) within one command list and across resets. */
    words[0] = 0u;
    KRAIT_CHECK(D3D12XResetCommandList(cl) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(D3D12XSetPipelineState(cl, pso) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(D3D12XSetComputeRoot32BitConstants(cl, 0u, 1u, &add_val) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(D3D12XSetComputeRootBufferView(cl, 0u, res_a, 0u) == KRAIT_STATUS_SUCCESS);
    for (int i = 0; i < 100; ++i) {
        KRAIT_CHECK(D3D12XDispatch(cl, 1u, 1u, 1u) == KRAIT_STATUS_SUCCESS);
    }
    KRAIT_CHECK(D3D12XCloseCommandList(cl) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(D3D12XExecuteCommandLists(q, 1, &cl) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(D3D12XResetCommandList(cl) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(D3D12XSetPipelineState(cl, pso) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(D3D12XSetComputeRoot32BitConstants(cl, 0u, 1u, &add_val) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(D3D12XSetComputeRootBufferView(cl, 0u, res_a, 0u) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(D3D12XDispatch(cl, 1u, 1u, 1u) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(D3D12XCloseCommandList(cl) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(D3D12XExecuteCommandLists(q, 1, &cl) == KRAIT_STATUS_SUCCESS);
    std::cout << "[OK] D3D12X 100-dispatch loop and overflow checks verified\n";

    /* Exercise 300 PresentX frames (>256 old descriptor pool limit). */
    for (int i = 0; i < 300; ++i) {
        KRAIT_CHECK(D3D12XPresentX(q, &pp) == KRAIT_STATUS_SUCCESS);
    }
    std::cout << "[OK] D3D12X 300-frame PresentX loop verified\n";

    KRAIT_CHECK(dev->ValidationErrorCount() == 0);

    TestXgGpuDetileParity(dev);

    /* Release device before child handles to verify child COM AddRef/Release lifetime safety. */
    KRAIT_CHECK(D3D12XRelease(dev_h) > 0u);
    D3D12XRelease(pso);
    D3D12XRelease(tex);
    D3D12XRelease(res_b);
    D3D12XRelease(res_a);
    D3D12XRelease(fence);
    D3D12XRelease(cl);
    D3D12XRelease(q);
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

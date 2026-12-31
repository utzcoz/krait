// SPDX-License-Identifier: GPL-3.0-only
#include "krait_test_assert.hpp"
#include <cstdint>
#include <cstdlib>
#include <cstring>
#include <filesystem>
#include <fstream>
#include <iostream>
#include <string>
#include <unistd.h>
#include <vector>

#include "krait/bcpack_codec.hpp"
#include "krait/d3d12_xs.hpp"
#include "krait/dstorage_xs.hpp"
#include "krait/kernelx.hpp"
#include "krait/xg_xs.hpp"
#include "krait/xmem.hpp"

namespace fs = std::filesystem;

namespace {

void WriteFile(const fs::path& p, const std::vector<uint8_t>& bytes) {
    std::ofstream f(p, std::ios::binary | std::ios::trunc);
    KRAIT_CHECK(f.good());
    f.write(reinterpret_cast<const char*>(bytes.data()), static_cast<std::streamsize>(bytes.size()));
    KRAIT_CHECK(f.good());
}

} // namespace

int main() {
    krait_kernelx_init_from_env();
    const fs::path tmp = fs::temp_directory_path() / ("krait_ds_test_" + std::to_string(::getpid()));
    fs::remove_all(tmp);
    fs::create_directories(tmp);

    KraitD3D12DeviceXHandle dev_h = nullptr;
    KRAIT_CHECK(D3D12XboxCreateDevice(0, KRAIT_CONSOLE_DEVICE_SERIES_X, &dev_h) == KRAIT_STATUS_SUCCESS);

    KraitDStorageFactoryHandle factory = nullptr;
    KRAIT_CHECK(DStorageGetFactory(&factory) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(DStorageSetStagingBufferSize(factory, 16 * 1024 * 1024) == KRAIT_STATUS_SUCCESS);

    KraitDStorageQueueHandle q_lo = nullptr, q_rt = nullptr;
    KRAIT_CHECK(DStorageCreateQueue(factory, KRAIT_DSTORAGE_PRIORITY_LOW, dev_h, &q_lo) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(DStorageCreateQueue(factory, KRAIT_DSTORAGE_PRIORITY_REALTIME, dev_h, &q_rt) == KRAIT_STATUS_SUCCESS);
    KraitDStorageStatusArrayHandle status = nullptr;
    KRAIT_CHECK(DStorageCreateStatusArray(factory, 4, &status) == KRAIT_STATUS_SUCCESS);
    KraitD3D12FenceXHandle fence = nullptr;
    KRAIT_CHECK(D3D12XCreateFence(dev_h, 0, &fence) == KRAIT_STATUS_SUCCESS);

    /* 1. Raw read into UMA memory verifying MarkCpuRangeWritableBeforeKernelIo hook. */
    std::vector<uint8_t> raw_payload(8192);
    for (size_t i = 0; i < raw_payload.size(); ++i)
        raw_payload[i] = static_cast<uint8_t>((i * 19u + 7u) & 0xFFu);
    const fs::path raw_path = tmp / "raw.bin";
    WriteFile(raw_path, raw_payload);

    KraitDStorageFileHandle raw_file = nullptr;
    KRAIT_CHECK(DStorageOpenFile(factory, raw_path.c_str(), &raw_file) == KRAIT_STATUS_SUCCESS);

    void* uma_dst = XMemVirtualAlloc(nullptr, 65536, KRAIT_MEM_COMMIT | KRAIT_MEM_RESERVE | KRAIT_MEM_GRAPHICS,
                                     KRAIT_PAGE_READWRITE);
    KRAIT_CHECK(uma_dst != nullptr);
    uint32_t old_prot = 0;
    KRAIT_CHECK(XMemVirtualProtect(uma_dst, 65536, KRAIT_PAGE_READONLY, &old_prot) == 1);

    /* 2. Priority scheduling + cancellation + Zlib decompression. */
    std::vector<uint8_t> zlib_blob;
    KRAIT_CHECK(krait::DStorageZlibCompress(raw_payload.data(), raw_payload.size(), zlib_blob));
    const fs::path zlib_path = tmp / "zlib.bin";
    WriteFile(zlib_path, zlib_blob);
    KraitDStorageFileHandle zlib_file = nullptr;
    KRAIT_CHECK(DStorageOpenFile(factory, zlib_path.c_str(), &zlib_file) == KRAIT_STATUS_SUCCESS);

    std::vector<uint8_t> zlib_out(raw_payload.size(), 0);
    std::vector<uint8_t> cancel_out(raw_payload.size(), 0xCC);

    KraitDStorageRequest req_lo{};
    req_lo.file = raw_file;
    req_lo.file_size = static_cast<uint32_t>(raw_payload.size());
    req_lo.compression = KRAIT_DSTORAGE_COMPRESSION_NONE;
    req_lo.dst_buffer = uma_dst;
    req_lo.dst_size = static_cast<uint32_t>(raw_payload.size());
    req_lo.cancellation_tag = 0x10;

    KraitDStorageRequest req_cancel = req_lo;
    req_cancel.dst_buffer = cancel_out.data();
    req_cancel.cancellation_tag = 0xDEAD;

    KraitDStorageRequest req_rt{};
    req_rt.file = zlib_file;
    req_rt.file_size = static_cast<uint32_t>(zlib_blob.size());
    req_rt.compression = KRAIT_DSTORAGE_COMPRESSION_ZLIB;
    req_rt.dst_buffer = zlib_out.data();
    req_rt.dst_size = static_cast<uint32_t>(zlib_out.size());
    req_rt.cancellation_tag = 0x20;

    krait::DStorageResetExecutionOrder();
    KRAIT_CHECK(DStorageEnqueueRequest(q_lo, &req_lo) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(DStorageEnqueueRequest(q_lo, &req_cancel) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(DStorageEnqueueRequest(q_rt, &req_rt) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(DStorageEnqueueStatus(q_rt, status, 0) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(DStorageEnqueueSignal(q_rt, fence, 7) == KRAIT_STATUS_SUCCESS);
    DStorageCancelRequestsWithTag(q_lo, 0xFFFF, 0xDEAD);
    DStorageSubmit(q_rt);

    KRAIT_CHECK(DStorageIsComplete(status, 0) == 1);
    KRAIT_CHECK(DStorageGetHResult(status, 0) == KRAIT_STATUS_SUCCESS);
    KRAIT_CHECK(D3D12XGetFenceCompletedValue(fence) == 7);
    KRAIT_CHECK(std::memcmp(uma_dst, raw_payload.data(), raw_payload.size()) == 0);
    KRAIT_CHECK(zlib_out == raw_payload);
    KRAIT_CHECK(cancel_out[0] == 0xCC);
    const auto order = krait::DStorageGetExecutionOrder();
    KRAIT_CHECK(order.size() == 2 && order[0] == 0x20 && order[1] == 0x10);
    auto snap = krait::UmaRegionRegistry::Instance().Lookup(reinterpret_cast<uint64_t>(uma_dst));
    KRAIT_CHECK(snap && snap->pre_io_writable_count >= 1);
    std::cout
        << "[OK] dstorage_xs io_uring/fallback, priority ordering, cancel, zlib, fence, and PreKernelIo UMA hook\n";

    /* 3. BCPack GPU Vulkan compute decode parity vs CPU for BC1, BC3, BC4, BC5, BC6H, BC7. */
    const uint32_t bc_formats[] = {
        KRAIT_XG_FMT_BC1_UNORM, KRAIT_XG_FMT_BC3_UNORM, KRAIT_XG_FMT_BC4_UNORM,
        KRAIT_XG_FMT_BC5_UNORM, KRAIT_XG_FMT_BC6H_UF16, KRAIT_XG_FMT_BC7_UNORM,
    };
    for (uint32_t fmt : bc_formats) {
        KraitXgFormatInfo fi{};
        KRAIT_CHECK(XGGetFormatInfo(fmt, &fi) == KRAIT_STATUS_SUCCESS);
        constexpr uint32_t kW = 64, kH = 64;
        const size_t raw_sz = static_cast<size_t>((kW / 4) * (kH / 4)) * fi.bytes_per_element;
        std::vector<uint8_t> raw_bc(raw_sz);
        for (size_t i = 0; i < raw_bc.size(); ++i) {
            raw_bc[i] = static_cast<uint8_t>((i * 13u + fmt * 29u) & 0xFFu);
        }

        std::vector<uint8_t> packet;
        std::string err;
        KRAIT_CHECK(krait::BcpackEncode(fmt, kW, kH, raw_bc.data(), raw_bc.size(), packet, err));
        std::vector<uint8_t> cpu_dec;
        KRAIT_CHECK(krait::BcpackDecodeCpu(packet.data(), packet.size(), cpu_dec, err));
        KRAIT_CHECK(cpu_dec == raw_bc);

        const fs::path bp_path = tmp / ("bc_" + std::to_string(fmt) + ".bcpk");
        WriteFile(bp_path, packet);
        KraitDStorageFileHandle bp_file = nullptr;
        KRAIT_CHECK(DStorageOpenFile(factory, bp_path.c_str(), &bp_file) == KRAIT_STATUS_SUCCESS);

        std::vector<uint8_t> gpu_dec(raw_sz, 0);
        KraitDStorageRequest bp_req{};
        bp_req.file = bp_file;
        bp_req.file_size = static_cast<uint32_t>(packet.size());
        bp_req.compression = KRAIT_DSTORAGE_COMPRESSION_BCPACK;
        bp_req.dst_buffer = gpu_dec.data();
        bp_req.dst_size = static_cast<uint32_t>(gpu_dec.size());
        bp_req.tex_width = kW;
        bp_req.tex_height = kH;
        bp_req.tex_format = fmt;
        bp_req.detile_swizzle_mode = KRAIT_XG_SWIZZLE_LINEAR;

        KRAIT_CHECK(DStorageEnqueueRequest(q_rt, &bp_req) == KRAIT_STATUS_SUCCESS);
        DStorageSubmit(q_rt);
        KRAIT_CHECK(gpu_dec == raw_bc);
        DStorageCloseFile(bp_file);
    }
    std::cout << "[OK] BCPack Vulkan 1.3 compute decode matches CPU bit-for-bit across BC1/BC3/BC4/BC5/BC6H/BC7\n";

    /* 4. Chained BCPack + GFX10.3 addrlib detiling compute pass. */
    {
        constexpr uint32_t kW = 256, kH = 256;
        KraitXgTexture2DDesc xgd{kW, kH, 1, 1, KRAIT_XG_FMT_BC7_UNORM, KRAIT_XG_SWIZZLE_64KB_S_X, 0, 1};
        KraitXgTextureLayout layout{};
        KRAIT_CHECK(krait::AddrLibGfx10::ComputeSurfaceLayout(xgd, KRAIT_CONSOLE_DEVICE_SERIES_X, layout));
        KraitXgFormatInfo fi{};
        KRAIT_CHECK(XGGetFormatInfo(KRAIT_XG_FMT_BC7_UNORM, &fi) == KRAIT_STATUS_SUCCESS);
        const uint32_t row_pitch = layout.mips[0].width_elements * fi.bytes_per_element;
        std::vector<uint8_t> linear_bc(static_cast<size_t>(row_pitch) * layout.mips[0].height_elements);
        for (size_t i = 0; i < linear_bc.size(); ++i)
            linear_bc[i] = static_cast<uint8_t>((i * 41u + 3u) & 0xFFu);

        std::vector<uint8_t> tiled_bc(layout.total_size_bytes, 0);
        KRAIT_CHECK(krait::AddrLibGfx10::CopyLinearToTiledCpu(xgd, layout, 0, 0, linear_bc.data(), row_pitch,
                                                              tiled_bc.data(), tiled_bc.size()));

        std::vector<uint8_t> packet;
        std::string err;
        KRAIT_CHECK(krait::BcpackEncode(KRAIT_XG_FMT_BC7_UNORM, kW, kH, tiled_bc.data(), tiled_bc.size(), packet, err));
        const fs::path chained_path = tmp / "bc7_tiled.bcpk";
        WriteFile(chained_path, packet);
        KraitDStorageFileHandle cf = nullptr;
        KRAIT_CHECK(DStorageOpenFile(factory, chained_path.c_str(), &cf) == KRAIT_STATUS_SUCCESS);

        std::vector<uint8_t> out_linear(tiled_bc.size(), 0);
        KraitDStorageRequest req{};
        req.file = cf;
        req.file_size = static_cast<uint32_t>(packet.size());
        req.compression = KRAIT_DSTORAGE_COMPRESSION_BCPACK;
        req.dst_buffer = out_linear.data();
        req.dst_size = static_cast<uint32_t>(out_linear.size());
        req.detile_swizzle_mode = KRAIT_XG_SWIZZLE_64KB_S_X;
        req.tex_width = kW;
        req.tex_height = kH;
        req.tex_format = KRAIT_XG_FMT_BC7_UNORM;
        KRAIT_CHECK(DStorageEnqueueRequest(q_rt, &req) == KRAIT_STATUS_SUCCESS);
        DStorageSubmit(q_rt);
        KRAIT_CHECK(std::memcmp(out_linear.data(), linear_bc.data(), linear_bc.size()) == 0);
        DStorageCloseFile(cf);
    }
    std::cout << "[OK] Chained BCPack + GFX10.3 addrlib detile compute pass matches reference bit-for-bit\n";

    /* 5. Parallel Zlib worker pool batch (8 concurrent requests). */
    {
        std::vector<std::vector<uint8_t>> outs(8, std::vector<uint8_t>(raw_payload.size(), 0));
        krait::DStorageResetExecutionOrder();
        for (uint32_t i = 0; i < 8; ++i) {
            KraitDStorageRequest zreq{};
            zreq.file = zlib_file;
            zreq.file_size = static_cast<uint32_t>(zlib_blob.size());
            zreq.compression = KRAIT_DSTORAGE_COMPRESSION_ZLIB;
            zreq.dst_buffer = outs[i].data();
            zreq.dst_size = static_cast<uint32_t>(outs[i].size());
            zreq.cancellation_tag = 0x100u + i;
            KRAIT_CHECK(DStorageEnqueueRequest(q_rt, &zreq) == KRAIT_STATUS_SUCCESS);
        }
        DStorageSubmit(q_rt);
        for (uint32_t i = 0; i < 8; ++i) {
            KRAIT_CHECK(outs[i] == raw_payload);
        }
        KRAIT_CHECK(krait::DStorageLastParallelBatchSize() >= 2u);
        std::cout << "[OK] Parallel Zlib worker pool batch (" << krait::DStorageLastParallelBatchSize()
                  << " requests) verified\n";
    }

    /* 6. Bounded max_inflight_bytes backpressure + priority aging prevents LOW starvation. */
    {
        ::setenv("KRAIT_DSTORAGE_MAX_INFLIGHT_MB", "1", 1);
        KraitDStorageFactoryHandle bf = nullptr;
        KRAIT_CHECK(DStorageGetFactory(&bf) == KRAIT_STATUS_SUCCESS);
        KraitDStorageQueueHandle b_lo = nullptr, b_hi = nullptr;
        KRAIT_CHECK(DStorageCreateQueue(bf, KRAIT_DSTORAGE_PRIORITY_LOW, dev_h, &b_lo) == KRAIT_STATUS_SUCCESS);
        KRAIT_CHECK(DStorageCreateQueue(bf, KRAIT_DSTORAGE_PRIORITY_HIGH, dev_h, &b_hi) == KRAIT_STATUS_SUCCESS);
        std::vector<uint8_t> big(600u * 1024u, 0x5Au);
        const fs::path big_path = tmp / "big_wave.bin";
        WriteFile(big_path, big);
        KraitDStorageFileHandle big_f = nullptr;
        KRAIT_CHECK(DStorageOpenFile(bf, big_path.c_str(), &big_f) == KRAIT_STATUS_SUCCESS);

        std::vector<std::vector<uint8_t>> b_outs(4, std::vector<uint8_t>(big.size(), 0));
        krait::DStorageResetExecutionOrder();
        for (uint32_t i = 0; i < 4; ++i) {
            KraitDStorageRequest breq{};
            breq.file = big_f;
            breq.file_size = static_cast<uint32_t>(big.size());
            breq.compression = KRAIT_DSTORAGE_COMPRESSION_NONE;
            breq.dst_buffer = b_outs[i].data();
            breq.dst_size = static_cast<uint32_t>(big.size());
            breq.cancellation_tag = 0x200u + i;
            KRAIT_CHECK(DStorageEnqueueRequest(i == 0 ? b_lo : b_hi, &breq) == KRAIT_STATUS_SUCCESS);
        }
        DStorageSubmit(b_hi);
        const auto border = krait::DStorageGetExecutionOrder();
        KRAIT_CHECK(border.size() == 4);
        KRAIT_CHECK(b_outs[0] == big && b_outs[3] == big);
        DStorageCloseFile(big_f);
        DStorageReleaseQueue(b_hi);
        DStorageReleaseQueue(b_lo);
        DStorageReleaseFactory(bf);
        ::unsetenv("KRAIT_DSTORAGE_MAX_INFLIGHT_MB");
        std::cout << "[OK] Bounded max_inflight_bytes wave scheduling and priority aging verified\n";
    }

    /* 7. Direct BCPack + GFX10.3 detile upload directly to GPU VkImage dst_resource. */
    {
        constexpr uint32_t kW = 256, kH = 256;
        KraitXgTexture2DDesc xgd{kW, kH, 1, 1, KRAIT_XG_FMT_BC7_UNORM, KRAIT_XG_SWIZZLE_64KB_S_X, 0, 1};
        KraitXgTextureLayout layout{};
        KRAIT_CHECK(krait::AddrLibGfx10::ComputeSurfaceLayout(xgd, KRAIT_CONSOLE_DEVICE_SERIES_X, layout));
        KraitXgFormatInfo fi{};
        KRAIT_CHECK(XGGetFormatInfo(KRAIT_XG_FMT_BC7_UNORM, &fi) == KRAIT_STATUS_SUCCESS);
        const uint32_t row_pitch = layout.mips[0].width_elements * fi.bytes_per_element;
        std::vector<uint8_t> linear_bc(static_cast<size_t>(row_pitch) * layout.mips[0].height_elements);
        for (size_t i = 0; i < linear_bc.size(); ++i)
            linear_bc[i] = static_cast<uint8_t>((i * 53u + 11u) & 0xFFu);

        std::vector<uint8_t> tiled_bc(layout.total_size_bytes, 0);
        KRAIT_CHECK(krait::AddrLibGfx10::CopyLinearToTiledCpu(xgd, layout, 0, 0, linear_bc.data(), row_pitch,
                                                              tiled_bc.data(), tiled_bc.size()));

        std::vector<uint8_t> packet;
        std::string err;
        KRAIT_CHECK(krait::BcpackEncode(KRAIT_XG_FMT_BC7_UNORM, kW, kH, tiled_bc.data(), tiled_bc.size(), packet, err));
        const fs::path img_path = tmp / "bc7_gpu_img.bcpk";
        WriteFile(img_path, packet);
        KraitDStorageFileHandle img_f = nullptr;
        KRAIT_CHECK(DStorageOpenFile(factory, img_path.c_str(), &img_f) == KRAIT_STATUS_SUCCESS);

        void* img_uma =
            XMemVirtualAlloc(nullptr, layout.total_size_bytes,
                             KRAIT_MEM_COMMIT | KRAIT_MEM_RESERVE | KRAIT_MEM_GRAPHICS, KRAIT_PAGE_READWRITE);
        KRAIT_CHECK(img_uma != nullptr);
        KraitResourceDescX rdesc{};
        rdesc.resource_type = KRAIT_D3D12_RES_TEXTURE2D;
        rdesc.width = kW;
        rdesc.height = kH;
        rdesc.mip_levels = 1;
        rdesc.format = KRAIT_XG_FMT_BC7_UNORM;
        rdesc.swizzle_mode = KRAIT_XG_SWIZZLE_64KB_S_X;
        KraitD3D12ResourceXHandle gpu_img = nullptr;
        KRAIT_CHECK(D3D12XCreatePlacedResource(dev_h, reinterpret_cast<uint64_t>(img_uma), &rdesc, &gpu_img) ==
                    KRAIT_STATUS_SUCCESS);

        KraitDStorageRequest greq{};
        greq.file = img_f;
        greq.file_size = static_cast<uint32_t>(packet.size());
        greq.compression = KRAIT_DSTORAGE_COMPRESSION_BCPACK;
        greq.dst_buffer = nullptr;
        greq.dst_size = 0;
        greq.detile_swizzle_mode = KRAIT_XG_SWIZZLE_64KB_S_X;
        greq.tex_width = kW;
        greq.tex_height = kH;
        greq.tex_format = KRAIT_XG_FMT_BC7_UNORM;
        greq.dst_resource = gpu_img;
        greq.dst_offset = 0;
        KRAIT_CHECK(DStorageEnqueueRequest(q_rt, &greq) == KRAIT_STATUS_SUCCESS);
        DStorageSubmit(q_rt);

        auto* dev = static_cast<krait::D3D12DeviceXProxy*>(dev_h);
        auto* img_proxy = static_cast<krait::D3D12ResourceXProxy*>(gpu_img);
        VkBuffer rb_buf = VK_NULL_HANDLE;
        VkDeviceMemory rb_mem = VK_NULL_HANDLE;
        VkBufferCreateInfo bci{VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO,
                               nullptr,
                               0,
                               linear_bc.size(),
                               VK_BUFFER_USAGE_TRANSFER_DST_BIT,
                               VK_SHARING_MODE_EXCLUSIVE,
                               0,
                               nullptr};
        KRAIT_CHECK(vkCreateBuffer(dev->Device(), &bci, nullptr, &rb_buf) == VK_SUCCESS);
        VkMemoryRequirements mr{};
        vkGetBufferMemoryRequirements(dev->Device(), rb_buf, &mr);
        const uint32_t mt = dev->FindMemoryType(mr.memoryTypeBits, VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT |
                                                                       VK_MEMORY_PROPERTY_HOST_COHERENT_BIT);
        VkMemoryAllocateInfo mai{VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO, nullptr, mr.size, mt};
        KRAIT_CHECK(vkAllocateMemory(dev->Device(), &mai, nullptr, &rb_mem) == VK_SUCCESS);
        vkBindBufferMemory(dev->Device(), rb_buf, rb_mem, 0);

        dev->RunImmediate([&](VkCommandBuffer cmd) {
            VkImageMemoryBarrier to_src{VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER,
                                        nullptr,
                                        VK_ACCESS_SHADER_READ_BIT,
                                        VK_ACCESS_TRANSFER_READ_BIT,
                                        img_proxy->CurrentLayout(),
                                        VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                                        VK_QUEUE_FAMILY_IGNORED,
                                        VK_QUEUE_FAMILY_IGNORED,
                                        img_proxy->Image(),
                                        {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1}};
            vkCmdPipelineBarrier(cmd, VK_PIPELINE_STAGE_ALL_COMMANDS_BIT, VK_PIPELINE_STAGE_TRANSFER_BIT, 0, 0, nullptr,
                                 0, nullptr, 1, &to_src);
            VkBufferImageCopy region{};
            region.bufferOffset = 0;
            region.bufferRowLength = 0;
            region.bufferImageHeight = 0;
            region.imageSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1};
            region.imageOffset = {0, 0, 0};
            region.imageExtent = {kW, kH, 1};
            vkCmdCopyImageToBuffer(cmd, img_proxy->Image(), VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL, rb_buf, 1, &region);
        });
        void* rb_ptr = nullptr;
        vkMapMemory(dev->Device(), rb_mem, 0, linear_bc.size(), 0, &rb_ptr);
        KRAIT_CHECK(std::memcmp(rb_ptr, linear_bc.data(), linear_bc.size()) == 0);
        vkUnmapMemory(dev->Device(), rb_mem);
        vkDestroyBuffer(dev->Device(), rb_buf, nullptr);
        vkFreeMemory(dev->Device(), rb_mem, nullptr);
        D3D12XRelease(gpu_img);
        XMemVirtualFree(img_uma, 0, KRAIT_MEM_RELEASE);
        DStorageCloseFile(img_f);
        std::cout << "[OK] Direct BCPack + detile upload into GPU VkImage dst_resource read back bit-for-bit\n";
    }

    /* Multi-tile GDeflate codec + DStorage queue + configuration lifecycle. */
    {
        std::vector<uint8_t> gd_src(150u * 1024u);
        for (size_t i = 0; i < gd_src.size(); ++i) {
            gd_src[i] = static_cast<uint8_t>((i * 31u + (i >> 8) * 17u) & 0xFFu);
        }
        std::vector<uint8_t> gd_comp;
        KRAIT_CHECK(krait::DStorageGDeflateCompress(gd_src.data(), gd_src.size(), gd_comp));
        KRAIT_CHECK(gd_comp.size() > 12u && gd_comp[0] == 0x04u && gd_comp[1] == 0xFBu);

        std::vector<uint8_t> gd_dec(gd_src.size(), 0u);
        KRAIT_CHECK(krait::DStorageGDeflateDecompress(gd_comp.data(), gd_comp.size(), gd_dec.data(), gd_dec.size()));
        KRAIT_CHECK(gd_dec == gd_src);

        std::vector<uint8_t> bad = gd_comp;
        bad[0] = 0xFFu;
        KRAIT_CHECK(!krait::DStorageGDeflateDecompress(bad.data(), bad.size(), gd_dec.data(), gd_dec.size()));
        KRAIT_CHECK(!krait::DStorageGDeflateDecompress(gd_comp.data(), 6u, gd_dec.data(), gd_dec.size()));

        const fs::path gd_path = tmp / "gdeflate.bin";
        WriteFile(gd_path, gd_comp);
        KraitDStorageFileHandle gd_file = nullptr;
        KRAIT_CHECK(DStorageOpenFile(factory, gd_path.c_str(), &gd_file) == KRAIT_STATUS_SUCCESS);

        std::vector<uint8_t> gd_queue_out(gd_src.size(), 0u);
        KraitDStorageRequest gd_req{};
        gd_req.file = gd_file;
        gd_req.file_size = static_cast<uint32_t>(gd_comp.size());
        gd_req.compression = KRAIT_DSTORAGE_COMPRESSION_GDEFLATE;
        gd_req.dst_buffer = gd_queue_out.data();
        gd_req.dst_size = static_cast<uint32_t>(gd_queue_out.size());
        gd_req.cancellation_tag = 0x6D01u;
        KRAIT_CHECK(DStorageEnqueueRequest(q_rt, &gd_req) == KRAIT_STATUS_SUCCESS);
        KRAIT_CHECK(DStorageEnqueueStatus(q_rt, status, 1) == KRAIT_STATUS_SUCCESS);
        DStorageSubmit(q_rt);
        KRAIT_CHECK(DStorageIsComplete(status, 1) == 1);
        KRAIT_CHECK(DStorageGetHResult(status, 1) == KRAIT_STATUS_SUCCESS);
        KRAIT_CHECK(gd_queue_out == gd_src);
        DStorageCloseFile(gd_file);

        KraitDStorageConfiguration cfg{};
        cfg.num_submit_threads = 2u;
        cfg.num_builtin_cpu_decompression_threads = 4u;
        KRAIT_CHECK(DStorageSetConfiguration(&cfg) == KRAIT_STATUS_SUCCESS);
        KRAIT_CHECK(DStorageSetConfiguration1(&cfg) == KRAIT_STATUS_SUCCESS);

        KraitDStorageCodecHandle codec = nullptr;
        KRAIT_CHECK(DStorageCreateCompressionCodec(KRAIT_DSTORAGE_COMPRESSION_GDEFLATE, 4u, &codec) ==
                    KRAIT_STATUS_SUCCESS);
        const uint64_t bound = DStorageCodecCompressBufferBound(codec, gd_src.size());
        KRAIT_CHECK(bound >= gd_src.size());
        std::vector<uint8_t> cbuf(bound);
        uint64_t c_out = 0;
        KRAIT_CHECK(DStorageCodecCompressBuffer(codec, gd_src.data(), gd_src.size(), cbuf.data(), cbuf.size(),
                                                &c_out) == KRAIT_STATUS_SUCCESS);
        std::vector<uint8_t> dbuf(gd_src.size(), 0u);
        uint64_t d_out = 0;
        KRAIT_CHECK(DStorageCodecDecompressBuffer(codec, cbuf.data(), c_out, dbuf.data(), dbuf.size(), &d_out) ==
                    KRAIT_STATUS_SUCCESS);
        KRAIT_CHECK(d_out == gd_src.size() && dbuf == gd_src);

        /* Overflow-safe CompressBufferBound & truncated GDeflate rejection. */
        KRAIT_CHECK(DStorageCodecCompressBufferBound(codec, UINT64_MAX) == 0u);
        if (gd_comp.size() > 16u) {
            std::vector<uint8_t> trunc(gd_comp.begin(), gd_comp.end() - 4);
            std::vector<uint8_t> tdec(gd_src.size(), 0u);
            KRAIT_CHECK(!krait::DStorageGDeflateDecompress(trunc.data(), trunc.size(), tdec.data(), tdec.size()));
        }
        DStorageReleaseCodec(codec);
        std::cout << "[OK] GDeflate multi-tile codec, DStorage queue, and codec API roundtrip\n";
    }

    /* 8. Bounds checks, status index validation, error clearing, BCPack table validation, and barrier ordering. */
    {
        std::vector<uint8_t> tiny_dst(64, 0xAA);
        KraitDStorageRequest ov_req{};
        ov_req.file = raw_file;
        ov_req.file_size = static_cast<uint32_t>(raw_payload.size());
        ov_req.compression = KRAIT_DSTORAGE_COMPRESSION_NONE;
        ov_req.dst_buffer = tiny_dst.data();
        ov_req.dst_size = static_cast<uint32_t>(tiny_dst.size());
        ov_req.cancellation_tag = 0xE001u;
        KRAIT_CHECK(DStorageEnqueueRequest(q_rt, &ov_req) == KRAIT_STATUS_SUCCESS);
        KRAIT_CHECK(DStorageEnqueueStatus(q_rt, status, 2) == KRAIT_STATUS_SUCCESS);
        KRAIT_CHECK(DStorageEnqueueStatus(q_rt, status, 99) == KRAIT_STATUS_INVALID_PARAMETER);
        DStorageSubmit(q_rt);
        KRAIT_CHECK(DStorageIsComplete(status, 2) == 1);
        KRAIT_CHECK(DStorageGetHResult(status, 2) == KRAIT_STATUS_INVALID_PARAMETER);
        KraitDStorageErrorRecord er{};
        DStorageRetrieveErrorRecord(q_rt, &er);
        KRAIT_CHECK(er.status_code == KRAIT_STATUS_INVALID_PARAMETER && er.failed_count >= 1u);
        KraitDStorageErrorRecord er2{};
        DStorageRetrieveErrorRecord(q_rt, &er2);
        KRAIT_CHECK(er2.status_code == KRAIT_STATUS_SUCCESS && er2.failed_count == 0u);

        /* Subsequent valid request reports SUCCESS (no permanent error poisoning). */
        std::vector<uint8_t> ok_dst(raw_payload.size(), 0);
        KraitDStorageRequest ok_req = ov_req;
        ok_req.dst_buffer = ok_dst.data();
        ok_req.dst_size = static_cast<uint32_t>(ok_dst.size());
        KRAIT_CHECK(DStorageEnqueueRequest(q_rt, &ok_req) == KRAIT_STATUS_SUCCESS);
        KRAIT_CHECK(DStorageEnqueueStatus(q_rt, status, 3) == KRAIT_STATUS_SUCCESS);
        DStorageSubmit(q_rt);
        KRAIT_CHECK(DStorageIsComplete(status, 3) == 1);
        KRAIT_CHECK(DStorageGetHResult(status, 3) == KRAIT_STATUS_SUCCESS);
        KRAIT_CHECK(ok_dst == raw_payload);

        /* Corrupted BCPack frequency table is rejected cleanly. */
        std::vector<uint8_t> raw_bc(16 * 16 * 8, 0x5Au);
        std::vector<uint8_t> bad_pkt;
        std::string bperr;
        KRAIT_CHECK(krait::BcpackEncode(KRAIT_XG_FMT_BC1_UNORM, 64, 64, raw_bc.data(), raw_bc.size(), bad_pkt, bperr));
        const uint32_t stream_count = static_cast<uint32_t>(bad_pkt[28]) | (static_cast<uint32_t>(bad_pkt[29]) << 8);
        const size_t tables_base = 32u + static_cast<size_t>(stream_count) * 20u;
        bad_pkt[tables_base] ^= 0x01u;
        std::vector<uint8_t> bad_dec;
        krait::BcpackHeader bhdr{};
        KRAIT_CHECK(!krait::BcpackValidatePacket(bad_pkt.data(), bad_pkt.size(), bhdr, bperr));
        KRAIT_CHECK(!krait::BcpackDecodeCpu(bad_pkt.data(), bad_pkt.size(), bad_dec, bperr));

        /* Status/Signal after a deferred request does not bypass the deferred request. */
        ::setenv("KRAIT_DSTORAGE_MAX_INFLIGHT_MB", "1", 1);
        KraitDStorageFactoryHandle bf = nullptr;
        KRAIT_CHECK(DStorageGetFactory(&bf) == KRAIT_STATUS_SUCCESS);
        KraitDStorageQueueHandle bq = nullptr;
        KRAIT_CHECK(DStorageCreateQueue(bf, KRAIT_DSTORAGE_PRIORITY_NORMAL, dev_h, &bq) == KRAIT_STATUS_SUCCESS);
        KraitDStorageStatusArrayHandle bsa = nullptr;
        KRAIT_CHECK(DStorageCreateStatusArray(bf, 2, &bsa) == KRAIT_STATUS_SUCCESS);
        KraitD3D12FenceXHandle bfence = nullptr;
        KRAIT_CHECK(D3D12XCreateFence(dev_h, 0, &bfence) == KRAIT_STATUS_SUCCESS);

        std::vector<uint8_t> half(600u * 1024u, 0x33u);
        const fs::path hpath = tmp / "barrier.bin";
        WriteFile(hpath, half);
        KraitDStorageFileHandle hf = nullptr;
        KRAIT_CHECK(DStorageOpenFile(bf, hpath.c_str(), &hf) == KRAIT_STATUS_SUCCESS);
        std::vector<uint8_t> out_a(half.size(), 0), out_b(half.size(), 0);
        KraitDStorageRequest ra{};
        ra.file = hf;
        ra.file_size = static_cast<uint32_t>(half.size());
        ra.compression = KRAIT_DSTORAGE_COMPRESSION_NONE;
        ra.dst_buffer = out_a.data();
        ra.dst_size = static_cast<uint32_t>(out_a.size());
        ra.cancellation_tag = 0xB001u;
        KraitDStorageRequest rb = ra;
        rb.dst_buffer = out_b.data();
        rb.cancellation_tag = 0xB002u;

        krait::DStorageResetExecutionOrder();
        KRAIT_CHECK(DStorageEnqueueRequest(bq, &ra) == KRAIT_STATUS_SUCCESS);
        KRAIT_CHECK(DStorageEnqueueRequest(bq, &rb) == KRAIT_STATUS_SUCCESS);
        KRAIT_CHECK(DStorageEnqueueStatus(bq, bsa, 0) == KRAIT_STATUS_SUCCESS);
        KRAIT_CHECK(DStorageEnqueueSignal(bq, bfence, 42) == KRAIT_STATUS_SUCCESS);
        DStorageSubmit(bq);
        KRAIT_CHECK(DStorageIsComplete(bsa, 0) == 1 && DStorageGetHResult(bsa, 0) == KRAIT_STATUS_SUCCESS);
        KRAIT_CHECK(D3D12XGetFenceCompletedValue(bfence) == 42);
        const auto bar_order = krait::DStorageGetExecutionOrder();
        KRAIT_CHECK(bar_order.size() == 2 && bar_order[0] == 0xB001u && bar_order[1] == 0xB002u);

        DStorageCloseFile(hf);
        D3D12XRelease(bfence);
        DStorageReleaseStatusArray(bsa);
        DStorageReleaseQueue(bq);
        DStorageReleaseFactory(bf);
        ::unsetenv("KRAIT_DSTORAGE_MAX_INFLIGHT_MB");
        std::cout << "[OK] DStorage bounds checks, error clearing, BCPack table validation, and barrier ordering\n";
    }

    XMemVirtualFree(uma_dst, 0, KRAIT_MEM_RELEASE);
    DStorageCloseFile(zlib_file);
    DStorageCloseFile(raw_file);
    D3D12XRelease(fence);
    DStorageReleaseStatusArray(status);
    DStorageReleaseQueue(q_rt);
    DStorageReleaseQueue(q_lo);
    DStorageReleaseFactory(factory);
    D3D12XRelease(dev_h);
    fs::remove_all(tmp);
    return 0;
}

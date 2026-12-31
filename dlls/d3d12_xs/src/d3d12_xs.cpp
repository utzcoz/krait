// SPDX-License-Identifier: GPL-3.0-only
#include "krait/d3d12_xs.hpp"

#include <algorithm>
#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <functional>
#include <limits>
#include <set>
#include <thread>

#include "krait/log.hpp"
#include "krait/telemetry.hpp"
#include "krait/xmem.hpp"
#include "present_quad_frag_spv.hpp"
#include "present_quad_vert_spv.hpp"

extern "C" {
const struct KraitGuid KRAIT_IID_IUnknown = {
    0x00000000, 0x0000, 0x0000, {0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46}};
const struct KraitGuid KRAIT_IID_ID3D12DeviceX = {
    0x4B524101, 0x12D3, 0x4001, {0xA0, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01}};
const struct KraitGuid KRAIT_IID_ID3D12CommandQueueX = {
    0x4B524102, 0x12D3, 0x4002, {0xA0, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x02}};
const struct KraitGuid KRAIT_IID_ID3D12GraphicsCommandListX = {
    0x4B524103, 0x12D3, 0x4003, {0xA0, 0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x03}};
const struct KraitGuid KRAIT_IID_ID3D12ResourceX = {
    0x4B524104, 0x12D3, 0x4004, {0xA0, 0x04, 0x00, 0x00, 0x00, 0x00, 0x00, 0x04}};
const struct KraitGuid KRAIT_IID_ID3D12FenceX = {
    0x4B524105, 0x12D3, 0x4005, {0xA0, 0x05, 0x00, 0x00, 0x00, 0x00, 0x00, 0x05}};
const struct KraitGuid KRAIT_IID_ID3D12PipelineStateX = {
    0x4B524106, 0x12D3, 0x4006, {0xA0, 0x06, 0x00, 0x00, 0x00, 0x00, 0x00, 0x06}};
}

namespace krait {

namespace {

uint64_t NowNs() {
    using namespace std::chrono;
    return static_cast<uint64_t>(duration_cast<nanoseconds>(steady_clock::now().time_since_epoch()).count());
}

std::mutex g_pix_cmd_mutex;
D3D12GraphicsCommandListXProxy* g_pix_active_cmd = nullptr;

void PixLabelTrampoline(int kind, const char* label, uint32_t color) {
    std::lock_guard<std::mutex> lock(g_pix_cmd_mutex);
    if (g_pix_active_cmd) {
        g_pix_active_cmd->SetDebugLabel(kind, label, color);
    }
}

struct PresentPushConstants {
    float tint[4];
};

} // namespace

std::string GuidToString(const KraitGuid& g) {
    char buf[64]{};
    std::snprintf(buf, sizeof(buf), "{%08X-%04X-%04X-%02X%02X-%02X%02X%02X%02X%02X%02X}", g.data1, g.data2, g.data3,
                  g.data4[0], g.data4[1], g.data4[2], g.data4[3], g.data4[4], g.data4[5], g.data4[6], g.data4[7]);
    return buf;
}

bool GuidEquals(const KraitGuid& a, const KraitGuid& b) {
    return a.data1 == b.data1 && a.data2 == b.data2 && a.data3 == b.data3 &&
           std::memcmp(a.data4, b.data4, sizeof(a.data4)) == 0;
}

KraitRuntimeStats& KraitRuntimeStats::Instance() {
    static KraitRuntimeStats inst;
    return inst;
}

void KraitRuntimeStats::RecordFrameTimeMs(double ms) {
    std::lock_guard<std::mutex> lock(mutex_);
    frames_presented_ += 1;
    if (frame_times_ms_.size() < 4096) {
        frame_times_ms_.push_back(ms);
    } else {
        frame_times_ms_[frames_presented_ % 4096] = ms;
    }
}

void KraitRuntimeStats::RecordShaderCacheHit() {
    std::lock_guard<std::mutex> lock(mutex_);
    shader_cache_hits_ += 1;
}

void KraitRuntimeStats::RecordShaderCacheMiss() {
    std::lock_guard<std::mutex> lock(mutex_);
    shader_cache_misses_ += 1;
}

void KraitRuntimeStats::RecordHlslCompileMs(double ms) {
    std::lock_guard<std::mutex> lock(mutex_);
    hlsl_compile_ms_ += ms;
}

void KraitRuntimeStats::RecordSpirvCompileMs(double ms) {
    std::lock_guard<std::mutex> lock(mutex_);
    spirv_compile_ms_ += ms;
}

void KraitRuntimeStats::RecordDstorageBytes(uint64_t bytes) {
    std::lock_guard<std::mutex> lock(mutex_);
    dstorage_bytes_read_ += bytes;
}

void KraitRuntimeStats::SetUmaSnapshot(uint64_t upload_bytes, uint64_t readback_bytes, uint64_t fault_count) {
    std::lock_guard<std::mutex> lock(mutex_);
    uma_upload_bytes_ = upload_bytes;
    uma_readback_bytes_ = readback_bytes;
    uma_fault_count_ = fault_count;
}

void KraitRuntimeStats::SetValidationErrors(uint64_t errors) {
    std::lock_guard<std::mutex> lock(mutex_);
    validation_error_count_ = errors;
}

void KraitRuntimeStats::Reset() {
    std::lock_guard<std::mutex> lock(mutex_);
    frame_times_ms_.clear();
    frames_presented_ = 0;
    shader_cache_hits_ = 0;
    shader_cache_misses_ = 0;
    hlsl_compile_ms_ = 0.0;
    spirv_compile_ms_ = 0.0;
    uma_upload_bytes_ = 0;
    uma_readback_bytes_ = 0;
    uma_fault_count_ = 0;
    dstorage_bytes_read_ = 0;
    validation_error_count_ = 0;
}

KraitRuntimeStatsSnapshot KraitRuntimeStats::Snapshot() const {
    std::lock_guard<std::mutex> lock(mutex_);
    KraitRuntimeStatsSnapshot s{};
    s.frames_presented = frames_presented_;
    s.shader_cache_hits = shader_cache_hits_;
    s.shader_cache_misses = shader_cache_misses_;
    s.hlsl_compile_ms = hlsl_compile_ms_;
    s.spirv_compile_ms = spirv_compile_ms_;
    s.uma_upload_bytes = uma_upload_bytes_;
    s.uma_readback_bytes = uma_readback_bytes_;
    s.uma_fault_count = uma_fault_count_;
    s.dstorage_bytes_read = dstorage_bytes_read_;
    s.validation_error_count = validation_error_count_;

    if (!frame_times_ms_.empty()) {
        std::vector<double> sorted = frame_times_ms_;
        std::sort(sorted.begin(), sorted.end());
        s.frame_time_p50_ms = sorted[sorted.size() / 2];
        const size_t idx99 = std::min(sorted.size() - 1, (sorted.size() * 99) / 100);
        s.frame_time_p99_ms = sorted[idx99];
    }
    return s;
}

bool KraitRuntimeStats::ExportToFile(const std::string& path) const {
    const KraitRuntimeStatsSnapshot s = Snapshot();
    std::ofstream out(path);
    if (!out) {
        return false;
    }
    if (path.size() >= 4 && path.substr(path.size() - 4) == ".csv") {
        out << "frames_presented,frame_time_p50_ms,frame_time_p99_ms,shader_cache_hits,shader_cache_misses,"
               "hlsl_compile_ms,spirv_compile_ms,uma_upload_bytes,uma_readback_bytes,uma_fault_count,"
               "dstorage_bytes_read,validation_error_count\n";
        out << s.frames_presented << ',' << s.frame_time_p50_ms << ',' << s.frame_time_p99_ms << ','
            << s.shader_cache_hits << ',' << s.shader_cache_misses << ',' << s.hlsl_compile_ms << ','
            << s.spirv_compile_ms << ',' << s.uma_upload_bytes << ',' << s.uma_readback_bytes << ','
            << s.uma_fault_count << ',' << s.dstorage_bytes_read << ',' << s.validation_error_count << '\n';
    } else {
        out << "{\n"
            << "  \"frames_presented\": " << s.frames_presented << ",\n"
            << "  \"frame_time_p50_ms\": " << s.frame_time_p50_ms << ",\n"
            << "  \"frame_time_p99_ms\": " << s.frame_time_p99_ms << ",\n"
            << "  \"shader_cache_hits\": " << s.shader_cache_hits << ",\n"
            << "  \"shader_cache_misses\": " << s.shader_cache_misses << ",\n"
            << "  \"hlsl_compile_ms\": " << s.hlsl_compile_ms << ",\n"
            << "  \"spirv_compile_ms\": " << s.spirv_compile_ms << ",\n"
            << "  \"uma_upload_bytes\": " << s.uma_upload_bytes << ",\n"
            << "  \"uma_readback_bytes\": " << s.uma_readback_bytes << ",\n"
            << "  \"uma_fault_count\": " << s.uma_fault_count << ",\n"
            << "  \"dstorage_bytes_read\": " << s.dstorage_bytes_read << ",\n"
            << "  \"validation_error_count\": " << s.validation_error_count << "\n"
            << "}\n";
    }
    return out.good();
}

void KraitRuntimeStats::LogSummaryIfEnabled() const {
    const char* stats_env = std::getenv("KRAIT_STATS");
    const char* file_env = std::getenv("KRAIT_STATS_FILE");
    if (file_env && file_env[0] != '\0') {
        ExportToFile(file_env);
    }
    if (stats_env && std::strcmp(stats_env, "1") == 0) {
        const KraitRuntimeStatsSnapshot s = Snapshot();
        std::fprintf(
            stderr,
            "[krait-stats] frames=%llu p50=%.3fms p99=%.3fms cache_hit=%llu cache_miss=%llu "
            "hlsl=%.3fms spirv=%.3fms uma_up=%lluB uma_rb=%lluB faults=%llu dstorage=%lluB val_err=%llu\n",
            static_cast<unsigned long long>(s.frames_presented), s.frame_time_p50_ms, s.frame_time_p99_ms,
            static_cast<unsigned long long>(s.shader_cache_hits),
            static_cast<unsigned long long>(s.shader_cache_misses), s.hlsl_compile_ms, s.spirv_compile_ms,
            static_cast<unsigned long long>(s.uma_upload_bytes), static_cast<unsigned long long>(s.uma_readback_bytes),
            static_cast<unsigned long long>(s.uma_fault_count), static_cast<unsigned long long>(s.dstorage_bytes_read),
            static_cast<unsigned long long>(s.validation_error_count));
    }
}

uint32_t ComProxyBase::AddRef() {
    return ref_count_.fetch_add(1, std::memory_order_relaxed) + 1;
}

uint32_t ComProxyBase::Release() {
    const uint32_t rem = ref_count_.fetch_sub(1, std::memory_order_acq_rel) - 1;
    if (rem == 0) {
        delete this;
    }
    return rem;
}

int32_t ComProxyBase::QueryInterface(const KraitGuid& iid, void** out_iface) {
    if (!out_iface) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_iface = nullptr;
    if (GuidEquals(iid, KRAIT_IID_IUnknown)) {
        AddRef();
        *out_iface = this;
        return KRAIT_STATUS_SUCCESS;
    }
    KraitLogger::Instance().Log(LogChannel::D3d12xs, LogLevel::Warn,
                                "unknown QueryInterface GUID: " + GuidToString(iid));
    return KRAIT_E_NOINTERFACE;
}

D3D12ResourceXProxy::D3D12ResourceXProxy(D3D12DeviceXProxy* device, uint64_t gpu_va, const KraitResourceDescX& desc)
    : ComProxyBase(ComProxyKind::Resource), device_(device), gpu_va_(gpu_va), desc_(desc) {
    if (device_) {
        device_->AddRef();
    }
}

D3D12ResourceXProxy::~D3D12ResourceXProxy() {
    if (device_ && device_->Device() != VK_NULL_HANDLE) {
        VkDevice dev = device_->Device();
        if (vk_image_view_ != VK_NULL_HANDLE) {
            vkDestroyImageView(dev, vk_image_view_, nullptr);
        }
        if (vk_image_ != VK_NULL_HANDLE) {
            vkDestroyImage(dev, vk_image_, nullptr);
        }
        if (vk_image_mem_ != VK_NULL_HANDLE) {
            vkFreeMemory(dev, vk_image_mem_, nullptr);
        }
    }
    if (device_) {
        device_->Release();
        device_ = nullptr;
    }
}

int32_t D3D12ResourceXProxy::QueryInterface(const KraitGuid& iid, void** out_iface) {
    if (out_iface && GuidEquals(iid, KRAIT_IID_ID3D12ResourceX)) {
        AddRef();
        *out_iface = this;
        return KRAIT_STATUS_SUCCESS;
    }
    return ComProxyBase::QueryInterface(iid, out_iface);
}

void D3D12ResourceXProxy::BindBuffer(VkBuffer buf, uint64_t offset, uint64_t size, VkDeviceAddress addr) {
    vk_buffer_ = buf;
    buffer_offset_ = offset;
    buffer_size_ = size;
    vk_device_addr_ = addr;
}

void D3D12ResourceXProxy::BindImage(VkImage img, VkDeviceMemory mem, VkImageView view, VkFormat fmt) {
    vk_image_ = img;
    vk_image_mem_ = mem;
    vk_image_view_ = view;
    vk_format_ = fmt;
}

D3D12FenceXProxy::D3D12FenceXProxy(D3D12DeviceXProxy* device, uint64_t initial_value)
    : ComProxyBase(ComProxyKind::Fence), device_(device), completed_value_(initial_value),
      pending_value_(initial_value) {
    if (device_) {
        device_->AddRef();
        VkFenceCreateInfo fci{};
        fci.sType = VK_STRUCTURE_TYPE_FENCE_CREATE_INFO;
        fci.flags = VK_FENCE_CREATE_SIGNALED_BIT;
        if (vkCreateFence(device_->Device(), &fci, nullptr, &vk_fence_) != VK_SUCCESS) {
            vk_fence_ = VK_NULL_HANDLE;
        }
    }
}

D3D12FenceXProxy::~D3D12FenceXProxy() {
    if (device_ && device_->Device() != VK_NULL_HANDLE && vk_fence_ != VK_NULL_HANDLE) {
        vkDestroyFence(device_->Device(), vk_fence_, nullptr);
    }
    if (device_) {
        device_->Release();
        device_ = nullptr;
    }
}

int32_t D3D12FenceXProxy::QueryInterface(const KraitGuid& iid, void** out_iface) {
    if (out_iface && GuidEquals(iid, KRAIT_IID_ID3D12FenceX)) {
        AddRef();
        *out_iface = this;
        return KRAIT_STATUS_SUCCESS;
    }
    return ComProxyBase::QueryInterface(iid, out_iface);
}

uint64_t D3D12FenceXProxy::GetCompletedValue() const {
    if (vk_fence_ != VK_NULL_HANDLE && device_) {
        if (vkGetFenceStatus(device_->Device(), vk_fence_) == VK_SUCCESS) {
            const uint64_t pv = pending_value_.load(std::memory_order_acquire);
            if (pv > completed_value_.load(std::memory_order_relaxed)) {
                completed_value_.store(pv, std::memory_order_release);
            }
        }
    }
    return completed_value_.load(std::memory_order_acquire);
}

void D3D12FenceXProxy::RecordPendingValue(uint64_t value) {
    pending_value_.store(value, std::memory_order_release);
}

void D3D12FenceXProxy::MarkCompleted(uint64_t value) {
    uint64_t prev = completed_value_.load(std::memory_order_relaxed);
    while (value > prev && !completed_value_.compare_exchange_weak(prev, value, std::memory_order_release)) {
    }
    std::vector<std::pair<uint64_t, uint64_t>> ranges;
    {
        std::lock_guard<std::mutex> lock(mutex_);
        ranges.swap(readback_ranges_);
    }
    for (const auto& [va, sz] : ranges) {
        device_->UmaManager().ReadbackGpuToHost(va, sz);
    }
}

bool D3D12FenceXProxy::WaitForValue(uint64_t value, uint64_t timeout_ns) {
    if (GetCompletedValue() >= value) {
        return true;
    }
    if (vk_fence_ != VK_NULL_HANDLE && device_) {
        const VkResult r = vkWaitForFences(device_->Device(), 1, &vk_fence_, VK_TRUE, timeout_ns);
        if (r != VK_SUCCESS) {
            return false;
        }
    }
    MarkCompleted(std::max(value, pending_value_.load(std::memory_order_acquire)));
    return GetCompletedValue() >= value;
}

void D3D12FenceXProxy::RegisterReadbackRange(uint64_t va, uint64_t size) {
    std::lock_guard<std::mutex> lock(mutex_);
    readback_ranges_.emplace_back(va, size);
}

D3D12PipelineStateXProxy::D3D12PipelineStateXProxy(D3D12DeviceXProxy* device, bool is_compute, VkPipeline pipeline,
                                                   VkPipelineLayout layout, VkDescriptorSetLayout dsl,
                                                   VkDescriptorPool pool, uint32_t binding_count,
                                                   uint32_t push_constant_bytes)
    : ComProxyBase(ComProxyKind::PipelineState), device_(device), is_compute_(is_compute), pipeline_(pipeline),
      layout_(layout), dsl_(dsl), pool_(pool), binding_count_(binding_count),
      push_constant_bytes_(push_constant_bytes) {
    if (device_) {
        device_->AddRef();
    }
}

D3D12PipelineStateXProxy::~D3D12PipelineStateXProxy() {
    if (device_ && device_->Device() != VK_NULL_HANDLE) {
        VkDevice dev = device_->Device();
        if (pool_ != VK_NULL_HANDLE)
            vkDestroyDescriptorPool(dev, pool_, nullptr);
        if (pipeline_ != VK_NULL_HANDLE)
            vkDestroyPipeline(dev, pipeline_, nullptr);
        if (layout_ != VK_NULL_HANDLE)
            vkDestroyPipelineLayout(dev, layout_, nullptr);
        if (dsl_ != VK_NULL_HANDLE)
            vkDestroyDescriptorSetLayout(dev, dsl_, nullptr);
    }
    if (device_) {
        device_->Release();
        device_ = nullptr;
    }
}

int32_t D3D12PipelineStateXProxy::QueryInterface(const KraitGuid& iid, void** out_iface) {
    if (out_iface && GuidEquals(iid, KRAIT_IID_ID3D12PipelineStateX)) {
        AddRef();
        *out_iface = this;
        return KRAIT_STATUS_SUCCESS;
    }
    return ComProxyBase::QueryInterface(iid, out_iface);
}

D3D12GraphicsCommandListXProxy::D3D12GraphicsCommandListXProxy(D3D12DeviceXProxy* device)
    : ComProxyBase(ComProxyKind::CommandList), device_(device) {
    if (device_) {
        device_->AddRef();
    }
}

D3D12GraphicsCommandListXProxy::~D3D12GraphicsCommandListXProxy() {
    {
        std::lock_guard<std::mutex> lock(g_pix_cmd_mutex);
        if (g_pix_active_cmd == this) {
            g_pix_active_cmd = nullptr;
        }
    }
    if (bound_pso_) {
        bound_pso_->Release();
        bound_pso_ = nullptr;
    }
    ReleaseTempAllocations();
    if (device_ && device_->Device() != VK_NULL_HANDLE) {
        for (VkDescriptorPool dp : desc_pools_) {
            if (dp != VK_NULL_HANDLE) {
                vkDestroyDescriptorPool(device_->Device(), dp, nullptr);
            }
        }
        desc_pools_.clear();
        if (pool_ != VK_NULL_HANDLE) {
            vkDestroyCommandPool(device_->Device(), pool_, nullptr);
        }
    }
    if (device_) {
        device_->Release();
        device_ = nullptr;
    }
}

int32_t D3D12GraphicsCommandListXProxy::QueryInterface(const KraitGuid& iid, void** out_iface) {
    if (out_iface && GuidEquals(iid, KRAIT_IID_ID3D12GraphicsCommandListX)) {
        AddRef();
        *out_iface = this;
        return KRAIT_STATUS_SUCCESS;
    }
    return ComProxyBase::QueryInterface(iid, out_iface);
}

bool D3D12GraphicsCommandListXProxy::Initialize() {
    VkCommandPoolCreateInfo pci{};
    pci.sType = VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO;
    pci.queueFamilyIndex = device_->GraphicsQueueFamily();
    pci.flags = VK_COMMAND_POOL_CREATE_RESET_COMMAND_BUFFER_BIT;
    if (vkCreateCommandPool(device_->Device(), &pci, nullptr, &pool_) != VK_SUCCESS) {
        return false;
    }
    VkCommandBufferAllocateInfo cbai{};
    cbai.sType = VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO;
    cbai.commandPool = pool_;
    cbai.level = VK_COMMAND_BUFFER_LEVEL_PRIMARY;
    cbai.commandBufferCount = 1;
    if (vkAllocateCommandBuffers(device_->Device(), &cbai, &cmd_) != VK_SUCCESS) {
        return false;
    }
    return Reset();
}

void D3D12GraphicsCommandListXProxy::ReleaseTempAllocations() {
    if (!device_ || device_->Device() == VK_NULL_HANDLE) {
        temp_allocs_.clear();
        return;
    }
    for (const auto& t : temp_allocs_) {
        if (t.buffer != VK_NULL_HANDLE) {
            vkDestroyBuffer(device_->Device(), t.buffer, nullptr);
        }
        if (t.memory != VK_NULL_HANDLE) {
            vkFreeMemory(device_->Device(), t.memory, nullptr);
        }
    }
    temp_allocs_.clear();
}

bool D3D12GraphicsCommandListXProxy::AllocateDescriptorSet(VkDescriptorSetLayout dsl, VkDescriptorSet& out_set) {
    out_set = VK_NULL_HANDLE;
    if (!device_ || device_->Device() == VK_NULL_HANDLE || dsl == VK_NULL_HANDLE) {
        return false;
    }
    auto create_pool = [&]() -> VkDescriptorPool {
        VkDescriptorPoolSize sizes[2]{
            {VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, 64u * 8u},
            {VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, 64u},
        };
        VkDescriptorPoolCreateInfo dpci{};
        dpci.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO;
        dpci.maxSets = 64u;
        dpci.poolSizeCount = 2u;
        dpci.pPoolSizes = sizes;
        VkDescriptorPool dp = VK_NULL_HANDLE;
        if (vkCreateDescriptorPool(device_->Device(), &dpci, nullptr, &dp) != VK_SUCCESS) {
            return VK_NULL_HANDLE;
        }
        return dp;
    };

    for (;;) {
        if (active_desc_pool_ >= desc_pools_.size()) {
            VkDescriptorPool dp = create_pool();
            if (dp == VK_NULL_HANDLE) {
                return false;
            }
            desc_pools_.push_back(dp);
        }
        VkDescriptorSetAllocateInfo dsai{};
        dsai.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO;
        dsai.descriptorPool = desc_pools_[active_desc_pool_];
        dsai.descriptorSetCount = 1u;
        dsai.pSetLayouts = &dsl;
        const VkResult r = vkAllocateDescriptorSets(device_->Device(), &dsai, &out_set);
        if (r == VK_SUCCESS) {
            return true;
        }
        if (r == VK_ERROR_OUT_OF_POOL_MEMORY || r == VK_ERROR_FRAGMENTED_POOL) {
            active_desc_pool_ += 1u;
            continue;
        }
        return false;
    }
}

bool D3D12GraphicsCommandListXProxy::AllocateStagingBuffer(uint64_t size, VkBufferUsageFlags usage, VkBuffer& out_buf,
                                                           VkDeviceMemory& out_mem, void** out_mapped) {
    out_buf = VK_NULL_HANDLE;
    out_mem = VK_NULL_HANDLE;
    if (out_mapped) {
        *out_mapped = nullptr;
    }
    VkBufferCreateInfo bci{};
    bci.sType = VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO;
    bci.size = size;
    bci.usage = usage;
    bci.sharingMode = VK_SHARING_MODE_EXCLUSIVE;
    if (vkCreateBuffer(device_->Device(), &bci, nullptr, &out_buf) != VK_SUCCESS) {
        out_buf = VK_NULL_HANDLE;
        return false;
    }
    VkMemoryRequirements req{};
    vkGetBufferMemoryRequirements(device_->Device(), out_buf, &req);
    const uint32_t mt = device_->FindMemoryType(req.memoryTypeBits, VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT |
                                                                        VK_MEMORY_PROPERTY_HOST_COHERENT_BIT);
    if (mt == UINT32_MAX) {
        vkDestroyBuffer(device_->Device(), out_buf, nullptr);
        out_buf = VK_NULL_HANDLE;
        return false;
    }
    VkMemoryAllocateInfo mai{};
    mai.sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO;
    mai.allocationSize = req.size;
    mai.memoryTypeIndex = mt;
    if (vkAllocateMemory(device_->Device(), &mai, nullptr, &out_mem) != VK_SUCCESS) {
        vkDestroyBuffer(device_->Device(), out_buf, nullptr);
        out_buf = VK_NULL_HANDLE;
        out_mem = VK_NULL_HANDLE;
        return false;
    }
    if (vkBindBufferMemory(device_->Device(), out_buf, out_mem, 0) != VK_SUCCESS) {
        vkFreeMemory(device_->Device(), out_mem, nullptr);
        vkDestroyBuffer(device_->Device(), out_buf, nullptr);
        out_buf = VK_NULL_HANDLE;
        out_mem = VK_NULL_HANDLE;
        return false;
    }
    if (out_mapped) {
        if (vkMapMemory(device_->Device(), out_mem, 0, size, 0, out_mapped) != VK_SUCCESS || !*out_mapped) {
            *out_mapped = nullptr;
            vkFreeMemory(device_->Device(), out_mem, nullptr);
            vkDestroyBuffer(device_->Device(), out_buf, nullptr);
            out_buf = VK_NULL_HANDLE;
            out_mem = VK_NULL_HANDLE;
            return false;
        }
    }
    temp_allocs_.push_back(TempAllocation{out_buf, out_mem});
    return true;
}

void D3D12GraphicsCommandListXProxy::TransitionImage(VkImage image, VkImageLayout old_layout,
                                                     VkImageLayout new_layout) {
    VkImageMemoryBarrier barrier{};
    barrier.sType = VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER;
    barrier.oldLayout = old_layout;
    barrier.newLayout = new_layout;
    barrier.srcQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
    barrier.dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
    barrier.image = image;
    barrier.subresourceRange.aspectMask = VK_IMAGE_ASPECT_COLOR_BIT;
    barrier.subresourceRange.baseMipLevel = 0;
    barrier.subresourceRange.levelCount = VK_REMAINING_MIP_LEVELS;
    barrier.subresourceRange.baseArrayLayer = 0;
    barrier.subresourceRange.layerCount = VK_REMAINING_ARRAY_LAYERS;

    VkPipelineStageFlags src_stage = VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT;
    VkPipelineStageFlags dst_stage = VK_PIPELINE_STAGE_BOTTOM_OF_PIPE_BIT;

    if (old_layout == VK_IMAGE_LAYOUT_UNDEFINED) {
        barrier.srcAccessMask = 0;
        src_stage = VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT;
    } else if (old_layout == VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL) {
        barrier.srcAccessMask = VK_ACCESS_TRANSFER_WRITE_BIT;
        src_stage = VK_PIPELINE_STAGE_TRANSFER_BIT;
    } else if (old_layout == VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL) {
        barrier.srcAccessMask = VK_ACCESS_TRANSFER_READ_BIT;
        src_stage = VK_PIPELINE_STAGE_TRANSFER_BIT;
    } else if (old_layout == VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL) {
        barrier.srcAccessMask = VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT;
        src_stage = VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT;
    } else if (old_layout == VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL) {
        barrier.srcAccessMask = VK_ACCESS_SHADER_READ_BIT;
        src_stage = VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT;
    }

    if (new_layout == VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL) {
        barrier.dstAccessMask = VK_ACCESS_TRANSFER_WRITE_BIT;
        dst_stage = VK_PIPELINE_STAGE_TRANSFER_BIT;
    } else if (new_layout == VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL) {
        barrier.dstAccessMask = VK_ACCESS_TRANSFER_READ_BIT;
        dst_stage = VK_PIPELINE_STAGE_TRANSFER_BIT;
    } else if (new_layout == VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL) {
        barrier.dstAccessMask = VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT;
        dst_stage = VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT;
    } else if (new_layout == VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL) {
        barrier.dstAccessMask = VK_ACCESS_SHADER_READ_BIT;
        dst_stage = VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT;
    }

    vkCmdPipelineBarrier(cmd_, src_stage, dst_stage, 0, 0, nullptr, 0, nullptr, 1, &barrier);
}

bool D3D12GraphicsCommandListXProxy::Reset() {
    {
        std::lock_guard<std::mutex> lock(g_pix_cmd_mutex);
        if (g_pix_active_cmd == this) {
            g_pix_active_cmd = nullptr;
        }
    }
    if (bound_pso_) {
        bound_pso_->Release();
        bound_pso_ = nullptr;
    }
    ReleaseTempAllocations();
    for (VkDescriptorPool dp : desc_pools_) {
        if (dp != VK_NULL_HANDLE) {
            vkResetDescriptorPool(device_->Device(), dp, 0);
        }
    }
    active_desc_pool_ = 0;
    vkResetCommandBuffer(cmd_, 0);
    VkCommandBufferBeginInfo bi{};
    bi.sType = VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO;
    bi.flags = VK_COMMAND_BUFFER_USAGE_ONE_TIME_SUBMIT_BIT;
    open_ = (vkBeginCommandBuffer(cmd_, &bi) == VK_SUCCESS);
    if (open_ && device_->PixLabelsEnabled()) {
        std::lock_guard<std::mutex> lock(g_pix_cmd_mutex);
        g_pix_active_cmd = this;
    }
    return open_;
}

bool D3D12GraphicsCommandListXProxy::Close() {
    if (!open_) {
        return false;
    }
    {
        std::lock_guard<std::mutex> lock(g_pix_cmd_mutex);
        if (g_pix_active_cmd == this) {
            g_pix_active_cmd = nullptr;
        }
    }
    open_ = false;
    return vkEndCommandBuffer(cmd_) == VK_SUCCESS;
}

bool D3D12GraphicsCommandListXProxy::ClearRenderTarget(D3D12ResourceXProxy* target, float r, float g, float b,
                                                       float a) {
    if (!open_ || !target || target->Image() == VK_NULL_HANDLE) {
        return false;
    }
    TransitionImage(target->Image(), target->CurrentLayout(), VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL);
    VkClearColorValue color{{r, g, b, a}};
    VkImageSubresourceRange range{};
    range.aspectMask = VK_IMAGE_ASPECT_COLOR_BIT;
    range.baseMipLevel = 0;
    range.levelCount = 1;
    range.baseArrayLayer = 0;
    range.layerCount = 1;
    vkCmdClearColorImage(cmd_, target->Image(), VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, &color, 1, &range);
    target->SetCurrentLayout(VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL);
    return true;
}

bool D3D12GraphicsCommandListXProxy::UploadTiledTexture(D3D12ResourceXProxy* dst_tex, const void* tiled_src,
                                                        uint64_t tiled_src_size, uint32_t mip_level,
                                                        uint32_t array_slice) {
    if (!open_ || !dst_tex || !tiled_src || dst_tex->Image() == VK_NULL_HANDLE) {
        return false;
    }
    const KraitResourceDescX& d = dst_tex->Desc();
    const KraitXgTextureLayout& layout = dst_tex->TextureLayout();
    if (mip_level >= layout.mip_levels || array_slice >= layout.array_size) {
        return false;
    }
    KraitXgFormatInfo fmt{};
    if (!AddrLibGfx10::QueryFormatInfo(d.format, fmt)) {
        return false;
    }
    const KraitXgMipLayout& m = layout.mips[mip_level];
    const uint32_t tight_row = m.width_elements * fmt.bytes_per_element;
    const uint64_t linear_bytes = static_cast<uint64_t>(tight_row) * m.height_elements;

    KraitXgTexture2DDesc xg_desc{};
    xg_desc.width = d.width;
    xg_desc.height = d.height;
    xg_desc.array_size = 1;
    xg_desc.mip_levels = d.mip_levels;
    xg_desc.format = d.format;
    xg_desc.swizzle_mode = d.swizzle_mode;

    VkBuffer linear_buf = VK_NULL_HANDLE;
    VkDeviceMemory linear_mem = VK_NULL_HANDLE;
    void* linear_mapped = nullptr;
    if (!AllocateStagingBuffer(linear_bytes, VK_BUFFER_USAGE_TRANSFER_SRC_BIT | VK_BUFFER_USAGE_STORAGE_BUFFER_BIT,
                               linear_buf, linear_mem, &linear_mapped)) {
        return false;
    }

    const bool use_gpu_detile = linear_bytes >= AddrLibGfx10::kGpuDetileThresholdBytes &&
                                (fmt.bytes_per_element & 3u) == 0u && device_->GpuDetiler().IsReady();

    if (use_gpu_detile) {
        VkBuffer tiled_buf = VK_NULL_HANDLE;
        VkDeviceMemory tiled_mem = VK_NULL_HANDLE;
        void* tiled_mapped = nullptr;
        if (!AllocateStagingBuffer(tiled_src_size, VK_BUFFER_USAGE_STORAGE_BUFFER_BIT, tiled_buf, tiled_mem,
                                   &tiled_mapped)) {
            return false;
        }
        std::memcpy(tiled_mapped, tiled_src, tiled_src_size);
        vkUnmapMemory(device_->Device(), tiled_mem);
        vkUnmapMemory(device_->Device(), linear_mem);

        const uint64_t slice_off = m.offset_bytes + m.slice_pitch_bytes * array_slice;
        if (!device_->GpuDetiler().RecordConvert(cmd_, tiled_buf, slice_off, m.slice_pitch_bytes, linear_buf, 0,
                                                 linear_bytes, xg_desc, layout, mip_level, array_slice, tight_row,
                                                 false)) {
            return false;
        }
        VkBufferMemoryBarrier bmb{};
        bmb.sType = VK_STRUCTURE_TYPE_BUFFER_MEMORY_BARRIER;
        bmb.srcAccessMask = VK_ACCESS_SHADER_WRITE_BIT;
        bmb.dstAccessMask = VK_ACCESS_TRANSFER_READ_BIT;
        bmb.buffer = linear_buf;
        bmb.offset = 0;
        bmb.size = linear_bytes;
        vkCmdPipelineBarrier(cmd_, VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT, VK_PIPELINE_STAGE_TRANSFER_BIT, 0, 0, nullptr,
                             1, &bmb, 0, nullptr);
    } else {
        const bool ok = AddrLibGfx10::CopyTiledToLinearCpu(xg_desc, layout, mip_level, array_slice, tiled_src,
                                                           tiled_src_size, linear_mapped, tight_row);
        vkUnmapMemory(device_->Device(), linear_mem);
        if (!ok) {
            return false;
        }
    }

    TransitionImage(dst_tex->Image(), dst_tex->CurrentLayout(), VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL);
    VkBufferImageCopy region{};
    region.bufferOffset = 0;
    region.bufferRowLength = 0;
    region.bufferImageHeight = 0;
    region.imageSubresource.aspectMask = VK_IMAGE_ASPECT_COLOR_BIT;
    region.imageSubresource.mipLevel = mip_level;
    region.imageSubresource.baseArrayLayer = array_slice;
    region.imageSubresource.layerCount = 1;
    region.imageOffset = {0, 0, 0};
    region.imageExtent = {m.width_pixels, m.height_pixels, 1};
    vkCmdCopyBufferToImage(cmd_, linear_buf, dst_tex->Image(), VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, 1, &region);
    TransitionImage(dst_tex->Image(), VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL, VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL);
    dst_tex->SetCurrentLayout(VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL);
    return true;
}

bool D3D12GraphicsCommandListXProxy::CompositeTexturedQuad(D3D12ResourceXProxy* src_tex, VkImage dst_image,
                                                           VkImageView dst_view, uint32_t dst_width,
                                                           uint32_t dst_height, const float tint[4], bool clear_first) {
    if (!open_ || !src_tex || src_tex->ImageView() == VK_NULL_HANDLE || device_->PresentPipeline() == VK_NULL_HANDLE) {
        return false;
    }

    if (src_tex->CurrentLayout() != VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL) {
        TransitionImage(src_tex->Image(), src_tex->CurrentLayout(), VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL);
        src_tex->SetCurrentLayout(VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL);
    }

    VkDescriptorSet set = VK_NULL_HANDLE;
    if (!AllocateDescriptorSet(device_->PresentDescLayout(), set)) {
        return false;
    }
    VkDescriptorImageInfo img_info{};
    img_info.sampler = device_->LinearSampler();
    img_info.imageView = src_tex->ImageView();
    img_info.imageLayout = VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL;
    VkWriteDescriptorSet write{};
    write.sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET;
    write.dstSet = set;
    write.dstBinding = 0;
    write.descriptorCount = 1;
    write.descriptorType = VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER;
    write.pImageInfo = &img_info;
    vkUpdateDescriptorSets(device_->Device(), 1, &write, 0, nullptr);

    TransitionImage(dst_image, clear_first ? VK_IMAGE_LAYOUT_UNDEFINED : VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
                    VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL);

    VkRenderingAttachmentInfo color_att{};
    color_att.sType = VK_STRUCTURE_TYPE_RENDERING_ATTACHMENT_INFO;
    color_att.imageView = dst_view;
    color_att.imageLayout = VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL;
    color_att.loadOp = clear_first ? VK_ATTACHMENT_LOAD_OP_CLEAR : VK_ATTACHMENT_LOAD_OP_LOAD;
    color_att.storeOp = VK_ATTACHMENT_STORE_OP_STORE;
    color_att.clearValue.color = {{0.0f, 0.0f, 0.0f, 1.0f}};

    VkRenderingInfo ri{};
    ri.sType = VK_STRUCTURE_TYPE_RENDERING_INFO;
    ri.renderArea = {{0, 0}, {dst_width, dst_height}};
    ri.layerCount = 1;
    ri.colorAttachmentCount = 1;
    ri.pColorAttachments = &color_att;

    vkCmdBeginRendering(cmd_, &ri);
    VkViewport vp{0.0f, 0.0f, static_cast<float>(dst_width), static_cast<float>(dst_height), 0.0f, 1.0f};
    VkRect2D scissor{{0, 0}, {dst_width, dst_height}};
    vkCmdSetViewport(cmd_, 0, 1, &vp);
    vkCmdSetScissor(cmd_, 0, 1, &scissor);
    vkCmdBindPipeline(cmd_, VK_PIPELINE_BIND_POINT_GRAPHICS, device_->PresentPipeline());
    vkCmdBindDescriptorSets(cmd_, VK_PIPELINE_BIND_POINT_GRAPHICS, device_->PresentPipelineLayout(), 0, 1, &set, 0,
                            nullptr);
    PresentPushConstants pc{};
    pc.tint[0] = tint ? tint[0] : 1.0f;
    pc.tint[1] = tint ? tint[1] : 1.0f;
    pc.tint[2] = tint ? tint[2] : 1.0f;
    pc.tint[3] = tint ? tint[3] : 1.0f;
    vkCmdPushConstants(cmd_, device_->PresentPipelineLayout(), VK_SHADER_STAGE_FRAGMENT_BIT, 0, sizeof(pc), &pc);
    vkCmdDraw(cmd_, 3, 1, 0, 0);
    vkCmdEndRendering(cmd_);
    return true;
}

bool D3D12GraphicsCommandListXProxy::WriteBufferImmediate(D3D12ResourceXProxy* dst_buf, uint64_t offset,
                                                          uint32_t value) {
    if (!open_ || !dst_buf || dst_buf->Buffer() == VK_NULL_HANDLE || (offset & 3u) != 0u) {
        return false;
    }
    VkMemoryBarrier pre{};
    pre.sType = VK_STRUCTURE_TYPE_MEMORY_BARRIER;
    pre.srcAccessMask = VK_ACCESS_MEMORY_WRITE_BIT;
    pre.dstAccessMask = VK_ACCESS_TRANSFER_WRITE_BIT;
    vkCmdPipelineBarrier(cmd_, VK_PIPELINE_STAGE_ALL_COMMANDS_BIT, VK_PIPELINE_STAGE_TRANSFER_BIT, 0, 1, &pre, 0,
                         nullptr, 0, nullptr);
    vkCmdUpdateBuffer(cmd_, dst_buf->Buffer(), dst_buf->BufferOffset() + offset, sizeof(uint32_t), &value);
    VkMemoryBarrier post{};
    post.sType = VK_STRUCTURE_TYPE_MEMORY_BARRIER;
    post.srcAccessMask = VK_ACCESS_TRANSFER_WRITE_BIT;
    post.dstAccessMask = VK_ACCESS_MEMORY_READ_BIT | VK_ACCESS_MEMORY_WRITE_BIT;
    vkCmdPipelineBarrier(cmd_, VK_PIPELINE_STAGE_TRANSFER_BIT, VK_PIPELINE_STAGE_ALL_COMMANDS_BIT, 0, 1, &post, 0,
                         nullptr, 0, nullptr);
    return true;
}

bool D3D12GraphicsCommandListXProxy::CopyBuffer(D3D12ResourceXProxy* dst_buf, uint64_t dst_offset,
                                                D3D12ResourceXProxy* src_buf, uint64_t src_offset, uint64_t size) {
    if (!open_ || !dst_buf || !src_buf || dst_buf->Buffer() == VK_NULL_HANDLE || src_buf->Buffer() == VK_NULL_HANDLE) {
        return false;
    }
    VkBufferCopy region{src_buf->BufferOffset() + src_offset, dst_buf->BufferOffset() + dst_offset, size};
    vkCmdCopyBuffer(cmd_, src_buf->Buffer(), dst_buf->Buffer(), 1, &region);
    return true;
}

bool D3D12GraphicsCommandListXProxy::FlushCpuCache(uint64_t gpu_va, uint64_t size) {
    if (!open_) {
        return false;
    }
    if (size > 0 && gpu_va != 0) {
        UmaRegionRegistry::Instance().MarkCpuDirtyRange(gpu_va, size);
    }
    device_->UmaManager().FlushDirtyUploads(cmd_);
    return true;
}

bool D3D12GraphicsCommandListXProxy::InsertWaitUntilIdle() {
    if (!open_) {
        return false;
    }
    VkMemoryBarrier mb{};
    mb.sType = VK_STRUCTURE_TYPE_MEMORY_BARRIER;
    mb.srcAccessMask = VK_ACCESS_MEMORY_WRITE_BIT;
    mb.dstAccessMask = VK_ACCESS_MEMORY_READ_BIT | VK_ACCESS_MEMORY_WRITE_BIT;
    vkCmdPipelineBarrier(cmd_, VK_PIPELINE_STAGE_ALL_COMMANDS_BIT, VK_PIPELINE_STAGE_ALL_COMMANDS_BIT, 0, 1, &mb, 0,
                         nullptr, 0, nullptr);
    return true;
}

bool D3D12GraphicsCommandListXProxy::KickOff() {
    if (!open_) {
        return false;
    }
    device_->UmaManager().FlushDirtyUploads(cmd_);
    return InsertWaitUntilIdle();
}

void D3D12GraphicsCommandListXProxy::Suspend() {
    KraitLogger::Instance().Log(LogChannel::D3d12xs, LogLevel::Debug, "Suspend ignored on desktop Linux");
}

void D3D12GraphicsCommandListXProxy::Resume() {
    KraitLogger::Instance().Log(LogChannel::D3d12xs, LogLevel::Debug, "Resume ignored on desktop Linux");
}

void D3D12GraphicsCommandListXProxy::SetDebugLabel(int kind, const char* label, uint32_t color) {
    if (!open_) {
        return;
    }
    VkDebugUtilsLabelEXT info{};
    info.sType = VK_STRUCTURE_TYPE_DEBUG_UTILS_LABEL_EXT;
    info.pLabelName = label ? label : "PIX";
    info.color[0] = static_cast<float>((color >> 16) & 0xFFu) / 255.0f;
    info.color[1] = static_cast<float>((color >> 8) & 0xFFu) / 255.0f;
    info.color[2] = static_cast<float>(color & 0xFFu) / 255.0f;
    info.color[3] = 1.0f;

    if (kind == 1 && device_->FnBeginLabel()) {
        device_->FnBeginLabel()(cmd_, &info);
    } else if (kind == 2 && device_->FnEndLabel()) {
        device_->FnEndLabel()(cmd_);
    } else if (kind == 3 && device_->FnInsertLabel()) {
        device_->FnInsertLabel()(cmd_, &info);
    }
}

bool D3D12GraphicsCommandListXProxy::SetPipelineState(D3D12PipelineStateXProxy* pso) {
    if (!open_ || !pso) {
        return false;
    }
    if (bound_pso_ != pso) {
        pso->AddRef();
        if (bound_pso_) {
            bound_pso_->Release();
        }
        bound_pso_ = pso;
    }
    vkCmdBindPipeline(cmd_, pso->IsCompute() ? VK_PIPELINE_BIND_POINT_COMPUTE : VK_PIPELINE_BIND_POINT_GRAPHICS,
                      pso->Pipeline());
    return true;
}

bool D3D12GraphicsCommandListXProxy::SetRoot32BitConstants(bool compute, uint32_t dword_offset, uint32_t num_dwords,
                                                           const uint32_t* data) {
    if (!data || dword_offset > 64u || num_dwords > 64u - dword_offset) {
        return false;
    }
    uint32_t* dst = compute ? compute_constants_ : graphics_constants_;
    std::memcpy(dst + dword_offset, data, static_cast<size_t>(num_dwords) * sizeof(uint32_t));
    return true;
}

bool D3D12GraphicsCommandListXProxy::SetRootBufferView(bool compute, uint32_t slot, D3D12ResourceXProxy* buf,
                                                       uint64_t offset) {
    if (!buf || slot >= 8u || buf->Buffer() == VK_NULL_HANDLE) {
        return false;
    }
    RootBufferBinding* slots = compute ? compute_buffers_ : graphics_buffers_;
    slots[slot].buffer = buf->Buffer();
    slots[slot].offset = buf->BufferOffset() + offset;
    slots[slot].range = buf->BufferSize() > offset ? (buf->BufferSize() - offset) : VK_WHOLE_SIZE;
    return true;
}

void D3D12GraphicsCommandListXProxy::BindRootState(bool compute) {
    if (!bound_pso_) {
        return;
    }
    const VkPipelineBindPoint bp = compute ? VK_PIPELINE_BIND_POINT_COMPUTE : VK_PIPELINE_BIND_POINT_GRAPHICS;
    const uint32_t bcount = std::min(bound_pso_->BindingCount(), 8u);
    if (bcount > 0 && bound_pso_->DescLayout() != VK_NULL_HANDLE) {
        VkDescriptorSet set = VK_NULL_HANDLE;
        if (AllocateDescriptorSet(bound_pso_->DescLayout(), set)) {
            RootBufferBinding* slots = compute ? compute_buffers_ : graphics_buffers_;
            VkDescriptorBufferInfo binfo[8]{};
            VkWriteDescriptorSet writes[8]{};
            uint32_t wcount = 0;
            for (uint32_t i = 0; i < bcount; ++i) {
                if (slots[i].buffer == VK_NULL_HANDLE) {
                    continue;
                }
                binfo[wcount] = {slots[i].buffer, slots[i].offset, slots[i].range};
                writes[wcount].sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET;
                writes[wcount].dstSet = set;
                writes[wcount].dstBinding = i;
                writes[wcount].descriptorCount = 1;
                writes[wcount].descriptorType = VK_DESCRIPTOR_TYPE_STORAGE_BUFFER;
                writes[wcount].pBufferInfo = &binfo[wcount];
                wcount += 1;
            }
            if (wcount > 0) {
                vkUpdateDescriptorSets(device_->Device(), wcount, writes, 0, nullptr);
            }
            vkCmdBindDescriptorSets(cmd_, bp, bound_pso_->Layout(), 0, 1, &set, 0, nullptr);
        }
    }
    const uint32_t pc_bytes = std::min<uint32_t>(bound_pso_->PushConstantBytes(), 256u);
    if (pc_bytes > 0) {
        const VkShaderStageFlags sf =
            compute ? VK_SHADER_STAGE_COMPUTE_BIT : (VK_SHADER_STAGE_VERTEX_BIT | VK_SHADER_STAGE_FRAGMENT_BIT);
        const uint32_t* src = compute ? compute_constants_ : graphics_constants_;
        vkCmdPushConstants(cmd_, bound_pso_->Layout(), sf, 0, pc_bytes, src);
    }
}

bool D3D12GraphicsCommandListXProxy::Dispatch(uint32_t gx, uint32_t gy, uint32_t gz) {
    if (!open_ || !bound_pso_ || !bound_pso_->IsCompute()) {
        return false;
    }
    BindRootState(true);
    vkCmdDispatch(cmd_, gx, gy, gz);
    return true;
}

bool D3D12GraphicsCommandListXProxy::DrawInstanced(uint32_t vertex_count, uint32_t instance_count,
                                                   uint32_t start_vertex, uint32_t start_instance) {
    if (!open_ || !bound_pso_ || bound_pso_->IsCompute()) {
        return false;
    }
    BindRootState(false);
    vkCmdDraw(cmd_, vertex_count, instance_count, start_vertex, start_instance);
    return true;
}

D3D12CommandQueueXProxy::D3D12CommandQueueXProxy(D3D12DeviceXProxy* device)
    : ComProxyBase(ComProxyKind::CommandQueue), device_(device), queue_(device->GraphicsQueue()) {
    if (device_) {
        device_->AddRef();
    }
}

D3D12CommandQueueXProxy::~D3D12CommandQueueXProxy() {
    if (present_list_) {
        present_list_->Release();
        present_list_ = nullptr;
    }
    DestroySwapchainTarget();
    if (device_) {
        device_->Release();
        device_ = nullptr;
    }
}

int32_t D3D12CommandQueueXProxy::QueryInterface(const KraitGuid& iid, void** out_iface) {
    if (out_iface && GuidEquals(iid, KRAIT_IID_ID3D12CommandQueueX)) {
        AddRef();
        *out_iface = this;
        return KRAIT_STATUS_SUCCESS;
    }
    return ComProxyBase::QueryInterface(iid, out_iface);
}

bool D3D12CommandQueueXProxy::Initialize() {
    present_list_ = device_->CreateCommandList();
    return present_list_ != nullptr;
}

bool D3D12CommandQueueXProxy::ExecuteCommandLists(uint32_t count, D3D12GraphicsCommandListXProxy* const* lists) {
    std::lock_guard<std::mutex> lock(submit_mutex_);
    if (count == 0 || !lists) {
        return false;
    }

    /* Flush Tier 2 UMA dirty pages into shadow VkBuffers before game commands run. */
    device_->RunImmediate([&](VkCommandBuffer cmd) { device_->UmaManager().FlushDirtyUploads(cmd); });

    std::vector<VkCommandBuffer> cbs;
    cbs.reserve(count);
    for (uint32_t i = 0; i < count; ++i) {
        if (!lists[i]) {
            continue;
        }
        if (lists[i]->IsOpen()) {
            lists[i]->Close();
        }
        cbs.push_back(lists[i]->Handle());
    }
    if (cbs.empty()) {
        return false;
    }

    VkSubmitInfo si{};
    si.sType = VK_STRUCTURE_TYPE_SUBMIT_INFO;
    si.commandBufferCount = static_cast<uint32_t>(cbs.size());
    si.pCommandBuffers = cbs.data();
    VkResult res = VK_ERROR_DEVICE_LOST;
    {
        std::lock_guard<std::mutex> qlock(device_->QueueMutex());
        res = vkQueueSubmit(queue_, 1, &si, VK_NULL_HANDLE);
        vkQueueWaitIdle(queue_);
    }
    const UmaManagerStats us = device_->UmaManager().GetStats();
    KraitRuntimeStats::Instance().SetUmaSnapshot(us.upload_bytes, us.readback_bytes, us.fault_count);
    return res == VK_SUCCESS;
}

bool D3D12CommandQueueXProxy::Signal(D3D12FenceXProxy* fence, uint64_t value) {
    if (!fence) {
        return false;
    }
    std::lock_guard<std::mutex> lock(submit_mutex_);
    fence->RecordPendingValue(value);
    VkFence vk_f = fence->Handle();
    if (vk_f == VK_NULL_HANDLE) {
        return false;
    }
    VkResult res = VK_ERROR_DEVICE_LOST;
    {
        std::lock_guard<std::mutex> qlock(device_->QueueMutex());
        vkResetFences(device_->Device(), 1, &vk_f);
        res = vkQueueSubmit(queue_, 0, nullptr, vk_f);
    }
    if (res != VK_SUCCESS) {
        return false;
    }
    return fence->WaitForValue(value, UINT64_MAX);
}

bool D3D12CommandQueueXProxy::RegisterFrameEvents(uint64_t target_hz) {
    target_hz_ = target_hz > 0 ? target_hz : 60;
    last_present_ns_ = NowNs();
    return true;
}

bool D3D12CommandQueueXProxy::WaitFrameEvent(uint32_t event_type, uint64_t& out_frame_index,
                                             uint64_t& out_timestamp_ns) {
    const char* pace_env = std::getenv("KRAIT_FRAME_PACING");
    if (pace_env && std::strcmp(pace_env, "1") == 0 && event_type == KRAIT_FRAME_EVENT_VSYNC && target_hz_ > 0 &&
        last_present_ns_ > 0) {
        const uint64_t interval_ns = 1000000000ULL / target_hz_;
        const uint64_t target_ns = last_present_ns_ + interval_ns;
        const uint64_t now_ns = NowNs();
        if (target_ns > now_ns) {
            const uint64_t sleep_ns = target_ns - now_ns;
            std::this_thread::sleep_for(std::chrono::nanoseconds(std::min<uint64_t>(sleep_ns, 50000000ULL)));
        }
    }
    out_frame_index = frame_index_;
    out_timestamp_ns = NowNs();
    return true;
}

bool D3D12CommandQueueXProxy::EnsureSwapchainTarget(uint32_t width, uint32_t height) {
    if (swap_image_ != VK_NULL_HANDLE && swap_width_ == width && swap_height_ == height) {
        return true;
    }
    DestroySwapchainTarget();

    VkImageCreateInfo ici{};
    ici.sType = VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO;
    ici.imageType = VK_IMAGE_TYPE_2D;
    ici.format = VK_FORMAT_R8G8B8A8_UNORM;
    ici.extent = {width, height, 1};
    ici.mipLevels = 1;
    ici.arrayLayers = 1;
    ici.samples = VK_SAMPLE_COUNT_1_BIT;
    ici.tiling = VK_IMAGE_TILING_OPTIMAL;
    ici.usage = VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT | VK_IMAGE_USAGE_TRANSFER_SRC_BIT | VK_IMAGE_USAGE_TRANSFER_DST_BIT;
    ici.initialLayout = VK_IMAGE_LAYOUT_UNDEFINED;
    if (vkCreateImage(device_->Device(), &ici, nullptr, &swap_image_) != VK_SUCCESS) {
        return false;
    }
    VkMemoryRequirements req{};
    vkGetImageMemoryRequirements(device_->Device(), swap_image_, &req);
    uint32_t mt = device_->FindMemoryType(req.memoryTypeBits, VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT);
    if (mt == UINT32_MAX) {
        mt = device_->FindMemoryType(req.memoryTypeBits, 0);
    }
    if (mt == UINT32_MAX) {
        DestroySwapchainTarget();
        return false;
    }
    VkMemoryAllocateInfo mai{};
    mai.sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO;
    mai.allocationSize = req.size;
    mai.memoryTypeIndex = mt;
    if (vkAllocateMemory(device_->Device(), &mai, nullptr, &swap_mem_) != VK_SUCCESS) {
        DestroySwapchainTarget();
        return false;
    }
    if (vkBindImageMemory(device_->Device(), swap_image_, swap_mem_, 0) != VK_SUCCESS) {
        DestroySwapchainTarget();
        return false;
    }

    VkImageViewCreateInfo ivci{};
    ivci.sType = VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO;
    ivci.image = swap_image_;
    ivci.viewType = VK_IMAGE_VIEW_TYPE_2D;
    ivci.format = VK_FORMAT_R8G8B8A8_UNORM;
    ivci.subresourceRange = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1};
    if (vkCreateImageView(device_->Device(), &ivci, nullptr, &swap_view_) != VK_SUCCESS) {
        DestroySwapchainTarget();
        return false;
    }
    swap_width_ = width;
    swap_height_ = height;
    return true;
}

void D3D12CommandQueueXProxy::DestroySwapchainTarget() {
    if (device_ && device_->Device() != VK_NULL_HANDLE) {
        if (swap_view_ != VK_NULL_HANDLE) {
            vkDestroyImageView(device_->Device(), swap_view_, nullptr);
        }
        if (swap_image_ != VK_NULL_HANDLE) {
            vkDestroyImage(device_->Device(), swap_image_, nullptr);
        }
        if (swap_mem_ != VK_NULL_HANDLE) {
            vkFreeMemory(device_->Device(), swap_mem_, nullptr);
        }
    }
    swap_view_ = VK_NULL_HANDLE;
    swap_image_ = VK_NULL_HANDLE;
    swap_mem_ = VK_NULL_HANDLE;
    swap_width_ = 0;
    swap_height_ = 0;
}

bool D3D12CommandQueueXProxy::PresentX(const KraitPresentParamsX& params) {
    if (params.plane_count == 0 || !params.planes[0].resource) {
        return false;
    }
    auto* primary = static_cast<D3D12ResourceXProxy*>(params.planes[0].resource);
    const uint32_t w = params.planes[0].src_width > 0 ? params.planes[0].src_width : primary->Desc().width;
    const uint32_t h = params.planes[0].src_height > 0 ? params.planes[0].src_height : primary->Desc().height;
    if (w == 0 || h == 0 || !EnsureSwapchainTarget(w, h)) {
        return false;
    }

    last_present_mode_ = (params.swap_interval == 0) ? "IMMEDIATE/MAILBOX" : "FIFO";
    has_last_hdr_ = (params.has_hdr_metadata != 0);
    if (has_last_hdr_) {
        last_hdr_ = params.hdr;
    }

    const uint64_t t_start = NowNs();
    if (!present_list_->Reset()) {
        return false;
    }
    if (!present_list_->CompositeTexturedQuad(primary, swap_image_, swap_view_, w, h, params.planes[0].tint, true)) {
        return false;
    }
    if (params.plane_count >= 2 && params.planes[1].resource) {
        auto* overlay = static_cast<D3D12ResourceXProxy*>(params.planes[1].resource);
        present_list_->CompositeTexturedQuad(overlay, swap_image_, swap_view_, w, h, params.planes[1].tint, false);
    }
    if (!present_list_->Close()) {
        return false;
    }
    D3D12GraphicsCommandListXProxy* list_arr[1] = {present_list_};
    if (!ExecuteCommandLists(1, list_arr)) {
        return false;
    }

    const uint64_t now = NowNs();
    const double frame_ms = last_present_ns_ > 0 ? static_cast<double>(now - last_present_ns_) / 1e6
                                                 : static_cast<double>(now - t_start) / 1e6;
    last_present_ns_ = now;
    frame_index_ += 1;
    KraitRuntimeStats::Instance().RecordFrameTimeMs(frame_ms);
    KraitRuntimeStats::Instance().SetValidationErrors(device_->ValidationErrorCount());
    return true;
}

bool D3D12CommandQueueXProxy::ReadbackPresentedFrame(std::vector<uint8_t>& out_rgba, uint32_t& out_width,
                                                     uint32_t& out_height) {
    if (swap_image_ == VK_NULL_HANDLE || swap_width_ == 0 || swap_height_ == 0) {
        return false;
    }
    const uint64_t byte_size = static_cast<uint64_t>(swap_width_) * swap_height_ * 4u;
    VkBuffer staging = VK_NULL_HANDLE;
    VkDeviceMemory mem = VK_NULL_HANDLE;
    VkBufferCreateInfo bci{};
    bci.sType = VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO;
    bci.size = byte_size;
    bci.usage = VK_BUFFER_USAGE_TRANSFER_DST_BIT;
    if (vkCreateBuffer(device_->Device(), &bci, nullptr, &staging) != VK_SUCCESS) {
        return false;
    }
    VkMemoryRequirements req{};
    vkGetBufferMemoryRequirements(device_->Device(), staging, &req);
    const uint32_t mt = device_->FindMemoryType(req.memoryTypeBits, VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT |
                                                                        VK_MEMORY_PROPERTY_HOST_COHERENT_BIT);
    if (mt == UINT32_MAX) {
        vkDestroyBuffer(device_->Device(), staging, nullptr);
        return false;
    }
    VkMemoryAllocateInfo mai{};
    mai.sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO;
    mai.allocationSize = req.size;
    mai.memoryTypeIndex = mt;
    if (vkAllocateMemory(device_->Device(), &mai, nullptr, &mem) != VK_SUCCESS) {
        vkDestroyBuffer(device_->Device(), staging, nullptr);
        return false;
    }
    if (vkBindBufferMemory(device_->Device(), staging, mem, 0) != VK_SUCCESS) {
        vkDestroyBuffer(device_->Device(), staging, nullptr);
        vkFreeMemory(device_->Device(), mem, nullptr);
        return false;
    }

    const bool imm_ok = device_->RunImmediate([&](VkCommandBuffer cmd) {
        VkImageMemoryBarrier b{};
        b.sType = VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER;
        b.oldLayout = VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL;
        b.newLayout = VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL;
        b.srcAccessMask = VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT;
        b.dstAccessMask = VK_ACCESS_TRANSFER_READ_BIT;
        b.srcQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
        b.dstQueueFamilyIndex = VK_QUEUE_FAMILY_IGNORED;
        b.image = swap_image_;
        b.subresourceRange = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1};
        vkCmdPipelineBarrier(cmd, VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT, VK_PIPELINE_STAGE_TRANSFER_BIT, 0, 0,
                             nullptr, 0, nullptr, 1, &b);

        VkBufferImageCopy reg{};
        reg.imageSubresource = {VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1};
        reg.imageExtent = {swap_width_, swap_height_, 1};
        vkCmdCopyImageToBuffer(cmd, swap_image_, VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL, staging, 1, &reg);

        b.oldLayout = VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL;
        b.newLayout = VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL;
        b.srcAccessMask = VK_ACCESS_TRANSFER_READ_BIT;
        b.dstAccessMask = VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT;
        vkCmdPipelineBarrier(cmd, VK_PIPELINE_STAGE_TRANSFER_BIT, VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT, 0, 0,
                             nullptr, 0, nullptr, 1, &b);
    });
    if (!imm_ok) {
        vkDestroyBuffer(device_->Device(), staging, nullptr);
        vkFreeMemory(device_->Device(), mem, nullptr);
        return false;
    }

    void* mapped = nullptr;
    if (vkMapMemory(device_->Device(), mem, 0, byte_size, 0, &mapped) != VK_SUCCESS || !mapped) {
        vkDestroyBuffer(device_->Device(), staging, nullptr);
        vkFreeMemory(device_->Device(), mem, nullptr);
        return false;
    }
    out_rgba.resize(byte_size);
    std::memcpy(out_rgba.data(), mapped, byte_size);
    vkUnmapMemory(device_->Device(), mem);
    vkDestroyBuffer(device_->Device(), staging, nullptr);
    vkFreeMemory(device_->Device(), mem, nullptr);
    out_width = swap_width_;
    out_height = swap_height_;
    return true;
}

D3D12DeviceXProxy::D3D12DeviceXProxy(uint32_t device_type)
    : ComProxyBase(ComProxyKind::Device),
      device_type_(device_type == KRAIT_CONSOLE_DEVICE_SERIES_S ? KRAIT_CONSOLE_DEVICE_SERIES_S
                                                                : KRAIT_CONSOLE_DEVICE_SERIES_X) {}

D3D12DeviceXProxy::~D3D12DeviceXProxy() {
    Shutdown();
}

int32_t D3D12DeviceXProxy::QueryInterface(const KraitGuid& iid, void** out_iface) {
    if (out_iface && GuidEquals(iid, KRAIT_IID_ID3D12DeviceX)) {
        AddRef();
        *out_iface = this;
        return KRAIT_STATUS_SUCCESS;
    }
    return ComProxyBase::QueryInterface(iid, out_iface);
}

VKAPI_ATTR VkBool32 VKAPI_CALL D3D12DeviceXProxy::DebugCallback(VkDebugUtilsMessageSeverityFlagBitsEXT severity,
                                                                VkDebugUtilsMessageTypeFlagsEXT types,
                                                                const VkDebugUtilsMessengerCallbackDataEXT* data,
                                                                void* user_data) {
    (void)types;
    auto* self = static_cast<D3D12DeviceXProxy*>(user_data);
    if (severity & VK_DEBUG_UTILS_MESSAGE_SEVERITY_ERROR_BIT_EXT) {
        self->validation_errors_.fetch_add(1, std::memory_order_relaxed);
    }
    if (data && data->pMessage) {
        KraitLogger::Instance().Log(LogChannel::D3d12xs,
                                    (severity & VK_DEBUG_UTILS_MESSAGE_SEVERITY_ERROR_BIT_EXT) ? LogLevel::Error
                                                                                               : LogLevel::Warn,
                                    data->pMessage);
    }
    return VK_FALSE;
}

bool D3D12DeviceXProxy::Initialize(uint32_t gpu_index) {
    if (const char* env_idx = std::getenv("KRAIT_GPU_INDEX")) {
        gpu_index = static_cast<uint32_t>(std::strtoul(env_idx, nullptr, 10));
    }

    uint32_t inst_ext_count = 0;
    vkEnumerateInstanceExtensionProperties(nullptr, &inst_ext_count, nullptr);
    std::vector<VkExtensionProperties> inst_exts(inst_ext_count);
    vkEnumerateInstanceExtensionProperties(nullptr, &inst_ext_count, inst_exts.data());
    std::set<std::string> avail_inst_exts;
    for (const auto& e : inst_exts) {
        avail_inst_exts.insert(e.extensionName);
    }

    uint32_t layer_count = 0;
    vkEnumerateInstanceLayerProperties(&layer_count, nullptr);
    std::vector<VkLayerProperties> layers(layer_count);
    vkEnumerateInstanceLayerProperties(&layer_count, layers.data());
    bool has_validation_layer = false;
    for (const auto& l : layers) {
        if (std::strcmp(l.layerName, "VK_LAYER_KHRONOS_validation") == 0) {
            has_validation_layer = true;
            break;
        }
    }

    std::vector<const char*> req_inst_exts;
    if (avail_inst_exts.count(VK_EXT_DEBUG_UTILS_EXTENSION_NAME)) {
        req_inst_exts.push_back(VK_EXT_DEBUG_UTILS_EXTENSION_NAME);
        caps_.has_debug_utils = 1;
    }

    std::vector<const char*> req_layers;
    const char* val_env = std::getenv("KRAIT_VK_VALIDATION");
    if (has_validation_layer && val_env && std::strcmp(val_env, "1") == 0) {
        req_layers.push_back("VK_LAYER_KHRONOS_validation");
        caps_.validation_layer_active = 1;
    }

    VkApplicationInfo app{};
    app.sType = VK_STRUCTURE_TYPE_APPLICATION_INFO;
    app.pApplicationName = "Krait D3D12.X";
    app.apiVersion = VK_API_VERSION_1_3;

    VkInstanceCreateInfo ici{};
    ici.sType = VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO;
    ici.pApplicationInfo = &app;
    ici.enabledExtensionCount = static_cast<uint32_t>(req_inst_exts.size());
    ici.ppEnabledExtensionNames = req_inst_exts.data();
    ici.enabledLayerCount = static_cast<uint32_t>(req_layers.size());
    ici.ppEnabledLayerNames = req_layers.data();

    if (vkCreateInstance(&ici, nullptr, &instance_) != VK_SUCCESS) {
        return false;
    }

    if (caps_.has_debug_utils) {
        auto create_msg = reinterpret_cast<PFN_vkCreateDebugUtilsMessengerEXT>(
            vkGetInstanceProcAddr(instance_, "vkCreateDebugUtilsMessengerEXT"));
        if (create_msg) {
            VkDebugUtilsMessengerCreateInfoEXT mci{};
            mci.sType = VK_STRUCTURE_TYPE_DEBUG_UTILS_MESSENGER_CREATE_INFO_EXT;
            mci.messageSeverity =
                VK_DEBUG_UTILS_MESSAGE_SEVERITY_ERROR_BIT_EXT | VK_DEBUG_UTILS_MESSAGE_SEVERITY_WARNING_BIT_EXT;
            mci.messageType =
                VK_DEBUG_UTILS_MESSAGE_TYPE_VALIDATION_BIT_EXT | VK_DEBUG_UTILS_MESSAGE_TYPE_GENERAL_BIT_EXT;
            mci.pfnUserCallback = &DebugCallback;
            mci.pUserData = this;
            create_msg(instance_, &mci, nullptr, &debug_messenger_);
        }
    }

    uint32_t pd_count = 0;
    vkEnumeratePhysicalDevices(instance_, &pd_count, nullptr);
    if (pd_count == 0) {
        Shutdown();
        return false;
    }
    std::vector<VkPhysicalDevice> pds(pd_count);
    vkEnumeratePhysicalDevices(instance_, &pd_count, pds.data());
    phys_dev_ = pds[gpu_index < pd_count ? gpu_index : 0];

    VkPhysicalDeviceExternalMemoryHostPropertiesEXT host_mem_props{};
    host_mem_props.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_EXTERNAL_MEMORY_HOST_PROPERTIES_EXT;
    VkPhysicalDeviceSubgroupSizeControlProperties subgroup_props{};
    subgroup_props.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SUBGROUP_SIZE_CONTROL_PROPERTIES;
    subgroup_props.pNext = &host_mem_props;
    VkPhysicalDeviceProperties2 props2{};
    props2.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PROPERTIES_2;
    props2.pNext = &subgroup_props;
    vkGetPhysicalDeviceProperties2(phys_dev_, &props2);

    caps_.api_version_major = VK_API_VERSION_MAJOR(props2.properties.apiVersion);
    caps_.api_version_minor = VK_API_VERSION_MINOR(props2.properties.apiVersion);
    caps_.vendor_id = props2.properties.vendorID;
    caps_.device_id = props2.properties.deviceID;
    const size_t name_len = strnlen(props2.properties.deviceName, sizeof(caps_.device_name) - 1);
    std::memcpy(caps_.device_name, props2.properties.deviceName, name_len);
    caps_.device_name[name_len] = '\0';
    caps_.min_subgroup_size = subgroup_props.minSubgroupSize;
    caps_.max_subgroup_size = subgroup_props.maxSubgroupSize;

    vkGetPhysicalDeviceMemoryProperties(phys_dev_, &mem_props_);

    uint32_t qf_count = 0;
    vkGetPhysicalDeviceQueueFamilyProperties(phys_dev_, &qf_count, nullptr);
    std::vector<VkQueueFamilyProperties> qfs(qf_count);
    vkGetPhysicalDeviceQueueFamilyProperties(phys_dev_, &qf_count, qfs.data());
    bool found_qf = false;
    for (uint32_t i = 0; i < qf_count; ++i) {
        if ((qfs[i].queueFlags & VK_QUEUE_GRAPHICS_BIT) && (qfs[i].queueFlags & VK_QUEUE_COMPUTE_BIT)) {
            graphics_queue_family_ = i;
            found_qf = true;
            break;
        }
    }
    if (!found_qf) {
        Shutdown();
        return false;
    }

    uint32_t dev_ext_count = 0;
    vkEnumerateDeviceExtensionProperties(phys_dev_, nullptr, &dev_ext_count, nullptr);
    std::vector<VkExtensionProperties> dev_exts(dev_ext_count);
    vkEnumerateDeviceExtensionProperties(phys_dev_, nullptr, &dev_ext_count, dev_exts.data());
    std::set<std::string> avail_dev_exts;
    for (const auto& e : dev_exts) {
        avail_dev_exts.insert(e.extensionName);
    }

    std::vector<const char*> req_dev_exts;
    auto maybe_enable = [&](const char* name, uint8_t& flag) {
        if (avail_dev_exts.count(name)) {
            req_dev_exts.push_back(name);
            flag = 1;
        }
    };
    maybe_enable(VK_EXT_EXTERNAL_MEMORY_HOST_EXTENSION_NAME, caps_.has_external_host_mem);
    maybe_enable(VK_KHR_BUFFER_DEVICE_ADDRESS_EXTENSION_NAME, caps_.has_buffer_device_address);
    maybe_enable(VK_KHR_DYNAMIC_RENDERING_EXTENSION_NAME, caps_.has_dynamic_rendering);
    maybe_enable(VK_EXT_DESCRIPTOR_BUFFER_EXTENSION_NAME, caps_.has_descriptor_buffer);
    maybe_enable(VK_EXT_MESH_SHADER_EXTENSION_NAME, caps_.has_mesh_shader);
    maybe_enable(VK_KHR_FRAGMENT_SHADING_RATE_EXTENSION_NAME, caps_.has_fragment_shading_rate);
    maybe_enable(VK_KHR_RAY_QUERY_EXTENSION_NAME, caps_.has_ray_query);
    maybe_enable(VK_EXT_SUBGROUP_SIZE_CONTROL_EXTENSION_NAME, caps_.has_subgroup_size_control);
    maybe_enable(VK_EXT_HDR_METADATA_EXTENSION_NAME, caps_.has_hdr_metadata);

    VkPhysicalDeviceVulkan13Features feat13{};
    feat13.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_3_FEATURES;
    feat13.dynamicRendering = VK_TRUE;
    feat13.synchronization2 = VK_TRUE;
    if (caps_.has_subgroup_size_control) {
        feat13.subgroupSizeControl = VK_TRUE;
    }

    VkPhysicalDeviceVulkan12Features feat12{};
    feat12.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_2_FEATURES;
    feat12.pNext = &feat13;
    if (caps_.has_buffer_device_address) {
        feat12.bufferDeviceAddress = VK_TRUE;
    }

    float q_prio = 1.0f;
    VkDeviceQueueCreateInfo qci{};
    qci.sType = VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO;
    qci.queueFamilyIndex = graphics_queue_family_;
    qci.queueCount = 1;
    qci.pQueuePriorities = &q_prio;

    VkDeviceCreateInfo dci{};
    dci.sType = VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO;
    dci.pNext = &feat12;
    dci.queueCreateInfoCount = 1;
    dci.pQueueCreateInfos = &qci;
    dci.enabledExtensionCount = static_cast<uint32_t>(req_dev_exts.size());
    dci.ppEnabledExtensionNames = req_dev_exts.data();
    if (vkCreateDevice(phys_dev_, &dci, nullptr, &device_) != VK_SUCCESS) {
        Shutdown();
        return false;
    }
    vkGetDeviceQueue(device_, graphics_queue_family_, 0, &graphics_queue_);

    VkCommandPoolCreateInfo pci{};
    pci.sType = VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO;
    pci.queueFamilyIndex = graphics_queue_family_;
    pci.flags = VK_COMMAND_POOL_CREATE_RESET_COMMAND_BUFFER_BIT;
    if (vkCreateCommandPool(device_, &pci, nullptr, &immediate_pool_) != VK_SUCCESS) {
        Shutdown();
        return false;
    }

    if (!uma_manager_.Initialize(instance_, phys_dev_, device_, graphics_queue_, graphics_queue_family_,
                                 caps_.has_external_host_mem != 0, caps_.has_buffer_device_address != 0,
                                 host_mem_props.minImportedHostPointerAlignment, &queue_mutex_)) {
        Shutdown();
        return false;
    }
    caps_.uma_tier = static_cast<uint32_t>(uma_manager_.ActiveTier());
    caps_.uma_tracker = static_cast<uint32_t>(uma_manager_.ActiveTracker());

    gpu_detiler_.Initialize(device_);
    CreatePresentPipeline();

    if (caps_.has_debug_utils) {
        fn_begin_label_ = reinterpret_cast<PFN_vkCmdBeginDebugUtilsLabelEXT>(
            vkGetDeviceProcAddr(device_, "vkCmdBeginDebugUtilsLabelEXT"));
        fn_end_label_ = reinterpret_cast<PFN_vkCmdEndDebugUtilsLabelEXT>(
            vkGetDeviceProcAddr(device_, "vkCmdEndDebugUtilsLabelEXT"));
        fn_insert_label_ = reinterpret_cast<PFN_vkCmdInsertDebugUtilsLabelEXT>(
            vkGetDeviceProcAddr(device_, "vkCmdInsertDebugUtilsLabelEXT"));
        const char* pix_env = std::getenv("KRAIT_PIX_LABELS");
        if (pix_env && std::strcmp(pix_env, "1") == 0) {
            pix_labels_enabled_ = true;
            PixSetLabelCallback(&PixLabelTrampoline);
        }
    }

    KraitLogger::Instance().Log(LogChannel::D3d12xs, LogLevel::Info,
                                std::string("created D3D12.X device on ") + caps_.device_name);
    return true;
}

void D3D12DeviceXProxy::Shutdown() {
    if (pix_labels_enabled_) {
        PixSetLabelCallback(nullptr);
        pix_labels_enabled_ = false;
    }
    if (device_ != VK_NULL_HANDLE) {
        vkDeviceWaitIdle(device_);
    }
    gpu_detiler_.Shutdown();
    uma_manager_.Shutdown();
    if (device_ != VK_NULL_HANDLE) {
        if (linear_sampler_ != VK_NULL_HANDLE)
            vkDestroySampler(device_, linear_sampler_, nullptr);
        if (present_pool_ != VK_NULL_HANDLE)
            vkDestroyDescriptorPool(device_, present_pool_, nullptr);
        if (present_pipeline_ != VK_NULL_HANDLE)
            vkDestroyPipeline(device_, present_pipeline_, nullptr);
        if (present_pipeline_layout_ != VK_NULL_HANDLE)
            vkDestroyPipelineLayout(device_, present_pipeline_layout_, nullptr);
        if (present_dsl_ != VK_NULL_HANDLE)
            vkDestroyDescriptorSetLayout(device_, present_dsl_, nullptr);
        if (immediate_pool_ != VK_NULL_HANDLE)
            vkDestroyCommandPool(device_, immediate_pool_, nullptr);
        vkDestroyDevice(device_, nullptr);
    }
    linear_sampler_ = VK_NULL_HANDLE;
    present_pool_ = VK_NULL_HANDLE;
    present_pipeline_ = VK_NULL_HANDLE;
    present_pipeline_layout_ = VK_NULL_HANDLE;
    present_dsl_ = VK_NULL_HANDLE;
    immediate_pool_ = VK_NULL_HANDLE;
    device_ = VK_NULL_HANDLE;
    graphics_queue_ = VK_NULL_HANDLE;

    if (instance_ != VK_NULL_HANDLE) {
        if (debug_messenger_ != VK_NULL_HANDLE) {
            auto destroy_msg = reinterpret_cast<PFN_vkDestroyDebugUtilsMessengerEXT>(
                vkGetInstanceProcAddr(instance_, "vkDestroyDebugUtilsMessengerEXT"));
            if (destroy_msg) {
                destroy_msg(instance_, debug_messenger_, nullptr);
            }
        }
        vkDestroyInstance(instance_, nullptr);
    }
    debug_messenger_ = VK_NULL_HANDLE;
    instance_ = VK_NULL_HANDLE;
    phys_dev_ = VK_NULL_HANDLE;
}

uint32_t D3D12DeviceXProxy::FindMemoryType(uint32_t type_filter, VkMemoryPropertyFlags props) const {
    for (uint32_t i = 0; i < mem_props_.memoryTypeCount; ++i) {
        if ((type_filter & (1u << i)) && ((mem_props_.memoryTypes[i].propertyFlags & props) == props)) {
            return i;
        }
    }
    return UINT32_MAX;
}

bool D3D12DeviceXProxy::CreatePresentPipeline() {
    VkDescriptorSetLayoutBinding b{};
    b.binding = 0;
    b.descriptorType = VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER;
    b.descriptorCount = 1;
    b.stageFlags = VK_SHADER_STAGE_FRAGMENT_BIT;
    VkDescriptorSetLayoutCreateInfo dsl_ci{};
    dsl_ci.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO;
    dsl_ci.bindingCount = 1;
    dsl_ci.pBindings = &b;
    if (vkCreateDescriptorSetLayout(device_, &dsl_ci, nullptr, &present_dsl_) != VK_SUCCESS) {
        return false;
    }

    VkPushConstantRange pcr{VK_SHADER_STAGE_FRAGMENT_BIT, 0, sizeof(PresentPushConstants)};
    VkPipelineLayoutCreateInfo pl_ci{};
    pl_ci.sType = VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO;
    pl_ci.setLayoutCount = 1;
    pl_ci.pSetLayouts = &present_dsl_;
    pl_ci.pushConstantRangeCount = 1;
    pl_ci.pPushConstantRanges = &pcr;
    if (vkCreatePipelineLayout(device_, &pl_ci, nullptr, &present_pipeline_layout_) != VK_SUCCESS) {
        return false;
    }

    if (!CreateGraphicsPipelineSpirv(kPresentQuadVertSpv, sizeof(kPresentQuadVertSpv) / 4, kPresentQuadFragSpv,
                                     sizeof(kPresentQuadFragSpv) / 4, "main", VK_FORMAT_R8G8B8A8_UNORM,
                                     present_pipeline_layout_, &present_pipeline_)) {
        return false;
    }

    VkSamplerCreateInfo sci{};
    sci.sType = VK_STRUCTURE_TYPE_SAMPLER_CREATE_INFO;
    sci.magFilter = VK_FILTER_NEAREST;
    sci.minFilter = VK_FILTER_NEAREST;
    sci.addressModeU = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE;
    sci.addressModeV = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE;
    sci.addressModeW = VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE;
    if (vkCreateSampler(device_, &sci, nullptr, &linear_sampler_) != VK_SUCCESS) {
        return false;
    }

    VkDescriptorPoolSize ps{VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, 256};
    VkDescriptorPoolCreateInfo dpci{};
    dpci.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO;
    dpci.maxSets = 256;
    dpci.poolSizeCount = 1;
    dpci.pPoolSizes = &ps;
    return vkCreateDescriptorPool(device_, &dpci, nullptr, &present_pool_) == VK_SUCCESS;
}

bool D3D12DeviceXProxy::ConfigureVirtualMemory(uint64_t gpu_va_base, uint64_t size) {
    UmaBufferBinding binding{};
    if (size == 0) {
        return false;
    }
    return uma_manager_.EnsureRegionMapped(gpu_va_base, binding);
}

D3D12ResourceXProxy* D3D12DeviceXProxy::CreatePlacedResource(uint64_t gpu_va, const KraitResourceDescX& desc) {
    UmaBufferBinding binding{};
    if (!uma_manager_.EnsureRegionMapped(gpu_va, binding)) {
        return nullptr;
    }
    const uint64_t offset = gpu_va - binding.base_va;
    auto* res = new D3D12ResourceXProxy(this, gpu_va, desc);

    uint64_t range_size = desc.buffer_size;
    if (desc.resource_type == KRAIT_D3D12_RES_TEXTURE2D) {
        KraitXgTexture2DDesc xg_desc{};
        xg_desc.width = desc.width;
        xg_desc.height = desc.height;
        xg_desc.array_size = 1;
        xg_desc.mip_levels = desc.mip_levels > 0 ? desc.mip_levels : 1;
        xg_desc.format = desc.format;
        xg_desc.swizzle_mode = desc.swizzle_mode;
        KraitXgTextureLayout layout{};
        if (!AddrLibGfx10::ComputeSurfaceLayout(xg_desc, device_type_, layout)) {
            res->Release();
            return nullptr;
        }
        range_size = layout.total_size_bytes;
        const VkFormat vk_fmt = ToVulkanFormat(desc.format);
        if (vk_fmt == VK_FORMAT_UNDEFINED) {
            res->Release();
            return nullptr;
        }
        VkImageCreateInfo ici{};
        ici.sType = VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO;
        ici.imageType = VK_IMAGE_TYPE_2D;
        ici.format = vk_fmt;
        ici.extent = {desc.width, desc.height, 1};
        ici.mipLevels = xg_desc.mip_levels;
        ici.arrayLayers = 1;
        ici.samples = VK_SAMPLE_COUNT_1_BIT;
        ici.tiling = VK_IMAGE_TILING_OPTIMAL;
        ici.usage = VK_IMAGE_USAGE_SAMPLED_BIT | VK_IMAGE_USAGE_TRANSFER_DST_BIT | VK_IMAGE_USAGE_TRANSFER_SRC_BIT |
                    VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT;
        ici.initialLayout = VK_IMAGE_LAYOUT_UNDEFINED;
        VkImage img = VK_NULL_HANDLE;
        if (vkCreateImage(device_, &ici, nullptr, &img) != VK_SUCCESS) {
            res->Release();
            return nullptr;
        }
        VkMemoryRequirements req{};
        vkGetImageMemoryRequirements(device_, img, &req);
        uint32_t mt = FindMemoryType(req.memoryTypeBits, VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT);
        if (mt == UINT32_MAX) {
            mt = FindMemoryType(req.memoryTypeBits, 0);
        }
        if (mt == UINT32_MAX) {
            vkDestroyImage(device_, img, nullptr);
            res->Release();
            return nullptr;
        }
        VkMemoryAllocateInfo mai{};
        mai.sType = VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO;
        mai.allocationSize = req.size;
        mai.memoryTypeIndex = mt;
        VkDeviceMemory mem = VK_NULL_HANDLE;
        if (vkAllocateMemory(device_, &mai, nullptr, &mem) != VK_SUCCESS) {
            vkDestroyImage(device_, img, nullptr);
            res->Release();
            return nullptr;
        }
        if (vkBindImageMemory(device_, img, mem, 0) != VK_SUCCESS) {
            vkFreeMemory(device_, mem, nullptr);
            vkDestroyImage(device_, img, nullptr);
            res->Release();
            return nullptr;
        }
        VkImageViewCreateInfo ivci{};
        ivci.sType = VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO;
        ivci.image = img;
        ivci.viewType = VK_IMAGE_VIEW_TYPE_2D;
        ivci.format = vk_fmt;
        ivci.subresourceRange = {VK_IMAGE_ASPECT_COLOR_BIT, 0, xg_desc.mip_levels, 0, 1};
        VkImageView view = VK_NULL_HANDLE;
        if (vkCreateImageView(device_, &ivci, nullptr, &view) != VK_SUCCESS) {
            vkFreeMemory(device_, mem, nullptr);
            vkDestroyImage(device_, img, nullptr);
            res->Release();
            return nullptr;
        }
        res->BindImage(img, mem, view, vk_fmt);
        res->SetTextureLayout(layout);
    }

    if (offset > binding.size || range_size > binding.size - offset ||
        gpu_va > std::numeric_limits<uint64_t>::max() - range_size) {
        res->Release();
        return nullptr;
    }
    res->BindBuffer(binding.buffer, offset, range_size, binding.device_addr != 0 ? (binding.device_addr + offset) : 0);

    {
        std::lock_guard<std::mutex> lock(alias_mutex_);
        const uint64_t end = gpu_va + range_size;
        for (const auto& [p_lo, p_hi] : placed_ranges_) {
            if (gpu_va < p_hi && end > p_lo) {
                res->SetAliased(true);
                break;
            }
        }
        placed_ranges_.emplace_back(gpu_va, end);
    }
    return res;
}

D3D12CommandQueueXProxy* D3D12DeviceXProxy::CreateCommandQueue() {
    auto* q = new D3D12CommandQueueXProxy(this);
    if (!q->Initialize()) {
        q->Release();
        return nullptr;
    }
    return q;
}

D3D12GraphicsCommandListXProxy* D3D12DeviceXProxy::CreateCommandList() {
    auto* l = new D3D12GraphicsCommandListXProxy(this);
    if (!l->Initialize()) {
        l->Release();
        return nullptr;
    }
    return l;
}

D3D12FenceXProxy* D3D12DeviceXProxy::CreateFence(uint64_t initial_value) {
    return new D3D12FenceXProxy(this, initial_value);
}

bool D3D12DeviceXProxy::CreateComputePipelineSpirv(const uint32_t* spirv_words, size_t word_count,
                                                   const char* entry_point, VkPipelineLayout layout,
                                                   VkPipeline* out_pipeline) const {
    if (!spirv_words || word_count == 0 || word_count > (std::numeric_limits<size_t>::max() / sizeof(uint32_t)) ||
        !out_pipeline) {
        return false;
    }
    VkShaderModuleCreateInfo smci{};
    smci.sType = VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO;
    smci.codeSize = word_count * sizeof(uint32_t);
    smci.pCode = spirv_words;
    VkShaderModule mod = VK_NULL_HANDLE;
    if (vkCreateShaderModule(device_, &smci, nullptr, &mod) != VK_SUCCESS) {
        return false;
    }
    VkComputePipelineCreateInfo cpci{};
    cpci.sType = VK_STRUCTURE_TYPE_COMPUTE_PIPELINE_CREATE_INFO;
    cpci.stage.sType = VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO;
    cpci.stage.stage = VK_SHADER_STAGE_COMPUTE_BIT;
    cpci.stage.module = mod;
    cpci.stage.pName = entry_point ? entry_point : "main";
    cpci.layout = layout;
    const VkResult res = vkCreateComputePipelines(device_, VK_NULL_HANDLE, 1, &cpci, nullptr, out_pipeline);
    vkDestroyShaderModule(device_, mod, nullptr);
    return res == VK_SUCCESS;
}

bool D3D12DeviceXProxy::CreateGraphicsPipelineSpirv(const uint32_t* vs_words, size_t vs_word_count,
                                                    const uint32_t* fs_words, size_t fs_word_count,
                                                    const char* entry_point, VkFormat color_format,
                                                    VkPipelineLayout layout, VkPipeline* out_pipeline) const {
    if (!vs_words || !fs_words || vs_word_count == 0 || fs_word_count == 0 ||
        vs_word_count > (std::numeric_limits<size_t>::max() / sizeof(uint32_t)) ||
        fs_word_count > (std::numeric_limits<size_t>::max() / sizeof(uint32_t)) || !out_pipeline) {
        return false;
    }
    VkShaderModule vs_mod = VK_NULL_HANDLE;
    VkShaderModule fs_mod = VK_NULL_HANDLE;
    VkShaderModuleCreateInfo smci{};
    smci.sType = VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO;
    smci.codeSize = vs_word_count * sizeof(uint32_t);
    smci.pCode = vs_words;
    if (vkCreateShaderModule(device_, &smci, nullptr, &vs_mod) != VK_SUCCESS) {
        return false;
    }
    smci.codeSize = fs_word_count * sizeof(uint32_t);
    smci.pCode = fs_words;
    if (vkCreateShaderModule(device_, &smci, nullptr, &fs_mod) != VK_SUCCESS) {
        vkDestroyShaderModule(device_, vs_mod, nullptr);
        return false;
    }

    const char* ep = entry_point ? entry_point : "main";
    VkPipelineShaderStageCreateInfo stages[2]{};
    stages[0].sType = VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO;
    stages[0].stage = VK_SHADER_STAGE_VERTEX_BIT;
    stages[0].module = vs_mod;
    stages[0].pName = ep;
    stages[1].sType = VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO;
    stages[1].stage = VK_SHADER_STAGE_FRAGMENT_BIT;
    stages[1].module = fs_mod;
    stages[1].pName = ep;

    VkPipelineVertexInputStateCreateInfo vi{};
    vi.sType = VK_STRUCTURE_TYPE_PIPELINE_VERTEX_INPUT_STATE_CREATE_INFO;
    VkPipelineInputAssemblyStateCreateInfo ia{};
    ia.sType = VK_STRUCTURE_TYPE_PIPELINE_INPUT_ASSEMBLY_STATE_CREATE_INFO;
    ia.topology = VK_PRIMITIVE_TOPOLOGY_TRIANGLE_LIST;
    VkPipelineViewportStateCreateInfo vp{};
    vp.sType = VK_STRUCTURE_TYPE_PIPELINE_VIEWPORT_STATE_CREATE_INFO;
    vp.viewportCount = 1;
    vp.scissorCount = 1;
    VkPipelineRasterizationStateCreateInfo rs{};
    rs.sType = VK_STRUCTURE_TYPE_PIPELINE_RASTERIZATION_STATE_CREATE_INFO;
    rs.polygonMode = VK_POLYGON_MODE_FILL;
    rs.cullMode = VK_CULL_MODE_NONE;
    rs.frontFace = VK_FRONT_FACE_COUNTER_CLOCKWISE;
    rs.lineWidth = 1.0f;
    VkPipelineMultisampleStateCreateInfo ms{};
    ms.sType = VK_STRUCTURE_TYPE_PIPELINE_MULTISAMPLE_STATE_CREATE_INFO;
    ms.rasterizationSamples = VK_SAMPLE_COUNT_1_BIT;
    VkPipelineColorBlendAttachmentState cba{};
    cba.colorWriteMask =
        VK_COLOR_COMPONENT_R_BIT | VK_COLOR_COMPONENT_G_BIT | VK_COLOR_COMPONENT_B_BIT | VK_COLOR_COMPONENT_A_BIT;
    cba.blendEnable = VK_TRUE;
    cba.srcColorBlendFactor = VK_BLEND_FACTOR_SRC_ALPHA;
    cba.dstColorBlendFactor = VK_BLEND_FACTOR_ONE_MINUS_SRC_ALPHA;
    cba.colorBlendOp = VK_BLEND_OP_ADD;
    cba.srcAlphaBlendFactor = VK_BLEND_FACTOR_ONE;
    cba.dstAlphaBlendFactor = VK_BLEND_FACTOR_ONE_MINUS_SRC_ALPHA;
    cba.alphaBlendOp = VK_BLEND_OP_ADD;
    VkPipelineColorBlendStateCreateInfo cb{};
    cb.sType = VK_STRUCTURE_TYPE_PIPELINE_COLOR_BLEND_STATE_CREATE_INFO;
    cb.attachmentCount = 1;
    cb.pAttachments = &cba;
    VkDynamicState dyn_states[2] = {VK_DYNAMIC_STATE_VIEWPORT, VK_DYNAMIC_STATE_SCISSOR};
    VkPipelineDynamicStateCreateInfo ds{};
    ds.sType = VK_STRUCTURE_TYPE_PIPELINE_DYNAMIC_STATE_CREATE_INFO;
    ds.dynamicStateCount = 2;
    ds.pDynamicStates = dyn_states;

    VkPipelineRenderingCreateInfo rci{};
    rci.sType = VK_STRUCTURE_TYPE_PIPELINE_RENDERING_CREATE_INFO;
    rci.colorAttachmentCount = 1;
    rci.pColorAttachmentFormats = &color_format;

    VkGraphicsPipelineCreateInfo gpci{};
    gpci.sType = VK_STRUCTURE_TYPE_GRAPHICS_PIPELINE_CREATE_INFO;
    gpci.pNext = &rci;
    gpci.stageCount = 2;
    gpci.pStages = stages;
    gpci.pVertexInputState = &vi;
    gpci.pInputAssemblyState = &ia;
    gpci.pViewportState = &vp;
    gpci.pRasterizationState = &rs;
    gpci.pMultisampleState = &ms;
    gpci.pColorBlendState = &cb;
    gpci.pDynamicState = &ds;
    gpci.layout = layout;

    const VkResult res = vkCreateGraphicsPipelines(device_, VK_NULL_HANDLE, 1, &gpci, nullptr, out_pipeline);
    vkDestroyShaderModule(device_, vs_mod, nullptr);
    vkDestroyShaderModule(device_, fs_mod, nullptr);
    return res == VK_SUCCESS;
}

VkFormat D3D12DeviceXProxy::ToVulkanFormat(uint32_t xg_fmt) {
    switch (xg_fmt) {
    case KRAIT_XG_FMT_R8_UNORM:
        return VK_FORMAT_R8_UNORM;
    case KRAIT_XG_FMT_R8G8_UNORM:
        return VK_FORMAT_R8G8_UNORM;
    case KRAIT_XG_FMT_R8G8B8A8_UNORM:
        return VK_FORMAT_R8G8B8A8_UNORM;
    case KRAIT_XG_FMT_B8G8R8A8_UNORM:
        return VK_FORMAT_B8G8R8A8_UNORM;
    case KRAIT_XG_FMT_R16G16B16A16_FLOAT:
        return VK_FORMAT_R16G16B16A16_SFLOAT;
    case KRAIT_XG_FMT_R32G32B32A32_FLOAT:
        return VK_FORMAT_R32G32B32A32_SFLOAT;
    case KRAIT_XG_FMT_R32_UINT:
        return VK_FORMAT_R32_UINT;
    case KRAIT_XG_FMT_BC1_UNORM:
        return VK_FORMAT_BC1_RGBA_UNORM_BLOCK;
    case KRAIT_XG_FMT_BC2_UNORM:
        return VK_FORMAT_BC2_UNORM_BLOCK;
    case KRAIT_XG_FMT_BC3_UNORM:
        return VK_FORMAT_BC3_UNORM_BLOCK;
    case KRAIT_XG_FMT_BC4_UNORM:
        return VK_FORMAT_BC4_UNORM_BLOCK;
    case KRAIT_XG_FMT_BC5_UNORM:
        return VK_FORMAT_BC5_UNORM_BLOCK;
    case KRAIT_XG_FMT_BC6H_UF16:
        return VK_FORMAT_BC6H_UFLOAT_BLOCK;
    case KRAIT_XG_FMT_BC7_UNORM:
        return VK_FORMAT_BC7_UNORM_BLOCK;
    case KRAIT_XG_FMT_D32_FLOAT:
        return VK_FORMAT_D32_SFLOAT;
    case KRAIT_XG_FMT_D24_UNORM_S8_UINT:
        return VK_FORMAT_D24_UNORM_S8_UINT;
    case KRAIT_XG_FMT_R10G10B10A2_UNORM:
        return VK_FORMAT_A2B10G10R10_UNORM_PACK32;
    case KRAIT_XG_FMT_R11G11B10_FLOAT:
        return VK_FORMAT_B10G11R11_UFLOAT_PACK32;
    default:
        return VK_FORMAT_UNDEFINED;
    }
}

bool D3D12DeviceXProxy::RunImmediate(const std::function<void(VkCommandBuffer)>& record) {
    std::lock_guard<std::mutex> lock(immediate_mutex_);
    VkCommandBufferAllocateInfo cbai{};
    cbai.sType = VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO;
    cbai.commandPool = immediate_pool_;
    cbai.level = VK_COMMAND_BUFFER_LEVEL_PRIMARY;
    cbai.commandBufferCount = 1;
    VkCommandBuffer cmd = VK_NULL_HANDLE;
    if (vkAllocateCommandBuffers(device_, &cbai, &cmd) != VK_SUCCESS) {
        return false;
    }
    VkCommandBufferBeginInfo bi{};
    bi.sType = VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO;
    bi.flags = VK_COMMAND_BUFFER_USAGE_ONE_TIME_SUBMIT_BIT;
    vkBeginCommandBuffer(cmd, &bi);
    record(cmd);
    vkEndCommandBuffer(cmd);

    VkFenceCreateInfo fci{};
    fci.sType = VK_STRUCTURE_TYPE_FENCE_CREATE_INFO;
    VkFence fence = VK_NULL_HANDLE;
    vkCreateFence(device_, &fci, nullptr, &fence);
    VkSubmitInfo si{};
    si.sType = VK_STRUCTURE_TYPE_SUBMIT_INFO;
    si.commandBufferCount = 1;
    si.pCommandBuffers = &cmd;
    VkResult res = VK_ERROR_DEVICE_LOST;
    {
        std::lock_guard<std::mutex> qlock(queue_mutex_);
        res = vkQueueSubmit(graphics_queue_, 1, &si, fence);
    }
    if (res == VK_SUCCESS) {
        vkWaitForFences(device_, 1, &fence, VK_TRUE, UINT64_MAX);
    }
    vkDestroyFence(device_, fence, nullptr);
    vkFreeCommandBuffers(device_, immediate_pool_, 1, &cmd);
    return res == VK_SUCCESS;
}

} // namespace krait

extern "C" {

KRAIT_MS_ABI int32_t D3D12XboxCreateDevice(uint32_t gpu_index, uint32_t device_type,
                                           KraitD3D12DeviceXHandle* out_device) {
    if (!out_device) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    auto* dev = new krait::D3D12DeviceXProxy(device_type);
    if (!dev->Initialize(gpu_index)) {
        dev->Release();
        return KRAIT_STATUS_NOT_SUPPORTED;
    }
    *out_device = dev;
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI int32_t D3D12XQueryInterface(void* obj, const struct KraitGuid* iid, void** out_iface) {
    if (!obj || !iid || !out_iface) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    return static_cast<krait::ComProxyBase*>(obj)->QueryInterface(*iid, out_iface);
}

KRAIT_MS_ABI uint32_t D3D12XAddRef(void* obj) {
    return obj ? static_cast<krait::ComProxyBase*>(obj)->AddRef() : 0u;
}

KRAIT_MS_ABI uint32_t D3D12XRelease(void* obj) {
    return obj ? static_cast<krait::ComProxyBase*>(obj)->Release() : 0u;
}

KRAIT_MS_ABI int32_t D3D12XGetCaps(KraitD3D12DeviceXHandle device, struct KraitD3D12XCaps* out_caps) {
    if (!device || !out_caps) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_caps = static_cast<krait::D3D12DeviceXProxy*>(device)->Caps();
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI int32_t D3D12XConfigureVirtualMemory(KraitD3D12DeviceXHandle device, uint64_t gpu_va_base, uint64_t size) {
    if (!device) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    return static_cast<krait::D3D12DeviceXProxy*>(device)->ConfigureVirtualMemory(gpu_va_base, size)
               ? KRAIT_STATUS_SUCCESS
               : KRAIT_STATUS_NO_MEMORY;
}

KRAIT_MS_ABI int32_t D3D12XCreatePlacedResource(KraitD3D12DeviceXHandle device, uint64_t gpu_va,
                                                const struct KraitResourceDescX* desc,
                                                KraitD3D12ResourceXHandle* out_resource) {
    if (!device || !desc || !out_resource) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    auto* r = static_cast<krait::D3D12DeviceXProxy*>(device)->CreatePlacedResource(gpu_va, *desc);
    if (!r) {
        return KRAIT_STATUS_NO_MEMORY;
    }
    *out_resource = r;
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI int32_t D3D12XCreateCommandQueue(KraitD3D12DeviceXHandle device,
                                              KraitD3D12CommandQueueXHandle* out_queue) {
    if (!device || !out_queue) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    auto* q = static_cast<krait::D3D12DeviceXProxy*>(device)->CreateCommandQueue();
    if (!q) {
        return KRAIT_STATUS_NO_MEMORY;
    }
    *out_queue = q;
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI int32_t D3D12XCreateCommandList(KraitD3D12DeviceXHandle device, KraitD3D12CommandListXHandle* out_list) {
    if (!device || !out_list) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    auto* l = static_cast<krait::D3D12DeviceXProxy*>(device)->CreateCommandList();
    if (!l) {
        return KRAIT_STATUS_NO_MEMORY;
    }
    *out_list = l;
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI int32_t D3D12XCreateFence(KraitD3D12DeviceXHandle device, uint64_t initial_value,
                                       KraitD3D12FenceXHandle* out_fence) {
    if (!device || !out_fence) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    auto* f = static_cast<krait::D3D12DeviceXProxy*>(device)->CreateFence(initial_value);
    if (!f) {
        return KRAIT_STATUS_NO_MEMORY;
    }
    *out_fence = f;
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI int32_t D3D12XCreateComputePipelineStateSpirv(KraitD3D12DeviceXHandle device, const uint32_t* spirv_words,
                                                           uint64_t word_count, const char* entry_point,
                                                           uint32_t storage_buffer_bindings,
                                                           uint32_t push_constant_bytes,
                                                           KraitD3D12PipelineStateXHandle* out_pso) {
    if (!device || !spirv_words || word_count == 0 ||
        word_count > (std::numeric_limits<size_t>::max() / sizeof(uint32_t)) || push_constant_bytes > 256u ||
        (push_constant_bytes & 3u) != 0u || !out_pso) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    auto* dev = static_cast<krait::D3D12DeviceXProxy*>(device);
    const uint32_t bcount = std::min(storage_buffer_bindings, 8u);
    VkDescriptorSetLayout dsl = VK_NULL_HANDLE;
    if (bcount > 0) {
        VkDescriptorSetLayoutBinding bindings[8]{};
        for (uint32_t i = 0; i < bcount; ++i) {
            bindings[i].binding = i;
            bindings[i].descriptorType = VK_DESCRIPTOR_TYPE_STORAGE_BUFFER;
            bindings[i].descriptorCount = 1;
            bindings[i].stageFlags = VK_SHADER_STAGE_COMPUTE_BIT;
        }
        VkDescriptorSetLayoutCreateInfo dsl_ci{};
        dsl_ci.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO;
        dsl_ci.bindingCount = bcount;
        dsl_ci.pBindings = bindings;
        if (vkCreateDescriptorSetLayout(dev->Device(), &dsl_ci, nullptr, &dsl) != VK_SUCCESS) {
            return KRAIT_STATUS_NO_MEMORY;
        }
    }
    VkPushConstantRange pcr{VK_SHADER_STAGE_COMPUTE_BIT, 0, push_constant_bytes};
    VkPipelineLayoutCreateInfo pl_ci{};
    pl_ci.sType = VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO;
    pl_ci.setLayoutCount = (dsl != VK_NULL_HANDLE) ? 1u : 0u;
    pl_ci.pSetLayouts = (dsl != VK_NULL_HANDLE) ? &dsl : nullptr;
    pl_ci.pushConstantRangeCount = (push_constant_bytes > 0) ? 1u : 0u;
    pl_ci.pPushConstantRanges = (push_constant_bytes > 0) ? &pcr : nullptr;
    VkPipelineLayout layout = VK_NULL_HANDLE;
    if (vkCreatePipelineLayout(dev->Device(), &pl_ci, nullptr, &layout) != VK_SUCCESS) {
        if (dsl != VK_NULL_HANDLE)
            vkDestroyDescriptorSetLayout(dev->Device(), dsl, nullptr);
        return KRAIT_STATUS_NO_MEMORY;
    }
    VkPipeline pipeline = VK_NULL_HANDLE;
    if (!dev->CreateComputePipelineSpirv(spirv_words, static_cast<size_t>(word_count), entry_point, layout,
                                         &pipeline)) {
        vkDestroyPipelineLayout(dev->Device(), layout, nullptr);
        if (dsl != VK_NULL_HANDLE)
            vkDestroyDescriptorSetLayout(dev->Device(), dsl, nullptr);
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_pso = new krait::D3D12PipelineStateXProxy(dev, true, pipeline, layout, dsl, VK_NULL_HANDLE, bcount,
                                                   push_constant_bytes);
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI int32_t D3D12XCreateGraphicsPipelineStateSpirv(KraitD3D12DeviceXHandle device, const uint32_t* vs_words,
                                                            uint64_t vs_word_count, const uint32_t* fs_words,
                                                            uint64_t fs_word_count, const char* entry_point,
                                                            uint32_t color_xg_format, uint32_t push_constant_bytes,
                                                            KraitD3D12PipelineStateXHandle* out_pso) {
    if (!device || !vs_words || !fs_words || vs_word_count == 0 || fs_word_count == 0 ||
        vs_word_count > (std::numeric_limits<size_t>::max() / sizeof(uint32_t)) ||
        fs_word_count > (std::numeric_limits<size_t>::max() / sizeof(uint32_t)) || push_constant_bytes > 256u ||
        (push_constant_bytes & 3u) != 0u || !out_pso) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    auto* dev = static_cast<krait::D3D12DeviceXProxy*>(device);
    VkFormat vk_fmt = krait::D3D12DeviceXProxy::ToVulkanFormat(color_xg_format);
    if (vk_fmt == VK_FORMAT_UNDEFINED) {
        vk_fmt = VK_FORMAT_R8G8B8A8_UNORM;
    }
    VkPushConstantRange pcr{VK_SHADER_STAGE_VERTEX_BIT | VK_SHADER_STAGE_FRAGMENT_BIT, 0, push_constant_bytes};
    VkPipelineLayoutCreateInfo pl_ci{};
    pl_ci.sType = VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO;
    pl_ci.pushConstantRangeCount = (push_constant_bytes > 0) ? 1u : 0u;
    pl_ci.pPushConstantRanges = (push_constant_bytes > 0) ? &pcr : nullptr;
    VkPipelineLayout layout = VK_NULL_HANDLE;
    if (vkCreatePipelineLayout(dev->Device(), &pl_ci, nullptr, &layout) != VK_SUCCESS) {
        return KRAIT_STATUS_NO_MEMORY;
    }
    VkPipeline pipeline = VK_NULL_HANDLE;
    if (!dev->CreateGraphicsPipelineSpirv(vs_words, static_cast<size_t>(vs_word_count), fs_words,
                                          static_cast<size_t>(fs_word_count), entry_point, vk_fmt, layout, &pipeline)) {
        vkDestroyPipelineLayout(dev->Device(), layout, nullptr);
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_pso = new krait::D3D12PipelineStateXProxy(dev, false, pipeline, layout, VK_NULL_HANDLE, VK_NULL_HANDLE, 0u,
                                                   push_constant_bytes);
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI int32_t D3D12XSetPipelineState(KraitD3D12CommandListXHandle list, KraitD3D12PipelineStateXHandle pso) {
    return (list && static_cast<krait::D3D12GraphicsCommandListXProxy*>(list)->SetPipelineState(
                        static_cast<krait::D3D12PipelineStateXProxy*>(pso)))
               ? KRAIT_STATUS_SUCCESS
               : KRAIT_STATUS_INVALID_PARAMETER;
}

KRAIT_MS_ABI int32_t D3D12XSetComputeRoot32BitConstants(KraitD3D12CommandListXHandle list, uint32_t dword_offset,
                                                        uint32_t num_dwords, const uint32_t* data) {
    return (list && static_cast<krait::D3D12GraphicsCommandListXProxy*>(list)->SetRoot32BitConstants(true, dword_offset,
                                                                                                     num_dwords, data))
               ? KRAIT_STATUS_SUCCESS
               : KRAIT_STATUS_INVALID_PARAMETER;
}

KRAIT_MS_ABI int32_t D3D12XSetGraphicsRoot32BitConstants(KraitD3D12CommandListXHandle list, uint32_t dword_offset,
                                                         uint32_t num_dwords, const uint32_t* data) {
    return (list && static_cast<krait::D3D12GraphicsCommandListXProxy*>(list)->SetRoot32BitConstants(
                        false, dword_offset, num_dwords, data))
               ? KRAIT_STATUS_SUCCESS
               : KRAIT_STATUS_INVALID_PARAMETER;
}

KRAIT_MS_ABI int32_t D3D12XSetComputeRootBufferView(KraitD3D12CommandListXHandle list, uint32_t slot,
                                                    KraitD3D12ResourceXHandle buffer, uint64_t offset) {
    return (list && static_cast<krait::D3D12GraphicsCommandListXProxy*>(list)->SetRootBufferView(
                        true, slot, static_cast<krait::D3D12ResourceXProxy*>(buffer), offset))
               ? KRAIT_STATUS_SUCCESS
               : KRAIT_STATUS_INVALID_PARAMETER;
}

KRAIT_MS_ABI int32_t D3D12XSetGraphicsRootBufferView(KraitD3D12CommandListXHandle list, uint32_t slot,
                                                     KraitD3D12ResourceXHandle buffer, uint64_t offset) {
    return (list && static_cast<krait::D3D12GraphicsCommandListXProxy*>(list)->SetRootBufferView(
                        false, slot, static_cast<krait::D3D12ResourceXProxy*>(buffer), offset))
               ? KRAIT_STATUS_SUCCESS
               : KRAIT_STATUS_INVALID_PARAMETER;
}

KRAIT_MS_ABI int32_t D3D12XDispatch(KraitD3D12CommandListXHandle list, uint32_t gx, uint32_t gy, uint32_t gz) {
    return (list && static_cast<krait::D3D12GraphicsCommandListXProxy*>(list)->Dispatch(gx, gy, gz))
               ? KRAIT_STATUS_SUCCESS
               : KRAIT_STATUS_INVALID_PARAMETER;
}

KRAIT_MS_ABI int32_t D3D12XDrawInstanced(KraitD3D12CommandListXHandle list, uint32_t vertex_count,
                                         uint32_t instance_count, uint32_t start_vertex, uint32_t start_instance) {
    return (list && static_cast<krait::D3D12GraphicsCommandListXProxy*>(list)->DrawInstanced(
                        vertex_count, instance_count, start_vertex, start_instance))
               ? KRAIT_STATUS_SUCCESS
               : KRAIT_STATUS_INVALID_PARAMETER;
}

KRAIT_MS_ABI int32_t D3D12XResetCommandList(KraitD3D12CommandListXHandle list) {
    return (list && static_cast<krait::D3D12GraphicsCommandListXProxy*>(list)->Reset())
               ? KRAIT_STATUS_SUCCESS
               : KRAIT_STATUS_INVALID_PARAMETER;
}

KRAIT_MS_ABI int32_t D3D12XCloseCommandList(KraitD3D12CommandListXHandle list) {
    return (list && static_cast<krait::D3D12GraphicsCommandListXProxy*>(list)->Close())
               ? KRAIT_STATUS_SUCCESS
               : KRAIT_STATUS_INVALID_PARAMETER;
}

KRAIT_MS_ABI int32_t D3D12XClearRenderTarget(KraitD3D12CommandListXHandle list, KraitD3D12ResourceXHandle target,
                                             float r, float g, float b, float a) {
    return (list && static_cast<krait::D3D12GraphicsCommandListXProxy*>(list)->ClearRenderTarget(
                        static_cast<krait::D3D12ResourceXProxy*>(target), r, g, b, a))
               ? KRAIT_STATUS_SUCCESS
               : KRAIT_STATUS_INVALID_PARAMETER;
}

KRAIT_MS_ABI int32_t D3D12XUploadTiledTexture(KraitD3D12CommandListXHandle list, KraitD3D12ResourceXHandle dst_tex,
                                              const void* tiled_src, uint64_t tiled_src_size, uint32_t mip_level,
                                              uint32_t array_slice) {
    return (list &&
            static_cast<krait::D3D12GraphicsCommandListXProxy*>(list)->UploadTiledTexture(
                static_cast<krait::D3D12ResourceXProxy*>(dst_tex), tiled_src, tiled_src_size, mip_level, array_slice))
               ? KRAIT_STATUS_SUCCESS
               : KRAIT_STATUS_INVALID_PARAMETER;
}

KRAIT_MS_ABI int32_t D3D12XWriteBufferImmediate(KraitD3D12CommandListXHandle list, KraitD3D12ResourceXHandle dst_buf,
                                                uint64_t offset, uint32_t value) {
    return (list && static_cast<krait::D3D12GraphicsCommandListXProxy*>(list)->WriteBufferImmediate(
                        static_cast<krait::D3D12ResourceXProxy*>(dst_buf), offset, value))
               ? KRAIT_STATUS_SUCCESS
               : KRAIT_STATUS_INVALID_PARAMETER;
}

KRAIT_MS_ABI int32_t D3D12XCopyBuffer(KraitD3D12CommandListXHandle list, KraitD3D12ResourceXHandle dst_buf,
                                      uint64_t dst_offset, KraitD3D12ResourceXHandle src_buf, uint64_t src_offset,
                                      uint64_t size) {
    return (list && static_cast<krait::D3D12GraphicsCommandListXProxy*>(list)->CopyBuffer(
                        static_cast<krait::D3D12ResourceXProxy*>(dst_buf), dst_offset,
                        static_cast<krait::D3D12ResourceXProxy*>(src_buf), src_offset, size))
               ? KRAIT_STATUS_SUCCESS
               : KRAIT_STATUS_INVALID_PARAMETER;
}

KRAIT_MS_ABI int32_t D3D12XFlushCpuCache(KraitD3D12CommandListXHandle list, uint64_t gpu_va, uint64_t size) {
    return (list && static_cast<krait::D3D12GraphicsCommandListXProxy*>(list)->FlushCpuCache(gpu_va, size))
               ? KRAIT_STATUS_SUCCESS
               : KRAIT_STATUS_INVALID_PARAMETER;
}

KRAIT_MS_ABI int32_t D3D12XInsertWaitUntilIdle(KraitD3D12CommandListXHandle list) {
    return (list && static_cast<krait::D3D12GraphicsCommandListXProxy*>(list)->InsertWaitUntilIdle())
               ? KRAIT_STATUS_SUCCESS
               : KRAIT_STATUS_INVALID_PARAMETER;
}

KRAIT_MS_ABI int32_t D3D12XKickOff(KraitD3D12CommandListXHandle list) {
    return (list && static_cast<krait::D3D12GraphicsCommandListXProxy*>(list)->KickOff())
               ? KRAIT_STATUS_SUCCESS
               : KRAIT_STATUS_INVALID_PARAMETER;
}

KRAIT_MS_ABI int32_t D3D12XSuspend(KraitD3D12CommandListXHandle list) {
    if (list)
        static_cast<krait::D3D12GraphicsCommandListXProxy*>(list)->Suspend();
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI int32_t D3D12XResume(KraitD3D12CommandListXHandle list) {
    if (list)
        static_cast<krait::D3D12GraphicsCommandListXProxy*>(list)->Resume();
    return KRAIT_STATUS_SUCCESS;
}

KRAIT_MS_ABI int32_t D3D12XExecuteCommandLists(KraitD3D12CommandQueueXHandle queue, uint32_t count,
                                               const KraitD3D12CommandListXHandle* lists) {
    if (!queue || !lists) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    return static_cast<krait::D3D12CommandQueueXProxy*>(queue)->ExecuteCommandLists(
               count, reinterpret_cast<krait::D3D12GraphicsCommandListXProxy* const*>(lists))
               ? KRAIT_STATUS_SUCCESS
               : KRAIT_STATUS_INVALID_PARAMETER;
}

KRAIT_MS_ABI int32_t D3D12XSignalFence(KraitD3D12CommandQueueXHandle queue, KraitD3D12FenceXHandle fence,
                                       uint64_t value) {
    return (queue && static_cast<krait::D3D12CommandQueueXProxy*>(queue)->Signal(
                         static_cast<krait::D3D12FenceXProxy*>(fence), value))
               ? KRAIT_STATUS_SUCCESS
               : KRAIT_STATUS_INVALID_PARAMETER;
}

KRAIT_MS_ABI uint64_t D3D12XGetFenceCompletedValue(KraitD3D12FenceXHandle fence) {
    return fence ? static_cast<krait::D3D12FenceXProxy*>(fence)->GetCompletedValue() : 0u;
}

KRAIT_MS_ABI int32_t D3D12XWaitForFence(KraitD3D12FenceXHandle fence, uint64_t value, uint64_t timeout_ns) {
    return (fence && static_cast<krait::D3D12FenceXProxy*>(fence)->WaitForValue(value, timeout_ns))
               ? KRAIT_STATUS_SUCCESS
               : KRAIT_STATUS_INVALID_PARAMETER;
}

KRAIT_MS_ABI int32_t D3D12XRegisterFrameEvents(KraitD3D12CommandQueueXHandle queue, uint64_t target_hz) {
    return (queue && static_cast<krait::D3D12CommandQueueXProxy*>(queue)->RegisterFrameEvents(target_hz))
               ? KRAIT_STATUS_SUCCESS
               : KRAIT_STATUS_INVALID_PARAMETER;
}

KRAIT_MS_ABI int32_t D3D12XWaitFrameEvent(KraitD3D12CommandQueueXHandle queue, uint32_t event_type,
                                          uint64_t* out_frame_index, uint64_t* out_timestamp_ns) {
    if (!queue || !out_frame_index || !out_timestamp_ns) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    return static_cast<krait::D3D12CommandQueueXProxy*>(queue)->WaitFrameEvent(event_type, *out_frame_index,
                                                                               *out_timestamp_ns)
               ? KRAIT_STATUS_SUCCESS
               : KRAIT_STATUS_INVALID_PARAMETER;
}

KRAIT_MS_ABI int32_t D3D12XPresentX(KraitD3D12CommandQueueXHandle queue, const struct KraitPresentParamsX* params) {
    if (!queue || !params) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    return static_cast<krait::D3D12CommandQueueXProxy*>(queue)->PresentX(*params) ? KRAIT_STATUS_SUCCESS
                                                                                  : KRAIT_STATUS_INVALID_PARAMETER;
}

KRAIT_MS_ABI int32_t D3D12XGetRuntimeStats(struct KraitRuntimeStatsSnapshot* out_stats) {
    if (!out_stats) {
        return KRAIT_STATUS_INVALID_PARAMETER;
    }
    *out_stats = krait::KraitRuntimeStats::Instance().Snapshot();
    return KRAIT_STATUS_SUCCESS;
}

} // extern "C"

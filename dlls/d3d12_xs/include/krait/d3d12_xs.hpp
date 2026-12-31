// SPDX-License-Identifier: GPL-3.0-only
#ifndef KRAIT_D3D12_XS_HPP
#define KRAIT_D3D12_XS_HPP

#include <atomic>
#include <cstdint>
#include <functional>
#include <memory>
#include <mutex>
#include <string>
#include <vector>

#include <vulkan/vulkan.h>

#include "krait/uma_manager.hpp"
#include "krait/xg_xs.hpp"
#include "krait_pe_abi.h"

#ifdef __cplusplus
extern "C" {
#endif

typedef void* KraitD3D12DeviceXHandle;
typedef void* KraitD3D12ResourceXHandle;
typedef void* KraitD3D12CommandQueueXHandle;
typedef void* KraitD3D12CommandListXHandle;
typedef void* KraitD3D12FenceXHandle;
typedef void* KraitD3D12PipelineStateXHandle;

#define KRAIT_E_NOINTERFACE ((int32_t)0x80004002u)

struct KraitGuid {
    uint32_t data1;
    uint16_t data2;
    uint16_t data3;
    uint8_t data4[8];
};

enum KraitD3D12ResourceType : uint32_t {
    KRAIT_D3D12_RES_BUFFER = 1,
    KRAIT_D3D12_RES_TEXTURE2D = 2,
};

enum KraitFrameEventType : uint32_t {
    KRAIT_FRAME_EVENT_ORIGIN = 0,
    KRAIT_FRAME_EVENT_VSYNC = 1,
    KRAIT_FRAME_EVENT_PRESENT_COMPLETE = 2,
};

struct KraitD3D12XCaps {
    uint32_t api_version_major;
    uint32_t api_version_minor;
    uint32_t vendor_id;
    uint32_t device_id;
    char device_name[128];
    uint32_t uma_tier;
    uint32_t uma_tracker;
    uint8_t has_external_host_mem;
    uint8_t has_buffer_device_address;
    uint8_t has_dynamic_rendering;
    uint8_t has_descriptor_buffer;
    uint8_t has_mesh_shader;
    uint8_t has_fragment_shading_rate;
    uint8_t has_ray_query;
    uint8_t has_subgroup_size_control;
    uint8_t has_hdr_metadata;
    uint8_t has_debug_utils;
    uint8_t validation_layer_active;
    uint8_t reserved;
    uint32_t min_subgroup_size;
    uint32_t max_subgroup_size;
};

struct KraitResourceDescX {
    uint32_t resource_type;
    uint32_t width;
    uint32_t height;
    uint32_t mip_levels;
    uint32_t format;       /* KraitXgFormat for Texture2D */
    uint32_t swizzle_mode; /* KraitXgSwizzleMode */
    uint64_t buffer_size;
    uint32_t flags;
    uint32_t reserved;
};

struct KraitHdr10Metadata {
    uint16_t red_primary[2];
    uint16_t green_primary[2];
    uint16_t blue_primary[2];
    uint16_t white_point[2];
    uint32_t max_mastering_luminance;
    uint32_t min_mastering_luminance;
    uint16_t max_content_light_level;
    uint16_t max_frame_average_light_level;
};

struct KraitPresentPlaneParams {
    KraitD3D12ResourceXHandle resource;
    uint32_t src_x;
    uint32_t src_y;
    uint32_t src_width;
    uint32_t src_height;
    float tint[4];
};

struct KraitPresentParamsX {
    uint32_t plane_count;
    uint32_t swap_interval; /* 0 = IMMEDIATE/MAILBOX, >=1 = FIFO */
    uint32_t has_hdr_metadata;
    uint32_t reserved;
    struct KraitHdr10Metadata hdr;
    struct KraitPresentPlaneParams planes[2];
};

struct KraitRuntimeStatsSnapshot {
    uint64_t frames_presented;
    double frame_time_p50_ms;
    double frame_time_p99_ms;
    uint64_t shader_cache_hits;
    uint64_t shader_cache_misses;
    double hlsl_compile_ms;
    double spirv_compile_ms;
    uint64_t uma_upload_bytes;
    uint64_t uma_readback_bytes;
    uint64_t uma_fault_count;
    uint64_t dstorage_bytes_read;
    uint64_t validation_error_count;
};

/* Well-known Krait D3D12.X proxy interface GUIDs. */
extern const struct KraitGuid KRAIT_IID_IUnknown;
extern const struct KraitGuid KRAIT_IID_ID3D12DeviceX;
extern const struct KraitGuid KRAIT_IID_ID3D12CommandQueueX;
extern const struct KraitGuid KRAIT_IID_ID3D12GraphicsCommandListX;
extern const struct KraitGuid KRAIT_IID_ID3D12ResourceX;
extern const struct KraitGuid KRAIT_IID_ID3D12FenceX;
extern const struct KraitGuid KRAIT_IID_ID3D12PipelineStateX;

KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t D3D12XboxCreateDevice(uint32_t gpu_index, uint32_t device_type,
                                                           KraitD3D12DeviceXHandle* out_device);

KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t D3D12XQueryInterface(void* obj, const struct KraitGuid* iid, void** out_iface);

KRAIT_DLLEXPORT KRAIT_MS_ABI uint32_t D3D12XAddRef(void* obj);
KRAIT_DLLEXPORT KRAIT_MS_ABI uint32_t D3D12XRelease(void* obj);

KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t D3D12XGetCaps(KraitD3D12DeviceXHandle device, struct KraitD3D12XCaps* out_caps);

KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t D3D12XConfigureVirtualMemory(KraitD3D12DeviceXHandle device, uint64_t gpu_va_base,
                                                                  uint64_t size);

KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t D3D12XCreatePlacedResource(KraitD3D12DeviceXHandle device, uint64_t gpu_va,
                                                                const struct KraitResourceDescX* desc,
                                                                KraitD3D12ResourceXHandle* out_resource);

KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t D3D12XCreateCommandQueue(KraitD3D12DeviceXHandle device,
                                                              KraitD3D12CommandQueueXHandle* out_queue);

KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t D3D12XCreateCommandList(KraitD3D12DeviceXHandle device,
                                                             KraitD3D12CommandListXHandle* out_list);

KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t D3D12XCreateFence(KraitD3D12DeviceXHandle device, uint64_t initial_value,
                                                       KraitD3D12FenceXHandle* out_fence);

KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t D3D12XCreateComputePipelineStateSpirv(
    KraitD3D12DeviceXHandle device, const uint32_t* spirv_words, uint64_t word_count, const char* entry_point,
    uint32_t storage_buffer_bindings, uint32_t push_constant_bytes, KraitD3D12PipelineStateXHandle* out_pso);

KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t D3D12XCreateGraphicsPipelineStateSpirv(
    KraitD3D12DeviceXHandle device, const uint32_t* vs_words, uint64_t vs_word_count, const uint32_t* fs_words,
    uint64_t fs_word_count, const char* entry_point, uint32_t color_xg_format, uint32_t push_constant_bytes,
    KraitD3D12PipelineStateXHandle* out_pso);

KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t D3D12XSetPipelineState(KraitD3D12CommandListXHandle list,
                                                            KraitD3D12PipelineStateXHandle pso);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t D3D12XSetComputeRoot32BitConstants(KraitD3D12CommandListXHandle list,
                                                                        uint32_t dword_offset, uint32_t num_dwords,
                                                                        const uint32_t* data);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t D3D12XSetGraphicsRoot32BitConstants(KraitD3D12CommandListXHandle list,
                                                                         uint32_t dword_offset, uint32_t num_dwords,
                                                                         const uint32_t* data);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t D3D12XSetComputeRootBufferView(KraitD3D12CommandListXHandle list, uint32_t slot,
                                                                    KraitD3D12ResourceXHandle buffer, uint64_t offset);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t D3D12XSetGraphicsRootBufferView(KraitD3D12CommandListXHandle list, uint32_t slot,
                                                                     KraitD3D12ResourceXHandle buffer, uint64_t offset);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t D3D12XDispatch(KraitD3D12CommandListXHandle list, uint32_t gx, uint32_t gy,
                                                    uint32_t gz);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t D3D12XDrawInstanced(KraitD3D12CommandListXHandle list, uint32_t vertex_count,
                                                         uint32_t instance_count, uint32_t start_vertex,
                                                         uint32_t start_instance);

KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t D3D12XResetCommandList(KraitD3D12CommandListXHandle list);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t D3D12XCloseCommandList(KraitD3D12CommandListXHandle list);

KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t D3D12XClearRenderTarget(KraitD3D12CommandListXHandle list,
                                                             KraitD3D12ResourceXHandle target, float r, float g,
                                                             float b, float a);

KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t D3D12XUploadTiledTexture(KraitD3D12CommandListXHandle list,
                                                              KraitD3D12ResourceXHandle dst_tex, const void* tiled_src,
                                                              uint64_t tiled_src_size, uint32_t mip_level,
                                                              uint32_t array_slice);

KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t D3D12XWriteBufferImmediate(KraitD3D12CommandListXHandle list,
                                                                KraitD3D12ResourceXHandle dst_buf, uint64_t offset,
                                                                uint32_t value);

KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t D3D12XCopyBuffer(KraitD3D12CommandListXHandle list,
                                                      KraitD3D12ResourceXHandle dst_buf, uint64_t dst_offset,
                                                      KraitD3D12ResourceXHandle src_buf, uint64_t src_offset,
                                                      uint64_t size);

KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t D3D12XFlushCpuCache(KraitD3D12CommandListXHandle list, uint64_t gpu_va,
                                                         uint64_t size);

KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t D3D12XInsertWaitUntilIdle(KraitD3D12CommandListXHandle list);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t D3D12XKickOff(KraitD3D12CommandListXHandle list);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t D3D12XSuspend(KraitD3D12CommandListXHandle list);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t D3D12XResume(KraitD3D12CommandListXHandle list);

KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t D3D12XExecuteCommandLists(KraitD3D12CommandQueueXHandle queue, uint32_t count,
                                                               const KraitD3D12CommandListXHandle* lists);

KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t D3D12XSignalFence(KraitD3D12CommandQueueXHandle queue,
                                                       KraitD3D12FenceXHandle fence, uint64_t value);

KRAIT_DLLEXPORT KRAIT_MS_ABI uint64_t D3D12XGetFenceCompletedValue(KraitD3D12FenceXHandle fence);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t D3D12XWaitForFence(KraitD3D12FenceXHandle fence, uint64_t value,
                                                        uint64_t timeout_ns);

KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t D3D12XRegisterFrameEvents(KraitD3D12CommandQueueXHandle queue, uint64_t target_hz);

KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t D3D12XWaitFrameEvent(KraitD3D12CommandQueueXHandle queue, uint32_t event_type,
                                                          uint64_t* out_frame_index, uint64_t* out_timestamp_ns);

KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t D3D12XPresentX(KraitD3D12CommandQueueXHandle queue,
                                                    const struct KraitPresentParamsX* params);

KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t D3D12XGetRuntimeStats(struct KraitRuntimeStatsSnapshot* out_stats);

#ifdef __cplusplus
}

namespace krait {

class D3D12DeviceXProxy;
class D3D12ResourceXProxy;
class D3D12CommandQueueXProxy;
class D3D12GraphicsCommandListXProxy;
class D3D12FenceXProxy;

enum class ComProxyKind : uint32_t {
    Device = 1,
    CommandQueue = 2,
    CommandList = 3,
    Resource = 4,
    Fence = 5,
    PipelineState = 6,
};

std::string GuidToString(const KraitGuid& g);
bool GuidEquals(const KraitGuid& a, const KraitGuid& b);

class KraitRuntimeStats {
  public:
    static KraitRuntimeStats& Instance();

    void RecordFrameTimeMs(double ms);
    void RecordShaderCacheHit();
    void RecordShaderCacheMiss();
    void RecordHlslCompileMs(double ms);
    void RecordSpirvCompileMs(double ms);
    void RecordDstorageBytes(uint64_t bytes);
    void SetUmaSnapshot(uint64_t upload_bytes, uint64_t readback_bytes, uint64_t fault_count);
    void SetValidationErrors(uint64_t errors);
    void Reset();

    KraitRuntimeStatsSnapshot Snapshot() const;
    bool ExportToFile(const std::string& path) const;
    void LogSummaryIfEnabled() const;

  private:
    mutable std::mutex mutex_;
    std::vector<double> frame_times_ms_;
    uint64_t frames_presented_ = 0;
    uint64_t shader_cache_hits_ = 0;
    uint64_t shader_cache_misses_ = 0;
    double hlsl_compile_ms_ = 0.0;
    double spirv_compile_ms_ = 0.0;
    uint64_t uma_upload_bytes_ = 0;
    uint64_t uma_readback_bytes_ = 0;
    uint64_t uma_fault_count_ = 0;
    uint64_t dstorage_bytes_read_ = 0;
    uint64_t validation_error_count_ = 0;
};

class ComProxyBase {
  public:
    explicit ComProxyBase(ComProxyKind kind) : kind_(kind) {}
    virtual ~ComProxyBase() = default;

    ComProxyKind Kind() const { return kind_; }
    uint32_t AddRef();
    uint32_t Release();
    virtual int32_t QueryInterface(const KraitGuid& iid, void** out_iface);

  private:
    ComProxyKind kind_;
    std::atomic<uint32_t> ref_count_{1};
};

class D3D12PipelineStateXProxy : public ComProxyBase {
  public:
    D3D12PipelineStateXProxy(D3D12DeviceXProxy* device, bool is_compute, VkPipeline pipeline, VkPipelineLayout layout,
                             VkDescriptorSetLayout dsl, VkDescriptorPool pool, uint32_t binding_count,
                             uint32_t push_constant_bytes);
    ~D3D12PipelineStateXProxy() override;

    int32_t QueryInterface(const KraitGuid& iid, void** out_iface) override;

    bool IsCompute() const { return is_compute_; }
    VkPipeline Pipeline() const { return pipeline_; }
    VkPipelineLayout Layout() const { return layout_; }
    VkDescriptorSetLayout DescLayout() const { return dsl_; }
    VkDescriptorPool DescPool() const { return pool_; }
    uint32_t BindingCount() const { return binding_count_; }
    uint32_t PushConstantBytes() const { return push_constant_bytes_; }

  private:
    D3D12DeviceXProxy* device_ = nullptr;
    bool is_compute_ = true;
    VkPipeline pipeline_ = VK_NULL_HANDLE;
    VkPipelineLayout layout_ = VK_NULL_HANDLE;
    VkDescriptorSetLayout dsl_ = VK_NULL_HANDLE;
    VkDescriptorPool pool_ = VK_NULL_HANDLE;
    uint32_t binding_count_ = 0;
    uint32_t push_constant_bytes_ = 0;
};

class D3D12ResourceXProxy : public ComProxyBase {
  public:
    D3D12ResourceXProxy(D3D12DeviceXProxy* device, uint64_t gpu_va, const KraitResourceDescX& desc);
    ~D3D12ResourceXProxy() override;

    int32_t QueryInterface(const KraitGuid& iid, void** out_iface) override;

    D3D12DeviceXProxy* Device() const { return device_; }
    uint64_t GpuVa() const { return gpu_va_; }
    uint64_t BufferOffset() const { return buffer_offset_; }
    uint64_t BufferSize() const { return buffer_size_; }
    const KraitResourceDescX& Desc() const { return desc_; }
    const KraitXgTextureLayout& TextureLayout() const { return tex_layout_; }

    VkBuffer Buffer() const { return vk_buffer_; }
    VkDeviceAddress DeviceAddress() const { return vk_device_addr_; }
    VkImage Image() const { return vk_image_; }
    VkImageView ImageView() const { return vk_image_view_; }
    VkFormat VulkanFormat() const { return vk_format_; }
    VkImageLayout CurrentLayout() const { return current_layout_; }
    void SetCurrentLayout(VkImageLayout layout) { current_layout_ = layout; }

    bool IsAliased() const { return aliased_; }
    void SetAliased(bool v) { aliased_ = v; }

    void BindBuffer(VkBuffer buf, uint64_t offset, uint64_t size, VkDeviceAddress addr);
    void BindImage(VkImage img, VkDeviceMemory mem, VkImageView view, VkFormat fmt);
    void SetTextureLayout(const KraitXgTextureLayout& layout) { tex_layout_ = layout; }

  private:
    D3D12DeviceXProxy* device_ = nullptr;
    uint64_t gpu_va_ = 0;
    uint64_t buffer_offset_ = 0;
    uint64_t buffer_size_ = 0;
    KraitResourceDescX desc_{};
    KraitXgTextureLayout tex_layout_{};
    bool aliased_ = false;

    VkBuffer vk_buffer_ = VK_NULL_HANDLE;
    VkDeviceAddress vk_device_addr_ = 0;
    VkImage vk_image_ = VK_NULL_HANDLE;
    VkDeviceMemory vk_image_mem_ = VK_NULL_HANDLE;
    VkImageView vk_image_view_ = VK_NULL_HANDLE;
    VkFormat vk_format_ = VK_FORMAT_UNDEFINED;
    VkImageLayout current_layout_ = VK_IMAGE_LAYOUT_UNDEFINED;
};

class D3D12FenceXProxy : public ComProxyBase {
  public:
    D3D12FenceXProxy(D3D12DeviceXProxy* device, uint64_t initial_value);
    ~D3D12FenceXProxy() override;

    int32_t QueryInterface(const KraitGuid& iid, void** out_iface) override;

    VkFence Handle() const { return vk_fence_; }
    uint64_t GetCompletedValue() const;
    void RecordPendingValue(uint64_t value);
    void MarkCompleted(uint64_t value);
    bool WaitForValue(uint64_t value, uint64_t timeout_ns);
    void RegisterReadbackRange(uint64_t va, uint64_t size);

  private:
    D3D12DeviceXProxy* device_ = nullptr;
    VkFence vk_fence_ = VK_NULL_HANDLE;
    mutable std::atomic<uint64_t> completed_value_{0};
    std::atomic<uint64_t> pending_value_{0};
    std::mutex mutex_;
    std::vector<std::pair<uint64_t, uint64_t>> readback_ranges_;
};

class D3D12GraphicsCommandListXProxy : public ComProxyBase {
  public:
    explicit D3D12GraphicsCommandListXProxy(D3D12DeviceXProxy* device);
    ~D3D12GraphicsCommandListXProxy() override;

    int32_t QueryInterface(const KraitGuid& iid, void** out_iface) override;

    bool Initialize();
    VkCommandBuffer Handle() const { return cmd_; }
    bool IsOpen() const { return open_; }

    bool Reset();
    bool Close();
    bool ClearRenderTarget(D3D12ResourceXProxy* target, float r, float g, float b, float a);
    bool UploadTiledTexture(D3D12ResourceXProxy* dst_tex, const void* tiled_src, uint64_t tiled_src_size,
                            uint32_t mip_level, uint32_t array_slice);
    bool CompositeTexturedQuad(D3D12ResourceXProxy* src_tex, VkImage dst_image, VkImageView dst_view,
                               uint32_t dst_width, uint32_t dst_height, const float tint[4], bool clear_first);
    bool WriteBufferImmediate(D3D12ResourceXProxy* dst_buf, uint64_t offset, uint32_t value);
    bool CopyBuffer(D3D12ResourceXProxy* dst_buf, uint64_t dst_offset, D3D12ResourceXProxy* src_buf,
                    uint64_t src_offset, uint64_t size);
    bool FlushCpuCache(uint64_t gpu_va, uint64_t size);
    bool InsertWaitUntilIdle();
    bool KickOff();
    void Suspend();
    void Resume();
    void SetDebugLabel(int kind, const char* label, uint32_t color);
    bool SetPipelineState(D3D12PipelineStateXProxy* pso);
    bool SetRoot32BitConstants(bool compute, uint32_t dword_offset, uint32_t num_dwords, const uint32_t* data);
    bool SetRootBufferView(bool compute, uint32_t slot, D3D12ResourceXProxy* buf, uint64_t offset);
    bool Dispatch(uint32_t gx, uint32_t gy, uint32_t gz);
    bool DrawInstanced(uint32_t vertex_count, uint32_t instance_count, uint32_t start_vertex, uint32_t start_instance);

  private:
    struct TempAllocation {
        VkBuffer buffer = VK_NULL_HANDLE;
        VkDeviceMemory memory = VK_NULL_HANDLE;
    };
    struct RootBufferBinding {
        VkBuffer buffer = VK_NULL_HANDLE;
        uint64_t offset = 0;
        uint64_t range = 0;
    };
    void ReleaseTempAllocations();
    bool AllocateDescriptorSet(VkDescriptorSetLayout dsl, VkDescriptorSet& out_set);
    bool AllocateStagingBuffer(uint64_t size, VkBufferUsageFlags usage, VkBuffer& out_buf, VkDeviceMemory& out_mem,
                               void** out_mapped);
    void TransitionImage(VkImage image, VkImageLayout old_layout, VkImageLayout new_layout);
    void BindRootState(bool compute);

    D3D12DeviceXProxy* device_ = nullptr;
    VkCommandPool pool_ = VK_NULL_HANDLE;
    VkCommandBuffer cmd_ = VK_NULL_HANDLE;
    bool open_ = false;
    std::vector<TempAllocation> temp_allocs_;
    std::vector<VkDescriptorPool> desc_pools_;
    size_t active_desc_pool_ = 0;
    D3D12PipelineStateXProxy* bound_pso_ = nullptr;
    uint32_t compute_constants_[64]{};
    uint32_t graphics_constants_[64]{};
    RootBufferBinding compute_buffers_[8]{};
    RootBufferBinding graphics_buffers_[8]{};
};

class D3D12CommandQueueXProxy : public ComProxyBase {
  public:
    explicit D3D12CommandQueueXProxy(D3D12DeviceXProxy* device);
    ~D3D12CommandQueueXProxy() override;

    int32_t QueryInterface(const KraitGuid& iid, void** out_iface) override;

    bool Initialize();
    VkQueue Handle() const { return queue_; }

    bool ExecuteCommandLists(uint32_t count, D3D12GraphicsCommandListXProxy* const* lists);
    bool Signal(D3D12FenceXProxy* fence, uint64_t value);
    bool RegisterFrameEvents(uint64_t target_hz);
    bool WaitFrameEvent(uint32_t event_type, uint64_t& out_frame_index, uint64_t& out_timestamp_ns);
    bool PresentX(const KraitPresentParamsX& params);
    bool ReadbackPresentedFrame(std::vector<uint8_t>& out_rgba, uint32_t& out_width, uint32_t& out_height);
    const char* LastPresentModeName() const { return last_present_mode_; }
    const KraitHdr10Metadata& LastHdrMetadata() const { return last_hdr_; }
    bool HasLastHdrMetadata() const { return has_last_hdr_; }

  private:
    bool EnsureSwapchainTarget(uint32_t width, uint32_t height);
    void DestroySwapchainTarget();

    D3D12DeviceXProxy* device_ = nullptr;
    VkQueue queue_ = VK_NULL_HANDLE;
    std::mutex submit_mutex_;

    VkImage swap_image_ = VK_NULL_HANDLE;
    VkDeviceMemory swap_mem_ = VK_NULL_HANDLE;
    VkImageView swap_view_ = VK_NULL_HANDLE;
    uint32_t swap_width_ = 0;
    uint32_t swap_height_ = 0;

    uint64_t target_hz_ = 60;
    uint64_t frame_index_ = 0;
    uint64_t last_present_ns_ = 0;
    const char* last_present_mode_ = "FIFO";
    bool has_last_hdr_ = false;
    KraitHdr10Metadata last_hdr_{};
    D3D12GraphicsCommandListXProxy* present_list_ = nullptr;
};

class D3D12DeviceXProxy : public ComProxyBase {
  public:
    explicit D3D12DeviceXProxy(uint32_t device_type);
    ~D3D12DeviceXProxy() override;

    int32_t QueryInterface(const KraitGuid& iid, void** out_iface) override;

    bool Initialize(uint32_t gpu_index);
    void Shutdown();

    VkInstance Instance() const { return instance_; }
    VkPhysicalDevice PhysicalDevice() const { return phys_dev_; }
    VkDevice Device() const { return device_; }
    VkQueue GraphicsQueue() const { return graphics_queue_; }
    std::mutex& QueueMutex() { return queue_mutex_; }
    uint32_t GraphicsQueueFamily() const { return graphics_queue_family_; }
    uint32_t ConsoleDeviceType() const { return device_type_; }
    const KraitD3D12XCaps& Caps() const { return caps_; }
    UmaMemoryManager& UmaManager() { return uma_manager_; }
    XgGpuDetiler& GpuDetiler() { return gpu_detiler_; }

    uint64_t ValidationErrorCount() const { return validation_errors_.load(std::memory_order_relaxed); }
    uint32_t FindMemoryType(uint32_t type_filter, VkMemoryPropertyFlags props) const;
    bool CreatePresentPipeline();
    VkPipeline PresentPipeline() const { return present_pipeline_; }
    VkPipelineLayout PresentPipelineLayout() const { return present_pipeline_layout_; }
    VkDescriptorSetLayout PresentDescLayout() const { return present_dsl_; }
    VkDescriptorPool PresentDescPool() const { return present_pool_; }
    VkSampler LinearSampler() const { return linear_sampler_; }

    bool ConfigureVirtualMemory(uint64_t gpu_va_base, uint64_t size);
    D3D12ResourceXProxy* CreatePlacedResource(uint64_t gpu_va, const KraitResourceDescX& desc);
    D3D12CommandQueueXProxy* CreateCommandQueue();
    D3D12GraphicsCommandListXProxy* CreateCommandList();
    D3D12FenceXProxy* CreateFence(uint64_t initial_value);

    /* Direct SPIR-V pipeline creation matching the vkd3d_proton_xs interface. */
    bool CreateComputePipelineSpirv(const uint32_t* spirv_words, size_t word_count, const char* entry_point,
                                    VkPipelineLayout layout, VkPipeline* out_pipeline) const;
    bool CreateGraphicsPipelineSpirv(const uint32_t* vs_words, size_t vs_word_count, const uint32_t* fs_words,
                                     size_t fs_word_count, const char* entry_point, VkFormat color_format,
                                     VkPipelineLayout layout, VkPipeline* out_pipeline) const;

    PFN_vkCmdBeginDebugUtilsLabelEXT FnBeginLabel() const { return fn_begin_label_; }
    PFN_vkCmdEndDebugUtilsLabelEXT FnEndLabel() const { return fn_end_label_; }
    PFN_vkCmdInsertDebugUtilsLabelEXT FnInsertLabel() const { return fn_insert_label_; }
    bool PixLabelsEnabled() const { return pix_labels_enabled_; }

    static VkFormat ToVulkanFormat(uint32_t xg_fmt);

    /* Synchronous one-shot helper for internal transfers/tests. */
    bool RunImmediate(const std::function<void(VkCommandBuffer)>& record);

  private:
    static VKAPI_ATTR VkBool32 VKAPI_CALL DebugCallback(VkDebugUtilsMessageSeverityFlagBitsEXT severity,
                                                        VkDebugUtilsMessageTypeFlagsEXT types,
                                                        const VkDebugUtilsMessengerCallbackDataEXT* data,
                                                        void* user_data);

    uint32_t device_type_ = KRAIT_CONSOLE_DEVICE_SERIES_X;
    VkInstance instance_ = VK_NULL_HANDLE;
    VkDebugUtilsMessengerEXT debug_messenger_ = VK_NULL_HANDLE;
    VkPhysicalDevice phys_dev_ = VK_NULL_HANDLE;
    VkDevice device_ = VK_NULL_HANDLE;
    VkQueue graphics_queue_ = VK_NULL_HANDLE;
    uint32_t graphics_queue_family_ = 0;
    VkCommandPool immediate_pool_ = VK_NULL_HANDLE;
    std::mutex immediate_mutex_;
    std::mutex queue_mutex_;
    VkPhysicalDeviceMemoryProperties mem_props_{};
    KraitD3D12XCaps caps_{};

    UmaMemoryManager uma_manager_;
    XgGpuDetiler gpu_detiler_;

    VkDescriptorSetLayout present_dsl_ = VK_NULL_HANDLE;
    VkPipelineLayout present_pipeline_layout_ = VK_NULL_HANDLE;
    VkPipeline present_pipeline_ = VK_NULL_HANDLE;
    VkDescriptorPool present_pool_ = VK_NULL_HANDLE;
    VkSampler linear_sampler_ = VK_NULL_HANDLE;

    PFN_vkCmdBeginDebugUtilsLabelEXT fn_begin_label_ = nullptr;
    PFN_vkCmdEndDebugUtilsLabelEXT fn_end_label_ = nullptr;
    PFN_vkCmdInsertDebugUtilsLabelEXT fn_insert_label_ = nullptr;
    bool pix_labels_enabled_ = false;
    std::atomic<uint64_t> validation_errors_{0};

    std::mutex alias_mutex_;
    std::vector<std::pair<uint64_t, uint64_t>> placed_ranges_;
};

} // namespace krait
#endif

#endif // KRAIT_D3D12_XS_HPP

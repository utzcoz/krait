// SPDX-License-Identifier: GPL-3.0-only
#include <stdint.h>

/* Required marker symbol emitted by MSVC-target compilers when floating-point is used with -nodefaultlib. */
int _fltused = 0;

/* kernelx.dll */
struct KraitSystemInfoPe {
    uint32_t processor_count;
    uint32_t physical_core_count;
    uint32_t page_size;
    uint32_t allocation_granularity;
    uint64_t gpu_optimal_bytes;
    uint64_t standard_bytes;
};

__declspec(dllimport) uint32_t XSystemGetDeviceType(void);
__declspec(dllimport) int32_t KraitGetSystemInfo(struct KraitSystemInfoPe* out_info);
__declspec(dllimport) int32_t KraitQueryPerformanceCounter(int64_t* out);
__declspec(dllimport) int32_t KraitQueryPerformanceFrequency(int64_t* out);
__declspec(dllimport) void* XMemVirtualAlloc(void* base, uint64_t size, uint32_t alloc_type, uint32_t protect);
__declspec(dllimport) int32_t XMemVirtualFree(void* base, uint64_t size, uint32_t free_type);

/* WinPixEventRuntime.dll -> pixevt.dll alias */
__declspec(dllimport) void PIXBeginEvent(void* cmd_list, uint32_t color, const char* format);
__declspec(dllimport) void PIXSetMarker(void* cmd_list, uint32_t color, const char* format);
__declspec(dllimport) void PIXEndEvent(void* cmd_list);

/* xg_x.dll -> xg_xs.dll alias */
struct KraitXgTexture2DDescPe {
    uint32_t width;
    uint32_t height;
    uint32_t array_size;
    uint32_t mip_levels;
    uint32_t format;
    uint32_t swizzle_mode;
    uint32_t bind_flags;
    uint32_t sample_count;
};

struct KraitXgMipLayoutPe {
    uint64_t offset_bytes;
    uint64_t slice_pitch_bytes;
    uint32_t width_pixels;
    uint32_t height_pixels;
    uint32_t width_elements;
    uint32_t height_elements;
    uint32_t padded_width_elements;
    uint32_t padded_height_elements;
    uint32_t row_pitch_bytes;
    uint32_t tile_width_elements;
    uint32_t tile_height_elements;
    uint32_t tile_bytes;
    uint32_t pipe_xor_bits;
    uint32_t reserved;
};

struct KraitXgTextureLayoutPe {
    uint64_t total_size_bytes;
    uint64_t alignment_bytes;
    uint32_t swizzle_mode;
    uint32_t device_type;
    uint32_t mip_levels;
    uint32_t array_size;
    struct KraitXgMipLayoutPe mips[16];
};

__declspec(dllimport) uint32_t XGSuggestSwizzleMode(uint32_t format, uint32_t bind_flags, uint32_t sample_count);
__declspec(dllimport) int32_t XGCreateTexture2DComputer(const struct KraitXgTexture2DDescPe* desc, uint32_t device_type,
                                                        void** out_computer);
__declspec(dllimport) int32_t XGComputeTexture2DLayout(void* computer, struct KraitXgTextureLayoutPe* out_layout);
__declspec(dllimport) int32_t XGCopyTexture2DLinearToTiled(void* computer, uint32_t mip_level, uint32_t array_slice,
                                                           const void* linear_src, uint32_t linear_row_pitch,
                                                           void* tiled_dst, uint64_t tiled_dst_size);
__declspec(dllimport) int32_t XGCopyTexture2DTiledToLinear(void* computer, uint32_t mip_level, uint32_t array_slice,
                                                           const void* tiled_src, uint64_t tiled_src_size,
                                                           void* linear_dst, uint32_t linear_row_pitch);
__declspec(dllimport) void XGReleaseTextureComputer(void* computer);

/* d3d12_x.dll -> d3d12_xs.dll alias */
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

struct KraitResourceDescXPe {
    uint32_t resource_type;
    uint32_t width;
    uint32_t height;
    uint32_t mip_levels;
    uint32_t format;
    uint32_t swizzle_mode;
    uint64_t buffer_size;
    uint32_t flags;
    uint32_t reserved;
};

struct KraitHdr10MetadataPe {
    uint16_t red_primary[2];
    uint16_t green_primary[2];
    uint16_t blue_primary[2];
    uint16_t white_point[2];
    uint32_t max_mastering_luminance;
    uint32_t min_mastering_luminance;
    uint16_t max_content_light_level;
    uint16_t max_frame_average_light_level;
};

struct KraitPresentPlaneParamsPe {
    void* resource;
    uint32_t src_x;
    uint32_t src_y;
    uint32_t src_width;
    uint32_t src_height;
    float tint[4];
};

struct KraitPresentParamsXPe {
    uint32_t plane_count;
    uint32_t swap_interval;
    uint32_t has_hdr_metadata;
    uint32_t reserved;
    struct KraitHdr10MetadataPe hdr;
    struct KraitPresentPlaneParamsPe planes[2];
};

struct KraitRuntimeStatsSnapshotPe {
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

__declspec(dllimport) int32_t D3D12XboxCreateDevice(uint32_t gpu_index, uint32_t device_type, void** out_dev);
__declspec(dllimport) int32_t D3D12XGetCaps(void* dev, struct KraitD3D12XCapsPe* out_caps);
__declspec(dllimport) int32_t D3D12XConfigureVirtualMemory(void* dev, uint64_t gpu_va_base, uint64_t size);
__declspec(dllimport) int32_t D3D12XCreatePlacedResource(void* dev, uint64_t gpu_va,
                                                         const struct KraitResourceDescXPe* desc, void** out_res);
__declspec(dllimport) int32_t D3D12XCreateCommandQueue(void* dev, void** out_queue);
__declspec(dllimport) int32_t D3D12XCreateCommandList(void* dev, void** out_list);
__declspec(dllimport) int32_t D3D12XCreateFence(void* dev, uint64_t initial_value, void** out_fence);
__declspec(dllimport) int32_t D3D12XClearRenderTarget(void* list, void* target, float r, float g, float b, float a);
__declspec(dllimport) int32_t D3D12XWriteBufferImmediate(void* list, void* dst_buf, uint64_t offset, uint32_t value);
__declspec(dllimport) int32_t D3D12XCloseCommandList(void* list);
__declspec(dllimport) int32_t D3D12XExecuteCommandLists(void* queue, uint32_t count, void* const* lists);
__declspec(dllimport) int32_t D3D12XSignalFence(void* queue, void* fence, uint64_t value);
__declspec(dllimport) int32_t D3D12XWaitForFence(void* fence, uint64_t value, uint64_t timeout_ns);
__declspec(dllimport) uint64_t D3D12XGetFenceCompletedValue(void* fence);
__declspec(dllimport) int32_t D3D12XPresentX(void* queue, const struct KraitPresentParamsXPe* params);
__declspec(dllimport) int32_t D3D12XGetRuntimeStats(struct KraitRuntimeStatsSnapshotPe* out_stats);
__declspec(dllimport) uint32_t D3D12XRelease(void* obj);

/* dstorage_x.dll -> dstorage_xs.dll alias */
struct KraitDStorageConfigPe {
    uint32_t num_submit_threads;
    uint32_t num_builtin_cpu_decompression_threads;
    uint32_t force_mapping_layer;
    uint32_t disable_bypass_io;
    uint32_t disable_telemetry;
    uint32_t disable_gpu_decompression_metacommand;
    uint32_t disable_gpu_decompression;
};

__declspec(dllimport) int32_t DStorageSetConfiguration(const struct KraitDStorageConfigPe* config);
__declspec(dllimport) int32_t DStorageCreateCompressionCodec(uint32_t compression_format, uint32_t num_threads,
                                                             void** out_codec);
__declspec(dllimport) uint64_t DStorageCodecCompressBufferBound(void* codec, uint64_t uncompressed_size);
__declspec(dllimport) int32_t DStorageCodecCompressBuffer(void* codec, const void* src, uint64_t src_size, void* dst,
                                                          uint64_t dst_size, uint64_t* out_size);
__declspec(dllimport) int32_t DStorageCodecDecompressBuffer(void* codec, const void* src, uint64_t src_size, void* dst,
                                                            uint64_t dst_size, uint64_t* out_size);
__declspec(dllimport) void DStorageReleaseCodec(void* codec);
__declspec(dllimport) int32_t DStorageGetFactory(void** out_factory);
__declspec(dllimport) int32_t DStorageCreateQueue(void* factory, int32_t priority, void* device, void** out_queue);
__declspec(dllimport) int32_t DStorageCreateStatusArray(void* factory, uint32_t capacity, void** out_status);
__declspec(dllimport) void DStorageReleaseStatusArray(void* status);
__declspec(dllimport) void DStorageReleaseQueue(void* queue);
__declspec(dllimport) void DStorageReleaseFactory(void* factory);

/* xaudio2_x.dll -> xaudio2_9.dll alias */
struct KraitWaveFormatExPe {
    uint16_t format_tag;
    uint16_t channels;
    uint32_t samples_per_sec;
    uint32_t avg_bytes_per_sec;
    uint16_t block_align;
    uint16_t bits_per_sample;
    uint16_t cb_size;
};

struct KraitAudioBufferPe {
    uint32_t flags;
    uint32_t audio_bytes;
    const uint8_t* audio_data;
    uint32_t play_begin;
    uint32_t play_length;
    uint32_t loop_begin;
    uint32_t loop_length;
    uint32_t loop_count;
    void* context;
};

__declspec(dllimport) int32_t XAudio2Create(void** out_engine, uint32_t flags);
__declspec(dllimport) void XAudio2Release(void* engine);
__declspec(dllimport) int32_t XAudio2CreateMasteringVoice(void* engine, uint32_t input_channels, uint32_t sample_rate,
                                                          void** out_voice);
__declspec(dllimport) int32_t XAudio2CreateSourceVoice(void* engine, const struct KraitWaveFormatExPe* format,
                                                       const uint8_t* extradata, uint32_t extradata_size,
                                                       void** out_voice);
__declspec(dllimport) void XAudio2DestroyVoice(void* voice);
__declspec(dllimport) int32_t XAudio2SubmitSourceBuffer(void* voice, const struct KraitAudioBufferPe* buffer);
__declspec(dllimport) int32_t XAudio2StartVoice(void* voice);
__declspec(dllimport) uint64_t XAudio2RenderFrames(void* engine, float* out_stereo_pcm, uint64_t max_frames);

__declspec(dllimport) int32_t KraitSpatialAudioClientCreate(void** out_client);
__declspec(dllimport) void KraitSpatialAudioClientRelease(void* client);
__declspec(dllimport) int32_t KraitSpatialAudioActivateStream(void* client, uint32_t sample_rate,
                                                              uint32_t max_dynamic_objects, uint32_t static_mask,
                                                              void** out_stream);
__declspec(dllimport) void KraitSpatialAudioStreamRelease(void* stream);
__declspec(dllimport) int32_t KraitSpatialAudioStreamStart(void* stream);
__declspec(dllimport) int32_t KraitSpatialAudioStreamBeginUpdatingObjects(void* stream, uint32_t* out_avail,
                                                                          uint32_t* out_frames);
__declspec(dllimport) int32_t KraitSpatialAudioStreamEndUpdatingObjects(void* stream);
__declspec(dllimport) int32_t KraitSpatialAudioActivateObject(void* stream, uint32_t object_type, void** out_object);
__declspec(dllimport) void KraitSpatialAudioObjectRelease(void* object);
__declspec(dllimport) int32_t KraitSpatialAudioObjectSetPosition(void* object, float x, float y, float z);
__declspec(dllimport) int32_t KraitSpatialAudioObjectSetVolume(void* object, float volume);
__declspec(dllimport) int32_t KraitSpatialAudioObjectGetBuffer(void* object, float** out_buf, uint32_t* out_frames);
__declspec(dllimport) uint64_t KraitSpatialAudioStreamRenderStereo(void* stream, float* out_stereo_pcm,
                                                                   uint64_t max_frames);

/* xgameruntime.dll */
struct KraitAsyncBlockPe {
    void* queue;
    void* context;
    void* callback;
    int32_t status;
    uint32_t completed;
    void* result_ptr;
};

struct KraitConnectivityHintPe {
    uint32_t connectivity_level;
    uint32_t network_initialized;
    uint32_t iana_interface_type;
    uint32_t is_offline_mode;
};

__declspec(dllimport) int32_t XGameRuntimeInitialize(void);
__declspec(dllimport) void XGameRuntimeUninitialize(void);
__declspec(dllimport) int32_t XUserAddAsync(uint32_t options, struct KraitAsyncBlockPe* async);
__declspec(dllimport) int32_t XUserAddResult(struct KraitAsyncBlockPe* async, void** out_user);
__declspec(dllimport) int32_t XUserGetId(void* user, uint64_t* out_xuid);
__declspec(dllimport) void XUserCloseHandle(void* user);
__declspec(dllimport) int32_t XGameSaveInitializeProvider(void* user, const char* scid, uint32_t sync_on_demand,
                                                          void** provider);
__declspec(dllimport) void XGameSaveCloseProvider(void* provider);
__declspec(dllimport) int32_t XGameSaveCreateContainer(void* provider, const char* name, void** container);
__declspec(dllimport) void XGameSaveCloseContainer(void* container);
__declspec(dllimport) int32_t XGameSaveCreateUpdate(void* container, const char* display_name, void** update);
__declspec(dllimport) int32_t XGameSaveSubmitBlobWrite(void* update, const char* blob_name, const uint8_t* data,
                                                       uint64_t size);
__declspec(dllimport) int32_t XGameSaveSubmitUpdate(void* update);
__declspec(dllimport) void XGameSaveCloseUpdate(void* update);
__declspec(dllimport) int32_t XGameSaveReadBlobData(void* container, const char* blob_name, uint8_t* buffer,
                                                    uint64_t buffer_size, uint64_t* out_read);
__declspec(dllimport) int32_t XNetworkingGetConnectivityHint(struct KraitConnectivityHintPe* out_hint);

/* Static buffers avoid large stack frames in freestanding -nodefaultlib PE32+ code. */
static uint8_t g_tex_linear[64u * 64u * 4u];
static uint8_t g_tex_roundtrip[64u * 64u * 4u];
static uint8_t g_tex_tiled[128u * 1024u];
static uint8_t g_ds_src[4096u];
static uint8_t g_ds_compressed[8192u];
static uint8_t g_ds_roundtrip[4096u];
static float g_audio_src[256u * 2u];
static float g_audio_out[512u * 2u];
static float g_spatial_out[512u * 2u];
static uint8_t g_save_in[128u];
static uint8_t g_save_out[128u];

static void zero_bytes(void* ptr, uint64_t len) {
    volatile uint8_t* p = (volatile uint8_t*)ptr;
    for (uint64_t i = 0u; i < len; ++i) {
        p[i] = 0u;
    }
}

static int32_t test_xg_roundtrip(uint32_t dev_type) {
    if (XGSuggestSwizzleMode(13u, 1u, 1u) != 25u) {
        return 10;
    }
    struct KraitXgTexture2DDescPe desc;
    zero_bytes(&desc, sizeof(desc));
    desc.width = 64u;
    desc.height = 64u;
    desc.array_size = 1u;
    desc.mip_levels = 1u;
    desc.format = 3u;        /* R8G8B8A8_UNORM */
    desc.swizzle_mode = 25u; /* 64KB_S_X */
    desc.bind_flags = 1u;    /* SHADER_RESOURCE */
    desc.sample_count = 1u;

    void* comp = 0;
    if (XGCreateTexture2DComputer(&desc, dev_type, &comp) != 0 || comp == 0) {
        return 11;
    }
    struct KraitXgTextureLayoutPe layout;
    zero_bytes(&layout, sizeof(layout));
    if (XGComputeTexture2DLayout(comp, &layout) != 0 || layout.total_size_bytes == 0u ||
        layout.total_size_bytes > sizeof(g_tex_tiled)) {
        XGReleaseTextureComputer(comp);
        return 12;
    }
    for (uint32_t i = 0u; i < sizeof(g_tex_linear); ++i) {
        g_tex_linear[i] = (uint8_t)((i * 29u + dev_type) & 0xFFu);
        g_tex_roundtrip[i] = 0u;
    }
    if (XGCopyTexture2DLinearToTiled(comp, 0u, 0u, g_tex_linear, 64u * 4u, g_tex_tiled, layout.total_size_bytes) != 0) {
        XGReleaseTextureComputer(comp);
        return 13;
    }
    if (XGCopyTexture2DTiledToLinear(comp, 0u, 0u, g_tex_tiled, layout.total_size_bytes, g_tex_roundtrip, 64u * 4u) !=
        0) {
        XGReleaseTextureComputer(comp);
        return 14;
    }
    XGReleaseTextureComputer(comp);
    for (uint32_t i = 0u; i < sizeof(g_tex_linear); ++i) {
        if (g_tex_roundtrip[i] != g_tex_linear[i]) {
            return 15;
        }
    }
    return 0;
}

static int32_t test_d3d12_pipeline(uint32_t dev_type, uint64_t uma_va, uint64_t uma_size, void** out_dev) {
    void* dev = 0;
    if (D3D12XboxCreateDevice(0u, dev_type, &dev) != 0 || dev == 0) {
        return 20;
    }
    struct KraitD3D12XCapsPe caps;
    zero_bytes(&caps, sizeof(caps));
    if (D3D12XGetCaps(dev, &caps) != 0 || caps.api_version_major < 1u) {
        D3D12XRelease(dev);
        return 21;
    }
    if (D3D12XConfigureVirtualMemory(dev, uma_va, uma_size) != 0) {
        D3D12XRelease(dev);
        return 22;
    }

    struct KraitResourceDescXPe buf_desc;
    zero_bytes(&buf_desc, sizeof(buf_desc));
    buf_desc.resource_type = 1u; /* BUFFER */
    buf_desc.buffer_size = 4096u;
    void* buf = 0;
    if (D3D12XCreatePlacedResource(dev, uma_va, &buf_desc, &buf) != 0 || buf == 0) {
        D3D12XRelease(dev);
        return 23;
    }

    struct KraitResourceDescXPe rt_desc;
    zero_bytes(&rt_desc, sizeof(rt_desc));
    rt_desc.resource_type = 2u; /* TEXTURE2D */
    rt_desc.width = 64u;
    rt_desc.height = 64u;
    rt_desc.mip_levels = 1u;
    rt_desc.format = 3u;        /* R8G8B8A8_UNORM */
    rt_desc.swizzle_mode = 25u; /* 64KB_S_X */
    void* rt = 0;
    if (D3D12XCreatePlacedResource(dev, uma_va + 65536u, &rt_desc, &rt) != 0 || rt == 0) {
        D3D12XRelease(buf);
        D3D12XRelease(dev);
        return 24;
    }

    void* queue = 0;
    void* list = 0;
    void* fence = 0;
    if (D3D12XCreateCommandQueue(dev, &queue) != 0 || D3D12XCreateCommandList(dev, &list) != 0 ||
        D3D12XCreateFence(dev, 0u, &fence) != 0) {
        if (fence) {
            D3D12XRelease(fence);
        }
        if (list) {
            D3D12XRelease(list);
        }
        if (queue) {
            D3D12XRelease(queue);
        }
        D3D12XRelease(rt);
        D3D12XRelease(buf);
        D3D12XRelease(dev);
        return 25;
    }

    int32_t rc = 0;
    if (D3D12XClearRenderTarget(list, rt, 0.25f, 0.50f, 0.75f, 1.0f) != 0 ||
        D3D12XWriteBufferImmediate(list, buf, 0u, 0x1234ABCDu) != 0 || D3D12XCloseCommandList(list) != 0) {
        rc = 26;
    }
    if (rc == 0) {
        void* lists[1] = {list};
        if (D3D12XExecuteCommandLists(queue, 1u, lists) != 0 || D3D12XSignalFence(queue, fence, 1u) != 0 ||
            D3D12XWaitForFence(fence, 1u, 5000000000ULL) != 0 || D3D12XGetFenceCompletedValue(fence) < 1u) {
            rc = 27;
        }
    }
    if (rc == 0) {
        struct KraitPresentParamsXPe present;
        zero_bytes(&present, sizeof(present));
        present.plane_count = 1u;
        present.swap_interval = 0u;
        present.planes[0].resource = rt;
        present.planes[0].src_width = 64u;
        present.planes[0].src_height = 64u;
        present.planes[0].tint[0] = 1.0f;
        present.planes[0].tint[1] = 1.0f;
        present.planes[0].tint[2] = 1.0f;
        present.planes[0].tint[3] = 1.0f;
        if (D3D12XPresentX(queue, &present) != 0) {
            rc = 28;
        }
    }
    if (rc == 0) {
        struct KraitRuntimeStatsSnapshotPe stats;
        zero_bytes(&stats, sizeof(stats));
        if (D3D12XGetRuntimeStats(&stats) != 0 || stats.frames_presented < 1u) {
            rc = 29;
        }
    }

    D3D12XRelease(fence);
    D3D12XRelease(list);
    D3D12XRelease(queue);
    D3D12XRelease(rt);
    D3D12XRelease(buf);
    if (rc != 0) {
        D3D12XRelease(dev);
        return rc;
    }
    *out_dev = dev;
    return 0;
}

static int32_t test_dstorage_gdeflate(void* dev) {
    struct KraitDStorageConfigPe cfg;
    zero_bytes(&cfg, sizeof(cfg));
    cfg.num_submit_threads = 2u;
    cfg.num_builtin_cpu_decompression_threads = 2u;
    if (DStorageSetConfiguration(&cfg) != 0) {
        return 30;
    }

    void* codec = 0;
    if (DStorageCreateCompressionCodec(3u /* GDeflate */, 2u, &codec) != 0 || codec == 0) {
        return 31;
    }
    for (uint32_t i = 0u; i < sizeof(g_ds_src); ++i) {
        g_ds_src[i] = (uint8_t)((i / 8u) ^ (i & 0x0Fu));
        g_ds_roundtrip[i] = 0u;
    }
    uint64_t bound = DStorageCodecCompressBufferBound(codec, sizeof(g_ds_src));
    if (bound == 0u || bound > sizeof(g_ds_compressed)) {
        DStorageReleaseCodec(codec);
        return 32;
    }
    uint64_t comp_sz = 0u;
    uint64_t dec_sz = 0u;
    if (DStorageCodecCompressBuffer(codec, g_ds_src, sizeof(g_ds_src), g_ds_compressed, sizeof(g_ds_compressed),
                                    &comp_sz) != 0 ||
        comp_sz == 0u) {
        DStorageReleaseCodec(codec);
        return 33;
    }
    if (DStorageCodecDecompressBuffer(codec, g_ds_compressed, comp_sz, g_ds_roundtrip, sizeof(g_ds_roundtrip),
                                      &dec_sz) != 0 ||
        dec_sz != sizeof(g_ds_src)) {
        DStorageReleaseCodec(codec);
        return 34;
    }
    DStorageReleaseCodec(codec);
    for (uint32_t i = 0u; i < sizeof(g_ds_src); ++i) {
        if (g_ds_roundtrip[i] != g_ds_src[i]) {
            return 35;
        }
    }

    void* factory = 0;
    void* queue = 0;
    void* status = 0;
    if (DStorageGetFactory(&factory) != 0 || factory == 0) {
        return 36;
    }
    if (DStorageCreateQueue(factory, 0, dev, &queue) != 0 || queue == 0) {
        DStorageReleaseFactory(factory);
        return 37;
    }
    if (DStorageCreateStatusArray(factory, 4u, &status) != 0 || status == 0) {
        DStorageReleaseQueue(queue);
        DStorageReleaseFactory(factory);
        return 38;
    }
    DStorageReleaseStatusArray(status);
    DStorageReleaseQueue(queue);
    DStorageReleaseFactory(factory);
    return 0;
}

static int32_t test_audio_and_spatial(void) {
    void* engine = 0;
    void* master = 0;
    void* src = 0;
    if (XAudio2Create(&engine, 0u) != 0 || engine == 0) {
        return 40;
    }
    if (XAudio2CreateMasteringVoice(engine, 2u, 48000u, &master) != 0 || master == 0) {
        XAudio2Release(engine);
        return 41;
    }
    struct KraitWaveFormatExPe fmt;
    zero_bytes(&fmt, sizeof(fmt));
    fmt.format_tag = 3u; /* IEEE_FLOAT */
    fmt.channels = 2u;
    fmt.samples_per_sec = 48000u;
    fmt.block_align = 8u;
    fmt.bits_per_sample = 32u;
    fmt.avg_bytes_per_sec = 48000u * 8u;
    if (XAudio2CreateSourceVoice(engine, &fmt, 0, 0u, &src) != 0 || src == 0) {
        XAudio2DestroyVoice(master);
        XAudio2Release(engine);
        return 42;
    }
    for (uint32_t i = 0u; i < 256u; ++i) {
        float v = ((float)(i % 32u) - 16.0f) * 0.03125f;
        g_audio_src[i * 2u] = v;
        g_audio_src[i * 2u + 1u] = v;
    }
    struct KraitAudioBufferPe abuf;
    zero_bytes(&abuf, sizeof(abuf));
    abuf.audio_bytes = sizeof(g_audio_src);
    abuf.audio_data = (const uint8_t*)g_audio_src;
    if (XAudio2SubmitSourceBuffer(src, &abuf) != 0 || XAudio2StartVoice(src) != 0) {
        XAudio2DestroyVoice(src);
        XAudio2DestroyVoice(master);
        XAudio2Release(engine);
        return 43;
    }
    zero_bytes(g_audio_out, sizeof(g_audio_out));
    uint64_t rendered = XAudio2RenderFrames(engine, g_audio_out, 256u);
    float energy = 0.0f;
    for (uint32_t i = 0u; i < 256u * 2u; ++i) {
        float s = g_audio_out[i];
        energy += s < 0.0f ? -s : s;
    }
    XAudio2DestroyVoice(src);
    XAudio2DestroyVoice(master);
    XAudio2Release(engine);
    if (rendered == 0u || energy <= 0.001f) {
        return 44;
    }

    void* client = 0;
    void* stream = 0;
    void* obj = 0;
    if (KraitSpatialAudioClientCreate(&client) != 0 || client == 0) {
        return 45;
    }
    if (KraitSpatialAudioActivateStream(client, 48000u, 8u, 0u, &stream) != 0 || stream == 0) {
        KraitSpatialAudioClientRelease(client);
        return 46;
    }
    if (KraitSpatialAudioStreamStart(stream) != 0 || KraitSpatialAudioActivateObject(stream, 1u, &obj) != 0 ||
        obj == 0) {
        KraitSpatialAudioStreamRelease(stream);
        KraitSpatialAudioClientRelease(client);
        return 47;
    }
    KraitSpatialAudioObjectSetPosition(obj, 1.5f, 0.0f, -1.0f);
    KraitSpatialAudioObjectSetVolume(obj, 1.0f);
    uint32_t avail = 0u;
    uint32_t frame_cnt = 0u;
    if (KraitSpatialAudioStreamBeginUpdatingObjects(stream, &avail, &frame_cnt) != 0) {
        KraitSpatialAudioObjectRelease(obj);
        KraitSpatialAudioStreamRelease(stream);
        KraitSpatialAudioClientRelease(client);
        return 48;
    }
    float* obj_buf = 0;
    uint32_t obj_frames = 0u;
    if (KraitSpatialAudioObjectGetBuffer(obj, &obj_buf, &obj_frames) != 0 || obj_buf == 0 || obj_frames == 0u) {
        KraitSpatialAudioStreamEndUpdatingObjects(stream);
        KraitSpatialAudioObjectRelease(obj);
        KraitSpatialAudioStreamRelease(stream);
        KraitSpatialAudioClientRelease(client);
        return 49;
    }
    uint32_t fill = obj_frames < 256u ? obj_frames : 256u;
    for (uint32_t i = 0u; i < fill; ++i) {
        obj_buf[i] = ((float)(i % 16u) - 8.0f) * 0.0625f;
    }
    KraitSpatialAudioStreamEndUpdatingObjects(stream);
    zero_bytes(g_spatial_out, sizeof(g_spatial_out));
    uint64_t sp_rendered = KraitSpatialAudioStreamRenderStereo(stream, g_spatial_out, fill);
    float sp_energy = 0.0f;
    for (uint32_t i = 0u; i < fill * 2u; ++i) {
        float s = g_spatial_out[i];
        sp_energy += s < 0.0f ? -s : s;
    }
    KraitSpatialAudioObjectRelease(obj);
    KraitSpatialAudioStreamRelease(stream);
    KraitSpatialAudioClientRelease(client);
    if (sp_rendered == 0u || sp_energy <= 0.001f) {
        return 50;
    }
    return 0;
}

static int32_t test_gdk_user_and_saves(void) {
    if (XGameRuntimeInitialize() != 0) {
        return 60;
    }
    struct KraitAsyncBlockPe async;
    zero_bytes(&async, sizeof(async));
    void* user = 0;
    uint64_t xuid = 0u;
    if (XUserAddAsync(0u, &async) != 0 || XUserAddResult(&async, &user) != 0 || XUserGetId(user, &xuid) != 0 ||
        xuid == 0u) {
        if (user) {
            XUserCloseHandle(user);
        }
        XGameRuntimeUninitialize();
        return 61;
    }
    struct KraitConnectivityHintPe hint;
    zero_bytes(&hint, sizeof(hint));
    if (XNetworkingGetConnectivityHint(&hint) != 0 || hint.is_offline_mode == 0u) {
        XUserCloseHandle(user);
        XGameRuntimeUninitialize();
        return 62;
    }

    void* prov = 0;
    void* cont = 0;
    void* upd = 0;
    if (XGameSaveInitializeProvider(user, "00000000-0000-0000-0000-00004B525331", 0u, &prov) != 0 || !prov ||
        XGameSaveCreateContainer(prov, "ScarlettE2E", &cont) != 0 || !cont ||
        XGameSaveCreateUpdate(cont, "slot", &upd) != 0 || !upd) {
        if (upd) {
            XGameSaveCloseUpdate(upd);
        }
        if (cont) {
            XGameSaveCloseContainer(cont);
        }
        if (prov) {
            XGameSaveCloseProvider(prov);
        }
        XUserCloseHandle(user);
        XGameRuntimeUninitialize();
        return 63;
    }
    for (uint32_t i = 0u; i < sizeof(g_save_in); ++i) {
        g_save_in[i] = (uint8_t)(i ^ 0xA5u);
        g_save_out[i] = 0u;
    }
    uint64_t bytes_read = 0u;
    int32_t rc = 0;
    if (XGameSaveSubmitBlobWrite(upd, "state.bin", g_save_in, sizeof(g_save_in)) != 0 ||
        XGameSaveSubmitUpdate(upd) != 0) {
        rc = 64;
    }
    XGameSaveCloseUpdate(upd);
    if (rc == 0 && (XGameSaveReadBlobData(cont, "state.bin", g_save_out, sizeof(g_save_out), &bytes_read) != 0 ||
                    bytes_read != sizeof(g_save_in))) {
        rc = 65;
    }
    if (rc == 0) {
        for (uint32_t i = 0u; i < sizeof(g_save_in); ++i) {
            if (g_save_out[i] != g_save_in[i]) {
                rc = 66;
                break;
            }
        }
    }
    XGameSaveCloseContainer(cont);
    XGameSaveCloseProvider(prov);
    XUserCloseHandle(user);
    XGameRuntimeUninitialize();
    return rc;
}

int32_t ScarlettE2EEntry(void) {
    PIXBeginEvent(0, 0xFF2ECC71u, "ScarlettE2E");
    PIXSetMarker(0, 0xFFFFFFFFu, "Init");

    uint32_t dev_type = XSystemGetDeviceType();
    if (dev_type != 1u && dev_type != 2u) {
        PIXEndEvent(0);
        return 1;
    }
    struct KraitSystemInfoPe sys;
    zero_bytes(&sys, sizeof(sys));
    if (KraitGetSystemInfo(&sys) != 0 || sys.processor_count != 14u || sys.physical_core_count != 7u) {
        PIXEndEvent(0);
        return 2;
    }
    int64_t qpc = 0;
    int64_t qpf = 0;
    if (KraitQueryPerformanceCounter(&qpc) == 0 || KraitQueryPerformanceFrequency(&qpf) == 0 || qpf <= 0) {
        PIXEndEvent(0);
        return 3;
    }

    const uint64_t uma_size = 256u * 1024u;
    void* uma = XMemVirtualAlloc(0, uma_size, 0x1000u | 0x2000u | 0x10000000u, 0x04u);
    if (!uma) {
        PIXEndEvent(0);
        return 4;
    }

    int32_t rc = test_xg_roundtrip(dev_type);
    void* dev = 0;
    if (rc == 0) {
        rc = test_d3d12_pipeline(dev_type, (uint64_t)uma, uma_size, &dev);
    }
    if (rc == 0) {
        rc = test_dstorage_gdeflate(dev);
    }
    if (dev) {
        D3D12XRelease(dev);
    }
    if (rc == 0) {
        rc = test_audio_and_spatial();
    }
    if (rc == 0) {
        rc = test_gdk_user_and_saves();
    }

    XMemVirtualFree(uma, 0u, 0x8000u);
    PIXEndEvent(0);
    return rc;
}

// SPDX-License-Identifier: GPL-3.0-only
//
// GStreamer 1.x audio/video decoder plugin backed by host FFmpeg libraries loaded
// dynamically by absolute library directory so Steam/Proton LD_LIBRARY_PATH
// entries cannot shadow host codec support.
//
// Declares only the minimal frozen GStreamer 1.0-1.28 x86-64 C ABI structs
// and resolves GStreamer/GObject symbols at runtime from the already-loaded
// process images (RTLD_NOLOAD) so it works inside Proton's RTLD_LOCAL
// winegstreamer unix library without compile-time GStreamer headers.

#define _GNU_SOURCE

#include <dlfcn.h>
#include <limits.h>
#include <pthread.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <libavcodec/avcodec.h>
#include <libavutil/frame.h>
#include <libavutil/mem.h>
#include <libavutil/channel_layout.h>
#include <libavutil/pixfmt.h>
#include <libavutil/samplefmt.h>

#if !defined(KRAIT_HOST_AVCODEC_LIBDIR) || !defined(KRAIT_HOST_AVUTIL_LIBDIR)
#error "KRAIT_HOST_AVCODEC_LIBDIR and KRAIT_HOST_AVUTIL_LIBDIR must be defined"
#endif

#define KRAIT_STR_INNER(x) #x
#define KRAIT_STR(x) KRAIT_STR_INNER(x)

#define KRAIT_EXPORT __attribute__((visibility("default")))

/* Minimal GStreamer 1.x / GObject 2.x x86-64 ABI constants and structs. */

#define KRAIT_GST_VERSION_MAJOR 1
#define KRAIT_GST_VERSION_MINOR 14
#define KRAIT_GST_RANK_PRIMARY_PLUS 272

#define KRAIT_GST_PAD_SRC 1
#define KRAIT_GST_PAD_SINK 2
#define KRAIT_GST_PAD_ALWAYS 0

#define KRAIT_GST_MAP_READ 1
#define KRAIT_GST_MAP_WRITE 2

#define KRAIT_GST_FLOW_OK 0
#define KRAIT_GST_FLOW_FLUSHING (-2)
#define KRAIT_GST_FLOW_EOS (-3)
#define KRAIT_GST_FLOW_ERROR (-5)

#define KRAIT_GST_CLOCK_TIME_NONE UINT64_MAX

/* GstEventType values (type offset 64 inside GstEvent). */
#define KRAIT_GST_EVENT_TYPE_OFFSET 64
#define KRAIT_GST_EVENT_FLUSH_START 0x0a03u
#define KRAIT_GST_EVENT_FLUSH_STOP 0x1407u
#define KRAIT_GST_EVENT_CAPS 0x320eu
#define KRAIT_GST_EVENT_SEGMENT 0x460eu
#define KRAIT_GST_EVENT_EOS 0x6e0eu

/* GstBuffer timestamp field offsets (64-bit GstMiniObject + pool + offsets). */
#define KRAIT_GST_BUF_PTS_OFFSET 72
#define KRAIT_GST_BUF_DTS_OFFSET 80
#define KRAIT_GST_BUF_DURATION_OFFSET 88

/* GObjectClass::finalize slot offset on 64-bit GObject. */
#define KRAIT_GOBJ_CLASS_FINALIZE_OFFSET 48

typedef size_t KraitGType;
typedef int KraitGBoolean;
typedef void (*KraitGDestroyNotify)(void* data);

typedef struct {
    KraitGType type;
    const char* type_name;
    unsigned int class_size;
    unsigned int instance_size;
} KraitGTypeQuery;

typedef struct {
    uint16_t class_size;
    void* base_init;
    void* base_finalize;
    void (*class_init)(void* g_class, void* class_data);
    void* class_finalize;
    const void* class_data;
    uint16_t instance_size;
    uint16_t n_preallocs;
    void (*instance_init)(void* instance, void* g_class);
    const void* value_table;
} KraitGTypeInfo;

typedef struct {
    void* caps;
    const char* string;
    void* _gst_reserved[4];
} KraitGstStaticCaps;

typedef struct {
    const char* name_template;
    int direction;
    int presence;
    KraitGstStaticCaps static_caps;
} KraitGstStaticPadTemplate;

typedef struct {
    void* memory;
    int flags;
    uint8_t* data;
    size_t size;
    size_t maxsize;
    void* user_data[4];
    void* _gst_reserved[4];
} KraitGstMapInfo;

typedef int (*KraitGstPluginInitFunc)(void* plugin);

typedef struct {
    int major_version;
    int minor_version;
    const char* name;
    const char* description;
    KraitGstPluginInitFunc plugin_init;
    const char* version;
    const char* license;
    const char* source;
    const char* package;
    const char* origin;
    const char* release_datetime;
    void* _gst_reserved[4];
} KraitGstPluginDesc;

typedef int (*KraitGstPadChainFunc)(void* pad, void* parent, void* buffer);
typedef KraitGBoolean (*KraitGstPadEventFunc)(void* pad, void* parent, void* event);
typedef KraitGBoolean (*KraitGstPadQueryFunc)(void* pad, void* parent, void* query);
typedef void (*KraitGObjFinalizeFunc)(void* obj);

/* Runtime-resolved GStreamer and GObject function table. */
typedef struct {
    int loaded;
    void* gobj_handle;
    void* gst_handle;

    void (*g_type_query)(KraitGType type, KraitGTypeQuery* query);
    KraitGType (*g_type_register_static)(KraitGType parent_type, const char* type_name, const KraitGTypeInfo* info,
                                         int flags);
    void* (*g_type_class_peek_parent)(void* g_class);
    void* (*g_value_get_boxed)(const void* value);

    KraitGType (*gst_element_get_type)(void);
    KraitGBoolean (*gst_element_register)(void* plugin, const char* name, unsigned int rank, KraitGType type);
    void (*gst_element_class_set_static_metadata)(void* klass, const char* longname, const char* classification,
                                                  const char* description, const char* author);
    void (*gst_element_class_add_static_pad_template)(void* klass, KraitGstStaticPadTemplate* templ);
    KraitGBoolean (*gst_element_add_pad)(void* element, void* pad);

    void* (*gst_pad_new_from_static_template)(KraitGstStaticPadTemplate* templ, const char* name);
    void (*gst_pad_set_chain_function_full)(void* pad, KraitGstPadChainFunc chain, void* user_data,
                                            KraitGDestroyNotify notify);
    void (*gst_pad_set_event_function_full)(void* pad, KraitGstPadEventFunc event, void* user_data,
                                            KraitGDestroyNotify notify);
    void (*gst_pad_set_query_function_full)(void* pad, KraitGstPadQueryFunc query, void* user_data,
                                            KraitGDestroyNotify notify);
    int (*gst_pad_push)(void* pad, void* buffer);
    KraitGBoolean (*gst_pad_push_event)(void* pad, void* event);
    KraitGBoolean (*gst_pad_event_default)(void* pad, void* parent, void* event);
    KraitGBoolean (*gst_pad_query_default)(void* pad, void* parent, void* query);

    void* (*gst_buffer_new_allocate)(void* allocator, size_t size, void* params);
    KraitGBoolean (*gst_buffer_map)(void* buffer, KraitGstMapInfo* info, int flags);
    void (*gst_buffer_unmap)(void* buffer, KraitGstMapInfo* info);
    void* (*gst_mini_object_ref)(void* obj);
    void (*gst_mini_object_unref)(void* obj);

    void* (*gst_caps_from_string)(const char* string);
    unsigned int (*gst_caps_get_size)(const void* caps);
    void* (*gst_caps_get_structure)(const void* caps, unsigned int index);
    KraitGBoolean (*gst_structure_get_int)(const void* s, const char* fieldname, int* value);
    KraitGBoolean (*gst_structure_get_fraction)(const void* s, const char* fieldname, int* num, int* den);
    const char* (*gst_structure_get_string)(const void* s, const char* fieldname);
    const void* (*gst_structure_get_value)(const void* s, const char* fieldname);
    KraitGBoolean (*g_type_check_value_holds)(const void* value, KraitGType type);
    KraitGType (*gst_buffer_get_type)(void);
    KraitGType (*gst_value_array_get_type)(void);
    unsigned int (*gst_value_array_get_size)(const void* value);
    const void* (*gst_value_array_get_value)(const void* value, unsigned int index);

    void (*gst_event_parse_caps)(void* event, void** caps);
    void* (*gst_event_new_caps)(void* caps);
    KraitGBoolean (*gst_plugin_register_static)(int major_version, int minor_version, const char* name,
                                                const char* description, KraitGstPluginInitFunc init_func,
                                                const char* version, const char* license, const char* source,
                                                const char* package, const char* origin);
} KraitGstApi;

/* Runtime-resolved host FFmpeg function table. */
typedef struct {
    int loaded;
    void* avutil_handle;
    void* avcodec_handle;

    const AVCodec* (*avcodec_find_decoder)(enum AVCodecID id);
    AVCodecContext* (*avcodec_alloc_context3)(const AVCodec* codec);
    int (*avcodec_open2)(AVCodecContext* avctx, const AVCodec* codec, AVDictionary** options);
    void (*avcodec_free_context)(AVCodecContext** avctx);
    void (*avcodec_flush_buffers)(AVCodecContext* avctx);
    int (*avcodec_send_packet)(AVCodecContext* avctx, const AVPacket* avpkt);
    int (*avcodec_receive_frame)(AVCodecContext* avctx, AVFrame* frame);

    AVPacket* (*av_packet_alloc)(void);
    void (*av_packet_free)(AVPacket** pkt);
    void (*av_packet_unref)(AVPacket* pkt);

    AVFrame* (*av_frame_alloc)(void);
    void (*av_frame_free)(AVFrame** frame);
    void (*av_frame_unref)(AVFrame* frame);
    void (*av_frame_move_ref)(AVFrame* dst, AVFrame* src);

    void* (*av_mallocz)(size_t size);
    void (*av_freep)(void* ptr);
} KraitFfmpegApi;

#define KRAIT_SH_NONE 0
#define KRAIT_SH_XIPH 1
#define KRAIT_SH_FIRST 2
#define KRAIT_SH_FLAC 3

typedef struct {
    const char* gst_name;
    const char* type_name;
    const char* long_name;
    const char* description;
    const char* sink_caps;
    enum AVCodecID default_codec_id;
    int is_wmv;
    int is_audio;
    int streamheader_mode;
    const char* classification;
    KraitGstStaticPadTemplate sink_tmpl;
    KraitGstStaticPadTemplate src_tmpl;
    KraitGType parent_type;
    void* parent_class;
    KraitGObjFinalizeFunc parent_finalize;
    unsigned int state_offset;
} KraitCodecSpec;

typedef struct {
    pthread_mutex_t lock;
    const KraitCodecSpec* spec;
    void* sinkpad;
    void* srcpad;

    AVCodecContext* ctx;
    AVPacket* pkt;
    AVFrame* frame;
    enum AVCodecID codec_id;

    int width;
    int height;
    int fps_num;
    int fps_den;
    int par_num;
    int par_den;

    uint8_t* extradata;
    size_t extradata_size;
    uint8_t* in_buf;
    size_t in_buf_cap;

    int sample_rate;
    int channels;
    int block_align;
    int bit_rate;
    int out_rate;
    int out_channels;
    uint64_t out_channel_mask;

    int out_width;
    int out_height;
    int src_caps_sent;
    void* pending_segment;
    uint64_t last_pts;
} KraitAvDecState;

static pthread_mutex_t g_init_lock = PTHREAD_MUTEX_INITIALIZER;
static KraitGstApi g_gst = {0};
static KraitFfmpegApi g_ff = {0};

#define KRAIT_NUM_CODEC_SPECS 20

static KraitCodecSpec g_specs[KRAIT_NUM_CODEC_SPECS] = {
    {
        .gst_name = "kraitavdec_h264",
        .type_name = "KraitAvDecH264",
        .long_name = "Krait FFmpeg H.264 Decoder",
        .description = "Decodes H.264 byte-stream video via host libavcodec",
        .sink_caps = "video/x-h264, stream-format=(string)byte-stream, alignment=(string)au",
        .default_codec_id = AV_CODEC_ID_H264,
        .is_wmv = 0,
        .streamheader_mode = KRAIT_SH_NONE,
        .classification = "Codec/Decoder/Video",
    },
    {
        .gst_name = "kraitavdec_hevc",
        .type_name = "KraitAvDecHevc",
        .long_name = "Krait FFmpeg HEVC Decoder",
        .description = "Decodes HEVC byte-stream video via host libavcodec",
        .sink_caps = "video/x-h265, stream-format=(string)byte-stream, alignment=(string)au",
        .default_codec_id = AV_CODEC_ID_HEVC,
        .is_wmv = 0,
        .streamheader_mode = KRAIT_SH_NONE,
        .classification = "Codec/Decoder/Video",
    },
    {
        .gst_name = "kraitavdec_mpeg4",
        .type_name = "KraitAvDecMpeg4",
        .long_name = "Krait FFmpeg MPEG-4 Decoder",
        .description = "Decodes MPEG-4 Part 2 elementary video via host libavcodec",
        .sink_caps = "video/mpeg, mpegversion=(int)4, systemstream=(boolean)false",
        .default_codec_id = AV_CODEC_ID_MPEG4,
        .is_wmv = 0,
        .streamheader_mode = KRAIT_SH_NONE,
        .classification = "Codec/Decoder/Video",
    },
    {
        .gst_name = "kraitavdec_mpeg2",
        .type_name = "KraitAvDecMpeg2",
        .long_name = "Krait FFmpeg MPEG-1/2 Decoder",
        .description = "Decodes MPEG-1/2 elementary video via host libavcodec",
        .sink_caps = "video/mpeg, mpegversion=(int){ 1, 2 }, systemstream=(boolean)false",
        .default_codec_id = AV_CODEC_ID_MPEG2VIDEO,
        .is_wmv = 0,
        .streamheader_mode = KRAIT_SH_NONE,
        .classification = "Codec/Decoder/Video",
    },
    {
        .gst_name = "kraitavdec_wmv",
        .type_name = "KraitAvDecWmv",
        .long_name = "Krait FFmpeg WMV/VC-1 Decoder",
        .description = "Decodes WMV1/WMV2/WMV3/VC-1 video via host libavcodec",
        .sink_caps = "video/x-wmv, wmvversion=(int){ 1, 2, 3 }",
        .default_codec_id = AV_CODEC_ID_WMV3,
        .is_wmv = 1,
        .streamheader_mode = KRAIT_SH_NONE,
        .classification = "Codec/Decoder/Video",
    },
    {
        .gst_name = "kraitavdec_vp8",
        .type_name = "KraitAvDecVp8",
        .long_name = "Krait FFmpeg VP8 Decoder",
        .description = "Decodes VP8 video via host libavcodec",
        .sink_caps = "video/x-vp8",
        .default_codec_id = AV_CODEC_ID_VP8,
        .is_wmv = 0,
        .streamheader_mode = KRAIT_SH_NONE,
        .classification = "Codec/Decoder/Video",
    },
    {
        .gst_name = "kraitavdec_vp9",
        .type_name = "KraitAvDecVp9",
        .long_name = "Krait FFmpeg VP9 Decoder",
        .description = "Decodes VP9 video via host libavcodec",
        .sink_caps = "video/x-vp9",
        .default_codec_id = AV_CODEC_ID_VP9,
        .is_wmv = 0,
        .streamheader_mode = KRAIT_SH_NONE,
        .classification = "Codec/Decoder/Video",
    },
    {
        .gst_name = "kraitavdec_theora",
        .type_name = "KraitAvDecTheora",
        .long_name = "Krait FFmpeg Theora Decoder",
        .description = "Decodes Theora video via host libavcodec",
        .sink_caps = "video/x-theora",
        .default_codec_id = AV_CODEC_ID_THEORA,
        .is_wmv = 0,
        .streamheader_mode = KRAIT_SH_XIPH,
        .classification = "Codec/Decoder/Video",
    },
    {
        .gst_name = "kraitavdec_av1",
        .type_name = "KraitAvDecAv1",
        .long_name = "Krait FFmpeg AV1 Decoder",
        .description = "Decodes AV1 video via host libavcodec",
        .sink_caps = "video/x-av1",
        .default_codec_id = AV_CODEC_ID_AV1,
        .is_wmv = 0,
        .streamheader_mode = KRAIT_SH_NONE,
        .classification = "Codec/Decoder/Video",
    },
    {
        .gst_name = "kraitavdec_mjpeg",
        .type_name = "KraitAvDecMjpeg",
        .long_name = "Krait FFmpeg MJPEG Decoder",
        .description = "Decodes Motion-JPEG video via host libavcodec",
        .sink_caps = "image/jpeg",
        .default_codec_id = AV_CODEC_ID_MJPEG,
        .is_wmv = 0,
        .streamheader_mode = KRAIT_SH_NONE,
        .classification = "Codec/Decoder/Video",
    },
    {
        .gst_name = "kraitavdec_aac",
        .type_name = "KraitAvDecAac",
        .long_name = "Krait FFmpeg AAC Decoder",
        .description = "Decodes AAC audio via host libavcodec",
        .sink_caps = "audio/mpeg, mpegversion=(int){ 2, 4 }",
        .default_codec_id = AV_CODEC_ID_AAC,
        .is_wmv = 0,
        .is_audio = 1,
        .streamheader_mode = KRAIT_SH_NONE,
        .classification = "Codec/Decoder/Audio",
    },
    {
        .gst_name = "kraitavdec_mpega",
        .type_name = "KraitAvDecMpegAudio",
        .long_name = "Krait FFmpeg MPEG Audio Decoder",
        .description = "Decodes MPEG-1 Layer 1/2/3 audio via host libavcodec",
        .sink_caps = "audio/mpeg, mpegversion=(int)1",
        .default_codec_id = AV_CODEC_ID_MP3,
        .is_wmv = 0,
        .is_audio = 1,
        .streamheader_mode = KRAIT_SH_NONE,
        .classification = "Codec/Decoder/Audio",
    },
    {
        .gst_name = "kraitavdec_wma",
        .type_name = "KraitAvDecWma",
        .long_name = "Krait FFmpeg WMA Decoder",
        .description = "Decodes WMA v1/v2/Pro/Lossless audio via host libavcodec",
        .sink_caps = "audio/x-wma, wmaversion=(int){ 1, 2, 3, 4 }",
        .default_codec_id = AV_CODEC_ID_WMAV2,
        .is_wmv = 0,
        .is_audio = 1,
        .streamheader_mode = KRAIT_SH_NONE,
        .classification = "Codec/Decoder/Audio",
    },
    {
        .gst_name = "kraitavdec_ac3",
        .type_name = "KraitAvDecAc3",
        .long_name = "Krait FFmpeg AC-3 Decoder",
        .description = "Decodes AC-3 audio via host libavcodec",
        .sink_caps = "audio/x-ac3",
        .default_codec_id = AV_CODEC_ID_AC3,
        .is_wmv = 0,
        .is_audio = 1,
        .streamheader_mode = KRAIT_SH_NONE,
        .classification = "Codec/Decoder/Audio",
    },
    {
        .gst_name = "kraitavdec_eac3",
        .type_name = "KraitAvDecEac3",
        .long_name = "Krait FFmpeg E-AC-3 Decoder",
        .description = "Decodes E-AC-3 audio via host libavcodec",
        .sink_caps = "audio/x-eac3",
        .default_codec_id = AV_CODEC_ID_EAC3,
        .is_wmv = 0,
        .is_audio = 1,
        .streamheader_mode = KRAIT_SH_NONE,
        .classification = "Codec/Decoder/Audio",
    },
    {
        .gst_name = "kraitavdec_opus",
        .type_name = "KraitAvDecOpus",
        .long_name = "Krait FFmpeg Opus Decoder",
        .description = "Decodes Opus audio via host libavcodec",
        .sink_caps = "audio/x-opus",
        .default_codec_id = AV_CODEC_ID_OPUS,
        .is_wmv = 0,
        .is_audio = 1,
        .streamheader_mode = KRAIT_SH_FIRST,
        .classification = "Codec/Decoder/Audio",
    },
    {
        .gst_name = "kraitavdec_vorbis",
        .type_name = "KraitAvDecVorbis",
        .long_name = "Krait FFmpeg Vorbis Decoder",
        .description = "Decodes Vorbis audio via host libavcodec",
        .sink_caps = "audio/x-vorbis",
        .default_codec_id = AV_CODEC_ID_VORBIS,
        .is_wmv = 0,
        .is_audio = 1,
        .streamheader_mode = KRAIT_SH_XIPH,
        .classification = "Codec/Decoder/Audio",
    },
    {
        .gst_name = "kraitavdec_flac",
        .type_name = "KraitAvDecFlac",
        .long_name = "Krait FFmpeg FLAC Decoder",
        .description = "Decodes FLAC audio via host libavcodec",
        .sink_caps = "audio/x-flac",
        .default_codec_id = AV_CODEC_ID_FLAC,
        .is_wmv = 0,
        .is_audio = 1,
        .streamheader_mode = KRAIT_SH_FLAC,
        .classification = "Codec/Decoder/Audio",
    },
    {
        .gst_name = "kraitavdec_alac",
        .type_name = "KraitAvDecAlac",
        .long_name = "Krait FFmpeg ALAC Decoder",
        .description = "Decodes ALAC audio via host libavcodec",
        .sink_caps = "audio/x-alac",
        .default_codec_id = AV_CODEC_ID_ALAC,
        .is_wmv = 0,
        .is_audio = 1,
        .streamheader_mode = KRAIT_SH_NONE,
        .classification = "Codec/Decoder/Audio",
    },
    {
        .gst_name = "kraitavdec_adpcm",
        .type_name = "KraitAvDecAdpcm",
        .long_name = "Krait FFmpeg ADPCM Decoder",
        .description = "Decodes Microsoft and IMA WAV ADPCM audio via host libavcodec",
        .sink_caps = "audio/x-adpcm, layout=(string){ microsoft, dvi }",
        .default_codec_id = AV_CODEC_ID_ADPCM_MS,
        .is_wmv = 0,
        .is_audio = 1,
        .streamheader_mode = KRAIT_SH_NONE,
        .classification = "Codec/Decoder/Audio",
    },
};

static inline uint32_t krait_gst_event_type(const void* event) {
    uint32_t t = 0;
    memcpy(&t, (const uint8_t*)event + KRAIT_GST_EVENT_TYPE_OFFSET, sizeof(t));
    return t;
}

static inline uint64_t krait_gst_buf_get_u64(const void* buf, size_t offset) {
    uint64_t v = 0;
    memcpy(&v, (const uint8_t*)buf + offset, sizeof(v));
    return v;
}

static inline void krait_gst_buf_set_u64(void* buf, size_t offset, uint64_t v) {
    memcpy((uint8_t*)buf + offset, &v, sizeof(v));
}

static int krait_load_sym(void* handle, const char* name, void** out) {
    void* sym = dlsym(handle, name);
    if (!sym) {
        return -1;
    }
    *out = sym;
    return 0;
}

#define LOAD_SYM(handle, tbl, field)                                                                                   \
    do {                                                                                                               \
        void* _p = NULL;                                                                                               \
        if (krait_load_sym((handle), #field, &_p) != 0) {                                                              \
            rc = -1;                                                                                                   \
            break;                                                                                                     \
        }                                                                                                              \
        memcpy(&(tbl).field, &_p, sizeof(_p));                                                                         \
    } while (0)

static void* krait_dlopen_prefer_loaded(const char* soname) {
    void* h = dlopen(soname, RTLD_LAZY | RTLD_NOLOAD);
    if (!h) {
        h = dlopen(soname, RTLD_LAZY | RTLD_LOCAL);
    }
    return h;
}

static int krait_gst_load_runtime(void) {
    pthread_mutex_lock(&g_init_lock);
    if (g_gst.loaded) {
        pthread_mutex_unlock(&g_init_lock);
        return 0;
    }

    g_gst.gobj_handle = krait_dlopen_prefer_loaded("libgobject-2.0.so.0");
    g_gst.gst_handle = krait_dlopen_prefer_loaded("libgstreamer-1.0.so.0");
    if (!g_gst.gobj_handle || !g_gst.gst_handle) {
        if (g_gst.gobj_handle) {
            dlclose(g_gst.gobj_handle);
            g_gst.gobj_handle = NULL;
        }
        if (g_gst.gst_handle) {
            dlclose(g_gst.gst_handle);
            g_gst.gst_handle = NULL;
        }
        pthread_mutex_unlock(&g_init_lock);
        return -1;
    }

    int rc = 0;
    do {
        void* tmp = NULL;
        if (krait_load_sym(g_gst.gobj_handle, "g_type_query", &tmp) != 0) {
            rc = -1;
            break;
        }
        memcpy(&g_gst.g_type_query, &tmp, sizeof(tmp));
        if (krait_load_sym(g_gst.gobj_handle, "g_type_register_static", &tmp) != 0) {
            rc = -1;
            break;
        }
        memcpy(&g_gst.g_type_register_static, &tmp, sizeof(tmp));
        if (krait_load_sym(g_gst.gobj_handle, "g_type_class_peek_parent", &tmp) != 0) {
            rc = -1;
            break;
        }
        memcpy(&g_gst.g_type_class_peek_parent, &tmp, sizeof(tmp));
        if (krait_load_sym(g_gst.gobj_handle, "g_value_get_boxed", &tmp) != 0) {
            rc = -1;
            break;
        }
        memcpy(&g_gst.g_value_get_boxed, &tmp, sizeof(tmp));

        LOAD_SYM(g_gst.gst_handle, g_gst, gst_element_get_type);
        LOAD_SYM(g_gst.gst_handle, g_gst, gst_element_register);
        LOAD_SYM(g_gst.gst_handle, g_gst, gst_element_class_set_static_metadata);
        LOAD_SYM(g_gst.gst_handle, g_gst, gst_element_class_add_static_pad_template);
        LOAD_SYM(g_gst.gst_handle, g_gst, gst_element_add_pad);
        LOAD_SYM(g_gst.gst_handle, g_gst, gst_pad_new_from_static_template);
        LOAD_SYM(g_gst.gst_handle, g_gst, gst_pad_set_chain_function_full);
        LOAD_SYM(g_gst.gst_handle, g_gst, gst_pad_set_event_function_full);
        LOAD_SYM(g_gst.gst_handle, g_gst, gst_pad_set_query_function_full);
        LOAD_SYM(g_gst.gst_handle, g_gst, gst_pad_push);
        LOAD_SYM(g_gst.gst_handle, g_gst, gst_pad_push_event);
        LOAD_SYM(g_gst.gst_handle, g_gst, gst_pad_event_default);
        LOAD_SYM(g_gst.gst_handle, g_gst, gst_pad_query_default);
        LOAD_SYM(g_gst.gst_handle, g_gst, gst_buffer_new_allocate);
        LOAD_SYM(g_gst.gst_handle, g_gst, gst_buffer_map);
        LOAD_SYM(g_gst.gst_handle, g_gst, gst_buffer_unmap);
        LOAD_SYM(g_gst.gst_handle, g_gst, gst_mini_object_ref);
        LOAD_SYM(g_gst.gst_handle, g_gst, gst_mini_object_unref);
        LOAD_SYM(g_gst.gst_handle, g_gst, gst_caps_from_string);
        LOAD_SYM(g_gst.gst_handle, g_gst, gst_caps_get_structure);
        LOAD_SYM(g_gst.gst_handle, g_gst, gst_structure_get_int);
        LOAD_SYM(g_gst.gst_handle, g_gst, gst_structure_get_fraction);
        LOAD_SYM(g_gst.gst_handle, g_gst, gst_structure_get_string);
        LOAD_SYM(g_gst.gst_handle, g_gst, gst_structure_get_value);
        {
            void* _opt = NULL;
            if (krait_load_sym(g_gst.gobj_handle, "g_type_check_value_holds", &_opt) == 0) {
                memcpy(&g_gst.g_type_check_value_holds, &_opt, sizeof(_opt));
            }
            _opt = NULL;
            if (krait_load_sym(g_gst.gst_handle, "gst_caps_get_size", &_opt) == 0) {
                memcpy(&g_gst.gst_caps_get_size, &_opt, sizeof(_opt));
            }
            _opt = NULL;
            if (krait_load_sym(g_gst.gst_handle, "gst_buffer_get_type", &_opt) == 0) {
                memcpy(&g_gst.gst_buffer_get_type, &_opt, sizeof(_opt));
            }
            _opt = NULL;
            if (krait_load_sym(g_gst.gst_handle, "gst_value_array_get_type", &_opt) == 0) {
                memcpy(&g_gst.gst_value_array_get_type, &_opt, sizeof(_opt));
            }
            _opt = NULL;
            if (krait_load_sym(g_gst.gst_handle, "gst_value_array_get_size", &_opt) == 0) {
                memcpy(&g_gst.gst_value_array_get_size, &_opt, sizeof(_opt));
            }
            _opt = NULL;
            if (krait_load_sym(g_gst.gst_handle, "gst_value_array_get_value", &_opt) == 0) {
                memcpy(&g_gst.gst_value_array_get_value, &_opt, sizeof(_opt));
            }
        }
        LOAD_SYM(g_gst.gst_handle, g_gst, gst_event_parse_caps);
        LOAD_SYM(g_gst.gst_handle, g_gst, gst_event_new_caps);
        LOAD_SYM(g_gst.gst_handle, g_gst, gst_plugin_register_static);
    } while (0);

    if (rc == 0) {
        g_gst.loaded = 1;
    } else {
        if (g_gst.gobj_handle) {
            dlclose(g_gst.gobj_handle);
            g_gst.gobj_handle = NULL;
        }
        if (g_gst.gst_handle) {
            dlclose(g_gst.gst_handle);
            g_gst.gst_handle = NULL;
        }
    }
    pthread_mutex_unlock(&g_init_lock);
    return rc;
}

static int krait_ff_load(void) {
    pthread_mutex_lock(&g_init_lock);
    if (g_ff.loaded) {
        pthread_mutex_unlock(&g_init_lock);
        return 0;
    }

    const char* avutil_abs = KRAIT_HOST_AVUTIL_LIBDIR "/libavutil.so." KRAIT_STR(LIBAVUTIL_VERSION_MAJOR);
    const char* avutil_name = "libavutil.so." KRAIT_STR(LIBAVUTIL_VERSION_MAJOR);
    const char* avcodec_abs = KRAIT_HOST_AVCODEC_LIBDIR "/libavcodec.so." KRAIT_STR(LIBAVCODEC_VERSION_MAJOR);
    const char* avcodec_name = "libavcodec.so." KRAIT_STR(LIBAVCODEC_VERSION_MAJOR);

    g_ff.avutil_handle = dlopen(avutil_abs, RTLD_NOW | RTLD_LOCAL);
    if (!g_ff.avutil_handle) {
        const char* err_abs = dlerror();
        g_ff.avutil_handle = dlopen(avutil_name, RTLD_NOW | RTLD_LOCAL);
        if (!g_ff.avutil_handle) {
            fprintf(stderr, "[kraitavdec] failed to load %s (%s) or %s (%s)\n", avutil_abs,
                    err_abs ? err_abs : "unknown error", avutil_name, dlerror() ? dlerror() : "unknown error");
        }
    }
    g_ff.avcodec_handle = dlopen(avcodec_abs, RTLD_NOW | RTLD_LOCAL);
    if (!g_ff.avcodec_handle) {
        const char* err_abs = dlerror();
        g_ff.avcodec_handle = dlopen(avcodec_name, RTLD_NOW | RTLD_LOCAL);
        if (!g_ff.avcodec_handle) {
            fprintf(stderr, "[kraitavdec] failed to load %s (%s) or %s (%s)\n", avcodec_abs,
                    err_abs ? err_abs : "unknown error", avcodec_name, dlerror() ? dlerror() : "unknown error");
        }
    }
    if (!g_ff.avutil_handle || !g_ff.avcodec_handle) {
        if (g_ff.avutil_handle) {
            dlclose(g_ff.avutil_handle);
            g_ff.avutil_handle = NULL;
        }
        if (g_ff.avcodec_handle) {
            dlclose(g_ff.avcodec_handle);
            g_ff.avcodec_handle = NULL;
        }
        pthread_mutex_unlock(&g_init_lock);
        return -1;
    }

    int rc = 0;
    do {
        void* tmp = NULL;
        if (krait_load_sym(g_ff.avcodec_handle, "avcodec_find_decoder", &tmp) != 0) {
            rc = -1;
            break;
        }
        memcpy(&g_ff.avcodec_find_decoder, &tmp, sizeof(tmp));
        if (krait_load_sym(g_ff.avcodec_handle, "avcodec_alloc_context3", &tmp) != 0) {
            rc = -1;
            break;
        }
        memcpy(&g_ff.avcodec_alloc_context3, &tmp, sizeof(tmp));
        if (krait_load_sym(g_ff.avcodec_handle, "avcodec_open2", &tmp) != 0) {
            rc = -1;
            break;
        }
        memcpy(&g_ff.avcodec_open2, &tmp, sizeof(tmp));
        if (krait_load_sym(g_ff.avcodec_handle, "avcodec_free_context", &tmp) != 0) {
            rc = -1;
            break;
        }
        memcpy(&g_ff.avcodec_free_context, &tmp, sizeof(tmp));
        if (krait_load_sym(g_ff.avcodec_handle, "avcodec_flush_buffers", &tmp) != 0) {
            rc = -1;
            break;
        }
        memcpy(&g_ff.avcodec_flush_buffers, &tmp, sizeof(tmp));
        if (krait_load_sym(g_ff.avcodec_handle, "avcodec_send_packet", &tmp) != 0) {
            rc = -1;
            break;
        }
        memcpy(&g_ff.avcodec_send_packet, &tmp, sizeof(tmp));
        if (krait_load_sym(g_ff.avcodec_handle, "avcodec_receive_frame", &tmp) != 0) {
            rc = -1;
            break;
        }
        memcpy(&g_ff.avcodec_receive_frame, &tmp, sizeof(tmp));
        if (krait_load_sym(g_ff.avcodec_handle, "av_packet_alloc", &tmp) != 0) {
            rc = -1;
            break;
        }
        memcpy(&g_ff.av_packet_alloc, &tmp, sizeof(tmp));
        if (krait_load_sym(g_ff.avcodec_handle, "av_packet_free", &tmp) != 0) {
            rc = -1;
            break;
        }
        memcpy(&g_ff.av_packet_free, &tmp, sizeof(tmp));
        if (krait_load_sym(g_ff.avcodec_handle, "av_packet_unref", &tmp) != 0) {
            rc = -1;
            break;
        }
        memcpy(&g_ff.av_packet_unref, &tmp, sizeof(tmp));

        if (krait_load_sym(g_ff.avutil_handle, "av_frame_alloc", &tmp) != 0) {
            rc = -1;
            break;
        }
        memcpy(&g_ff.av_frame_alloc, &tmp, sizeof(tmp));
        if (krait_load_sym(g_ff.avutil_handle, "av_frame_free", &tmp) != 0) {
            rc = -1;
            break;
        }
        memcpy(&g_ff.av_frame_free, &tmp, sizeof(tmp));
        if (krait_load_sym(g_ff.avutil_handle, "av_frame_unref", &tmp) != 0) {
            rc = -1;
            break;
        }
        memcpy(&g_ff.av_frame_unref, &tmp, sizeof(tmp));
        if (krait_load_sym(g_ff.avutil_handle, "av_frame_move_ref", &tmp) != 0) {
            rc = -1;
            break;
        }
        memcpy(&g_ff.av_frame_move_ref, &tmp, sizeof(tmp));
        if (krait_load_sym(g_ff.avutil_handle, "av_mallocz", &tmp) != 0) {
            rc = -1;
            break;
        }
        memcpy(&g_ff.av_mallocz, &tmp, sizeof(tmp));
        if (krait_load_sym(g_ff.avutil_handle, "av_freep", &tmp) != 0) {
            rc = -1;
            break;
        }
        memcpy(&g_ff.av_freep, &tmp, sizeof(tmp));
    } while (0);

    if (rc == 0) {
        g_ff.loaded = 1;
    } else {
        if (g_ff.avutil_handle) {
            dlclose(g_ff.avutil_handle);
            g_ff.avutil_handle = NULL;
        }
        if (g_ff.avcodec_handle) {
            dlclose(g_ff.avcodec_handle);
            g_ff.avcodec_handle = NULL;
        }
    }
    pthread_mutex_unlock(&g_init_lock);
    return rc;
}

static size_t krait_abs_stride(int ls) {
    return ls < 0 ? (size_t)(-(int64_t)ls) : (size_t)ls;
}

static size_t krait_nv12_stride(int width) {
    if (width <= 0) {
        return 0;
    }
    return ((size_t)width + 3u) & ~3u;
}

static size_t krait_nv12_total_size(int width, int height) {
    if (width <= 0 || height <= 0) {
        return 0;
    }
    size_t stride = krait_nv12_stride(width);
    size_t h2 = ((size_t)height + 1u) & ~1u;
    size_t uv_h = h2 / 2u;
    if (stride == 0 || h2 > SIZE_MAX / stride) {
        return 0;
    }
    size_t y_plane = stride * h2;
    if (uv_h > SIZE_MAX / stride) {
        return 0;
    }
    size_t uv_plane = stride * uv_h;
    if (y_plane > SIZE_MAX - uv_plane) {
        return 0;
    }
    return y_plane + uv_plane;
}

static int krait_pack_frame_nv12(const AVFrame* frame, uint8_t* dst, size_t dst_size) {
    if (!frame || !dst || frame->width <= 0 || frame->height <= 0) {
        return -1;
    }
    size_t uw = (size_t)frame->width;
    size_t uh = (size_t)frame->height;
    size_t stride = krait_nv12_stride(frame->width);
    size_t h2 = (uh + 1u) & ~1u;
    size_t uv_h = h2 / 2u;
    size_t total = krait_nv12_total_size(frame->width, frame->height);
    if (total == 0 || dst_size < total) {
        return -1;
    }
    size_t y_plane_size = stride * h2;

    uint8_t* y_dst = dst;
    uint8_t* uv_dst = dst + y_plane_size;
    size_t cw = (uw + 1u) / 2u;
    size_t ch = (uh + 1u) / 2u;
    size_t y_pad = stride - uw;
    size_t uv_bytes = cw * 2u;
    size_t uv_pad = stride - uv_bytes;

    switch (frame->format) {
    case AV_PIX_FMT_NV12: {
        if (!frame->data[0] || !frame->data[1] || krait_abs_stride(frame->linesize[0]) < uw ||
            krait_abs_stride(frame->linesize[1]) < uv_bytes) {
            return -1;
        }
        for (size_t row = 0; row < uh; ++row) {
            uint8_t* out = y_dst + row * stride;
            memcpy(out, frame->data[0] + (ptrdiff_t)row * (ptrdiff_t)frame->linesize[0], uw);
            if (y_pad > 0) {
                memset(out + uw, 0, y_pad);
            }
        }
        for (size_t row = 0; row < ch; ++row) {
            uint8_t* out = uv_dst + row * stride;
            memcpy(out, frame->data[1] + (ptrdiff_t)row * (ptrdiff_t)frame->linesize[1], uv_bytes);
            if (uv_pad > 0) {
                memset(out + uv_bytes, 0, uv_pad);
            }
        }
        break;
    }
    case AV_PIX_FMT_YUV420P:
    case AV_PIX_FMT_YUVJ420P: {
        if (!frame->data[0] || !frame->data[1] || !frame->data[2] || krait_abs_stride(frame->linesize[0]) < uw ||
            krait_abs_stride(frame->linesize[1]) < cw || krait_abs_stride(frame->linesize[2]) < cw) {
            return -1;
        }
        for (size_t row = 0; row < uh; ++row) {
            uint8_t* out = y_dst + row * stride;
            memcpy(out, frame->data[0] + (ptrdiff_t)row * (ptrdiff_t)frame->linesize[0], uw);
            if (y_pad > 0) {
                memset(out + uw, 0, y_pad);
            }
        }
        for (size_t row = 0; row < ch; ++row) {
            const uint8_t* u_src = frame->data[1] + (ptrdiff_t)row * (ptrdiff_t)frame->linesize[1];
            const uint8_t* v_src = frame->data[2] + (ptrdiff_t)row * (ptrdiff_t)frame->linesize[2];
            uint8_t* uv_row = uv_dst + row * stride;
            size_t col = 0;
            while (col + 4u <= cw) {
                uint64_t packed = (uint64_t)u_src[col] | ((uint64_t)v_src[col] << 8) |
                                  ((uint64_t)u_src[col + 1u] << 16) | ((uint64_t)v_src[col + 1u] << 24) |
                                  ((uint64_t)u_src[col + 2u] << 32) | ((uint64_t)v_src[col + 2u] << 40) |
                                  ((uint64_t)u_src[col + 3u] << 48) | ((uint64_t)v_src[col + 3u] << 56);
                memcpy(uv_row + col * 2u, &packed, sizeof(packed));
                col += 4u;
            }
            for (; col < cw; ++col) {
                uv_row[col * 2u] = u_src[col];
                uv_row[col * 2u + 1u] = v_src[col];
            }
            if (uv_pad > 0) {
                memset(uv_row + uv_bytes, 0, uv_pad);
            }
        }
        break;
    }
#ifdef AV_PIX_FMT_P010LE
    case AV_PIX_FMT_P010LE: {
        if (!frame->data[0] || !frame->data[1] || krait_abs_stride(frame->linesize[0]) < uw * 2u ||
            krait_abs_stride(frame->linesize[1]) < uv_bytes * 2u) {
            return -1;
        }
        for (size_t row = 0; row < uh; ++row) {
            const uint8_t* y_src = frame->data[0] + (ptrdiff_t)row * (ptrdiff_t)frame->linesize[0];
            uint8_t* y_row = y_dst + row * stride;
            for (size_t col = 0; col < uw; ++col) {
                uint16_t sample = 0;
                memcpy(&sample, y_src + col * 2u, sizeof(sample));
                y_row[col] = (uint8_t)(sample >> 8);
            }
            if (y_pad > 0) {
                memset(y_row + uw, 0, y_pad);
            }
        }
        for (size_t row = 0; row < ch; ++row) {
            const uint8_t* uv_src = frame->data[1] + (ptrdiff_t)row * (ptrdiff_t)frame->linesize[1];
            uint8_t* uv_row = uv_dst + row * stride;
            for (size_t col = 0; col < uv_bytes; ++col) {
                uint16_t sample = 0;
                memcpy(&sample, uv_src + col * 2u, sizeof(sample));
                uv_row[col] = (uint8_t)(sample >> 8);
            }
            if (uv_pad > 0) {
                memset(uv_row + uv_bytes, 0, uv_pad);
            }
        }
        break;
    }
#endif
    case AV_PIX_FMT_YUV420P10LE: {
        if (!frame->data[0] || !frame->data[1] || !frame->data[2] || krait_abs_stride(frame->linesize[0]) < uw * 2u ||
            krait_abs_stride(frame->linesize[1]) < cw * 2u || krait_abs_stride(frame->linesize[2]) < cw * 2u) {
            return -1;
        }
        for (size_t row = 0; row < uh; ++row) {
            const uint8_t* y_src = frame->data[0] + (ptrdiff_t)row * (ptrdiff_t)frame->linesize[0];
            uint8_t* y_row = y_dst + row * stride;
            for (size_t col = 0; col < uw; ++col) {
                uint16_t sample = 0;
                memcpy(&sample, y_src + col * 2u, sizeof(sample));
                y_row[col] = (uint8_t)(sample >> 2);
            }
            if (y_pad > 0) {
                memset(y_row + uw, 0, y_pad);
            }
        }
        for (size_t row = 0; row < ch; ++row) {
            const uint8_t* u_src = frame->data[1] + (ptrdiff_t)row * (ptrdiff_t)frame->linesize[1];
            const uint8_t* v_src = frame->data[2] + (ptrdiff_t)row * (ptrdiff_t)frame->linesize[2];
            uint8_t* uv_row = uv_dst + row * stride;
            for (size_t col = 0; col < cw; ++col) {
                uint16_t us = 0;
                uint16_t vs = 0;
                memcpy(&us, u_src + col * 2u, sizeof(us));
                memcpy(&vs, v_src + col * 2u, sizeof(vs));
                uv_row[col * 2u] = (uint8_t)(us >> 2);
                uv_row[col * 2u + 1u] = (uint8_t)(vs >> 2);
            }
            if (uv_pad > 0) {
                memset(uv_row + uv_bytes, 0, uv_pad);
            }
        }
        break;
    }
    case AV_PIX_FMT_YUV422P:
    case AV_PIX_FMT_YUVJ422P: {
        if (!frame->data[0] || !frame->data[1] || !frame->data[2] || krait_abs_stride(frame->linesize[0]) < uw ||
            krait_abs_stride(frame->linesize[1]) < cw || krait_abs_stride(frame->linesize[2]) < cw) {
            return -1;
        }
        for (size_t row = 0; row < uh; ++row) {
            uint8_t* out = y_dst + row * stride;
            memcpy(out, frame->data[0] + (ptrdiff_t)row * (ptrdiff_t)frame->linesize[0], uw);
            if (y_pad > 0) {
                memset(out + uw, 0, y_pad);
            }
        }
        for (size_t row = 0; row < ch; ++row) {
            size_t srow = row * 2u;
            if (srow >= uh) {
                srow = uh - 1u;
            }
            const uint8_t* u_src = frame->data[1] + (ptrdiff_t)srow * (ptrdiff_t)frame->linesize[1];
            const uint8_t* v_src = frame->data[2] + (ptrdiff_t)srow * (ptrdiff_t)frame->linesize[2];
            uint8_t* uv_row = uv_dst + row * stride;
            for (size_t col = 0; col < cw; ++col) {
                uv_row[col * 2u] = u_src[col];
                uv_row[col * 2u + 1u] = v_src[col];
            }
            if (uv_pad > 0) {
                memset(uv_row + uv_bytes, 0, uv_pad);
            }
        }
        break;
    }
    case AV_PIX_FMT_YUV444P:
    case AV_PIX_FMT_YUVJ444P: {
        if (!frame->data[0] || !frame->data[1] || !frame->data[2] || krait_abs_stride(frame->linesize[0]) < uw ||
            krait_abs_stride(frame->linesize[1]) < uw || krait_abs_stride(frame->linesize[2]) < uw) {
            return -1;
        }
        for (size_t row = 0; row < uh; ++row) {
            uint8_t* out = y_dst + row * stride;
            memcpy(out, frame->data[0] + (ptrdiff_t)row * (ptrdiff_t)frame->linesize[0], uw);
            if (y_pad > 0) {
                memset(out + uw, 0, y_pad);
            }
        }
        for (size_t row = 0; row < ch; ++row) {
            size_t srow = row * 2u;
            if (srow >= uh) {
                srow = uh - 1u;
            }
            const uint8_t* u_src = frame->data[1] + (ptrdiff_t)srow * (ptrdiff_t)frame->linesize[1];
            const uint8_t* v_src = frame->data[2] + (ptrdiff_t)srow * (ptrdiff_t)frame->linesize[2];
            uint8_t* uv_row = uv_dst + row * stride;
            for (size_t col = 0; col < cw; ++col) {
                size_t scol = col * 2u;
                if (scol >= uw) {
                    scol = uw - 1u;
                }
                uv_row[col * 2u] = u_src[scol];
                uv_row[col * 2u + 1u] = v_src[scol];
            }
            if (uv_pad > 0) {
                memset(uv_row + uv_bytes, 0, uv_pad);
            }
        }
        break;
    }
    default:
        return -1;
    }

    if (uh < h2) {
        memcpy(y_dst + uh * stride, y_dst + (uh - 1u) * stride, stride);
    }
    (void)uv_h;
    return 0;
}

static KraitAvDecState* krait_state_from_elem(void* elem, const KraitCodecSpec* spec) {
    return (KraitAvDecState*)((uint8_t*)elem + spec->state_offset);
}

static void krait_close_codec_locked(KraitAvDecState* st) {
    if (st->ctx) {
        g_ff.avcodec_free_context(&st->ctx);
        st->ctx = NULL;
    }
}

static int krait_open_codec_locked(KraitAvDecState* st) {
    if (krait_ff_load() != 0) {
        return -1;
    }
    krait_close_codec_locked(st);

    const AVCodec* codec = g_ff.avcodec_find_decoder(st->codec_id);
    if (!codec) {
        return -1;
    }
    AVCodecContext* ctx = g_ff.avcodec_alloc_context3(codec);
    if (!ctx) {
        return -1;
    }
    ctx->thread_count = 0;
    if (st->spec->is_audio) {
        if (st->sample_rate > 0) {
            ctx->sample_rate = st->sample_rate;
        }
        if (st->channels > 0) {
#if LIBAVUTIL_VERSION_INT >= AV_VERSION_INT(57, 24, 100)
            ctx->ch_layout.order = AV_CHANNEL_ORDER_UNSPEC;
            ctx->ch_layout.nb_channels = st->channels;
#else
            ctx->channels = st->channels;
#endif
        }
        if (st->block_align > 0) {
            ctx->block_align = st->block_align;
        }
        if (st->bit_rate > 0) {
            ctx->bit_rate = st->bit_rate;
        }
        ctx->pkt_timebase.num = 1;
        ctx->pkt_timebase.den = 1000000000;
    } else if (st->width > 0 && st->height > 0) {
        ctx->width = st->width;
        ctx->height = st->height;
    }
    if (st->extradata && st->extradata_size > 0) {
        if (st->extradata_size > (size_t)INT_MAX - AV_INPUT_BUFFER_PADDING_SIZE) {
            g_ff.avcodec_free_context(&ctx);
            return -1;
        }
        ctx->extradata = (uint8_t*)g_ff.av_mallocz(st->extradata_size + AV_INPUT_BUFFER_PADDING_SIZE);
        if (!ctx->extradata) {
            g_ff.avcodec_free_context(&ctx);
            return -1;
        }
        memcpy(ctx->extradata, st->extradata, st->extradata_size);
        ctx->extradata_size = (int)st->extradata_size;
    }
    if (g_ff.avcodec_open2(ctx, codec, NULL) < 0) {
        g_ff.avcodec_free_context(&ctx);
        return -1;
    }
    if (!st->pkt) {
        st->pkt = g_ff.av_packet_alloc();
    }
    if (!st->frame) {
        st->frame = g_ff.av_frame_alloc();
    }
    if (!st->pkt || !st->frame) {
        g_ff.avcodec_free_context(&ctx);
        return -1;
    }
    st->ctx = ctx;
    return 0;
}

static void* krait_make_nv12_caps(int w, int h, int fps_num, int fps_den, int par_num, int par_den) {
    if (fps_num <= 0 || fps_den <= 0) {
        fps_num = 30;
        fps_den = 1;
    }
    if (par_num <= 0 || par_den <= 0) {
        par_num = 1;
        par_den = 1;
    }
    char caps_str[256];
    int n = snprintf(caps_str, sizeof(caps_str),
                     "video/x-raw, format=(string)NV12, width=(int)%d, height=(int)%d, "
                     "framerate=(fraction)%d/%d, pixel-aspect-ratio=(fraction)%d/%d, "
                     "interlace-mode=(string)progressive",
                     w, h, fps_num, fps_den, par_num, par_den);
    if (n <= 0 || (size_t)n >= sizeof(caps_str)) {
        return NULL;
    }
    return g_gst.gst_caps_from_string(caps_str);
}

static KraitGBoolean krait_push_caps_and_segment(void* srcpad, void* caps, void* pending_seg) {
    KraitGBoolean ok = 1;
    if (caps) {
        void* ev = g_gst.gst_event_new_caps(caps);
        g_gst.gst_mini_object_unref(caps);
        if (ev) {
            ok = g_gst.gst_pad_push_event(srcpad, ev);
        } else {
            ok = 0;
        }
    }
    if (pending_seg) {
        if (!g_gst.gst_pad_push_event(srcpad, pending_seg)) {
            ok = 0;
        }
    }
    return ok;
}

static int krait_pack_audio_f32(const AVFrame* f, int channels, float* dst, size_t dst_floats) {
    if (!f || !dst || channels <= 0 || channels > 32 || f->nb_samples <= 0) {
        return -1;
    }
    size_t ns = (size_t)f->nb_samples;
    size_t ch = (size_t)channels;
    if (ns > SIZE_MAX / ch || dst_floats < ns * ch) {
        return -1;
    }
    uint8_t* const* planes = f->extended_data ? f->extended_data : f->data;
    int planar = 0;
    switch (f->format) {
    case AV_SAMPLE_FMT_FLTP:
    case AV_SAMPLE_FMT_S16P:
    case AV_SAMPLE_FMT_S32P:
    case AV_SAMPLE_FMT_DBLP:
    case AV_SAMPLE_FMT_U8P:
        planar = 1;
        break;
    case AV_SAMPLE_FMT_FLT:
    case AV_SAMPLE_FMT_S16:
    case AV_SAMPLE_FMT_S32:
    case AV_SAMPLE_FMT_DBL:
    case AV_SAMPLE_FMT_U8:
        break;
    default:
        return -1;
    }
    if (!planes[0]) {
        return -1;
    }
    if (planar) {
        if (channels > AV_NUM_DATA_POINTERS && !f->extended_data) {
            return -1;
        }
        for (size_t c = 0; c < ch; ++c) {
            if (!planes[c]) {
                return -1;
            }
        }
    }
    for (size_t s = 0; s < ns; ++s) {
        for (size_t c = 0; c < ch; ++c) {
            size_t idx = planar ? s : s * ch + c;
            const uint8_t* base = planar ? planes[c] : planes[0];
            float v = 0.0f;
            switch (f->format) {
            case AV_SAMPLE_FMT_FLT:
            case AV_SAMPLE_FMT_FLTP: {
                float x = 0.0f;
                memcpy(&x, base + idx * sizeof(x), sizeof(x));
                v = x;
                break;
            }
            case AV_SAMPLE_FMT_S16:
            case AV_SAMPLE_FMT_S16P: {
                int16_t x = 0;
                memcpy(&x, base + idx * sizeof(x), sizeof(x));
                v = (float)x / 32768.0f;
                break;
            }
            case AV_SAMPLE_FMT_S32:
            case AV_SAMPLE_FMT_S32P: {
                int32_t x = 0;
                memcpy(&x, base + idx * sizeof(x), sizeof(x));
                v = (float)((double)x / 2147483648.0);
                break;
            }
            case AV_SAMPLE_FMT_DBL:
            case AV_SAMPLE_FMT_DBLP: {
                double x = 0.0;
                memcpy(&x, base + idx * sizeof(x), sizeof(x));
                v = (float)x;
                break;
            }
            default: {
                v = ((float)base[idx] - 128.0f) / 128.0f;
                break;
            }
            }
            dst[s * ch + c] = v;
        }
    }
    return 0;
}

static void* krait_make_audio_caps(int rate, int channels, uint64_t mask) {
    char caps_str[256];
    int n = snprintf(caps_str, sizeof(caps_str),
                     "audio/x-raw, format=(string)F32LE, layout=(string)interleaved, rate=(int)%d, channels=(int)%d",
                     rate, channels);
    if (n <= 0 || (size_t)n >= sizeof(caps_str)) {
        return NULL;
    }
    if (channels > 2 && mask != 0) {
        int m = snprintf(caps_str + n, sizeof(caps_str) - (size_t)n, ", channel-mask=(bitmask)0x%016llx",
                         (unsigned long long)mask);
        if (m <= 0 || (size_t)m >= sizeof(caps_str) - (size_t)n) {
            return NULL;
        }
    }
    return g_gst.gst_caps_from_string(caps_str);
}

static int krait_frame_channels(const AVFrame* f) {
#if LIBAVUTIL_VERSION_INT >= AV_VERSION_INT(57, 24, 100)
    return f->ch_layout.nb_channels;
#else
    return f->channels;
#endif
}

static uint64_t krait_frame_channel_mask(const AVFrame* f) {
#if LIBAVUTIL_VERSION_INT >= AV_VERSION_INT(57, 24, 100)
    return f->ch_layout.order == AV_CHANNEL_ORDER_NATIVE ? f->ch_layout.u.mask : 0;
#else
    return f->channel_layout;
#endif
}

static int krait_drain_audio_frames(KraitAvDecState* st) {
    int last_flow = KRAIT_GST_FLOW_OK;
    AVFrame* local_frame = g_ff.av_frame_alloc();
    if (!local_frame) {
        return KRAIT_GST_FLOW_ERROR;
    }

    for (;;) {
        void* out_buf = NULL;
        void* out_caps = NULL;
        void* pending_seg = NULL;
        void* srcpad = NULL;
        int rate = 0;
        int channels = 0;
        int need_caps = 0;
        uint64_t mask = 0;
        uint64_t pts = KRAIT_GST_CLOCK_TIME_NONE;
        uint64_t dur = 0;

        pthread_mutex_lock(&st->lock);
        if (!st->ctx || !st->frame) {
            pthread_mutex_unlock(&st->lock);
            break;
        }
        if (g_ff.avcodec_receive_frame(st->ctx, st->frame) < 0) {
            pthread_mutex_unlock(&st->lock);
            break;
        }
        g_ff.av_frame_move_ref(local_frame, st->frame);

        channels = krait_frame_channels(local_frame);
        mask = krait_frame_channel_mask(local_frame);
        rate = local_frame->sample_rate > 0 ? local_frame->sample_rate : st->ctx->sample_rate;
        if (channels <= 0 || channels > 32 || rate <= 0 || local_frame->nb_samples <= 0) {
            pthread_mutex_unlock(&st->lock);
            g_ff.av_frame_unref(local_frame);
            last_flow = KRAIT_GST_FLOW_ERROR;
            break;
        }
        srcpad = st->srcpad;
        need_caps = (!st->src_caps_sent || rate != st->out_rate || channels != st->out_channels);

        if (local_frame->pts != AV_NOPTS_VALUE && local_frame->pts >= 0) {
            pts = (uint64_t)local_frame->pts;
            st->last_pts = pts;
        } else if (st->last_pts != KRAIT_GST_CLOCK_TIME_NONE) {
            pts = st->last_pts;
        }
        dur = (uint64_t)local_frame->nb_samples * 1000000000ULL / (uint64_t)rate;
        pthread_mutex_unlock(&st->lock);

        if (need_caps) {
            out_caps = krait_make_audio_caps(rate, channels, mask);
            if (!out_caps) {
                g_ff.av_frame_unref(local_frame);
                last_flow = KRAIT_GST_FLOW_ERROR;
                break;
            }
        }

        size_t floats = (size_t)local_frame->nb_samples * (size_t)channels;
        out_buf = g_gst.gst_buffer_new_allocate(NULL, floats * sizeof(float), NULL);
        if (!out_buf) {
            g_ff.av_frame_unref(local_frame);
            if (out_caps) {
                g_gst.gst_mini_object_unref(out_caps);
            }
            last_flow = KRAIT_GST_FLOW_ERROR;
            break;
        }

        KraitGstMapInfo out_map;
        memset(&out_map, 0, sizeof(out_map));
        int pack_ok = -1;
        if (g_gst.gst_buffer_map(out_buf, &out_map, KRAIT_GST_MAP_WRITE)) {
            pack_ok =
                krait_pack_audio_f32(local_frame, channels, (float*)(void*)out_map.data, out_map.size / sizeof(float));
            g_gst.gst_buffer_unmap(out_buf, &out_map);
        }
        g_ff.av_frame_unref(local_frame);

        if (pack_ok != 0) {
            g_gst.gst_mini_object_unref(out_buf);
            if (out_caps) {
                g_gst.gst_mini_object_unref(out_caps);
            }
            last_flow = KRAIT_GST_FLOW_ERROR;
            break;
        }

        if (need_caps) {
            pthread_mutex_lock(&st->lock);
            st->out_rate = rate;
            st->out_channels = channels;
            st->out_channel_mask = mask;
            st->src_caps_sent = 1;
            if (st->pending_segment) {
                pending_seg = st->pending_segment;
                st->pending_segment = NULL;
            }
            pthread_mutex_unlock(&st->lock);
        }

        if (out_caps || pending_seg) {
            if (!krait_push_caps_and_segment(srcpad, out_caps, pending_seg)) {
                g_gst.gst_mini_object_unref(out_buf);
                last_flow = KRAIT_GST_FLOW_ERROR;
                break;
            }
        }

        krait_gst_buf_set_u64(out_buf, KRAIT_GST_BUF_PTS_OFFSET, pts);
        krait_gst_buf_set_u64(out_buf, KRAIT_GST_BUF_DTS_OFFSET, KRAIT_GST_CLOCK_TIME_NONE);
        krait_gst_buf_set_u64(out_buf, KRAIT_GST_BUF_DURATION_OFFSET, dur);

        last_flow = g_gst.gst_pad_push(srcpad, out_buf);
        if (last_flow != KRAIT_GST_FLOW_OK) {
            break;
        }
    }

    g_ff.av_frame_free(&local_frame);
    return last_flow;
}

static int krait_drain_frames(KraitAvDecState* st) {
    if (st->spec->is_audio) {
        return krait_drain_audio_frames(st);
    }
    int last_flow = KRAIT_GST_FLOW_OK;
    AVFrame* local_frame = g_ff.av_frame_alloc();
    if (!local_frame) {
        return KRAIT_GST_FLOW_ERROR;
    }

    for (;;) {
        void* out_buf = NULL;
        void* out_caps = NULL;
        void* pending_seg = NULL;
        void* srcpad = NULL;
        int w = 0;
        int h = 0;
        int fps_num = 30;
        int fps_den = 1;
        int par_num = 1;
        int par_den = 1;
        int need_caps = 0;
        uint64_t pts = KRAIT_GST_CLOCK_TIME_NONE;
        uint64_t dur = 0;

        pthread_mutex_lock(&st->lock);
        if (!st->ctx || !st->frame) {
            pthread_mutex_unlock(&st->lock);
            break;
        }
        int rc = g_ff.avcodec_receive_frame(st->ctx, st->frame);
        if (rc < 0) {
            pthread_mutex_unlock(&st->lock);
            break;
        }
        g_ff.av_frame_move_ref(local_frame, st->frame);

        w = local_frame->width;
        h = local_frame->height;
        if (w <= 0 || h <= 0) {
            pthread_mutex_unlock(&st->lock);
            g_ff.av_frame_unref(local_frame);
            last_flow = KRAIT_GST_FLOW_ERROR;
            break;
        }
        fps_num = st->fps_num > 0 ? st->fps_num : 30;
        fps_den = st->fps_den > 0 ? st->fps_den : 1;
        par_num = st->par_num > 0 ? st->par_num : 1;
        par_den = st->par_den > 0 ? st->par_den : 1;
        srcpad = st->srcpad;
        need_caps = (!st->src_caps_sent || w != st->out_width || h != st->out_height);

        if (local_frame->pts != AV_NOPTS_VALUE && local_frame->pts >= 0) {
            pts = (uint64_t)local_frame->pts;
            st->last_pts = pts;
        } else if (st->last_pts != KRAIT_GST_CLOCK_TIME_NONE) {
            pts = st->last_pts;
        }

#if LIBAVUTIL_VERSION_MAJOR >= 58
        int64_t frame_dur = local_frame->duration;
#else
        int64_t frame_dur = local_frame->pkt_duration;
#endif
        dur = (frame_dur > 0) ? (uint64_t)frame_dur : (uint64_t)1000000000ULL * (uint64_t)fps_den / (uint64_t)fps_num;
        pthread_mutex_unlock(&st->lock);

        if (need_caps) {
            out_caps = krait_make_nv12_caps(w, h, fps_num, fps_den, par_num, par_den);
        }

        size_t total = krait_nv12_total_size(w, h);
        out_buf = (total > 0) ? g_gst.gst_buffer_new_allocate(NULL, total, NULL) : NULL;
        if (!out_buf) {
            g_ff.av_frame_unref(local_frame);
            if (out_caps) {
                g_gst.gst_mini_object_unref(out_caps);
            }
            last_flow = KRAIT_GST_FLOW_ERROR;
            break;
        }

        KraitGstMapInfo out_map;
        memset(&out_map, 0, sizeof(out_map));
        int pack_ok = -1;
        if (g_gst.gst_buffer_map(out_buf, &out_map, KRAIT_GST_MAP_WRITE)) {
            pack_ok = krait_pack_frame_nv12(local_frame, out_map.data, out_map.size);
            g_gst.gst_buffer_unmap(out_buf, &out_map);
        }
        g_ff.av_frame_unref(local_frame);

        if (pack_ok != 0) {
            g_gst.gst_mini_object_unref(out_buf);
            if (out_caps) {
                g_gst.gst_mini_object_unref(out_caps);
            }
            last_flow = KRAIT_GST_FLOW_ERROR;
            break;
        }

        if (need_caps && out_caps) {
            pthread_mutex_lock(&st->lock);
            st->out_width = w;
            st->out_height = h;
            st->src_caps_sent = 1;
            if (st->pending_segment) {
                pending_seg = st->pending_segment;
                st->pending_segment = NULL;
            }
            pthread_mutex_unlock(&st->lock);
        }

        if (out_caps || pending_seg) {
            if (!krait_push_caps_and_segment(srcpad, out_caps, pending_seg)) {
                g_gst.gst_mini_object_unref(out_buf);
                last_flow = KRAIT_GST_FLOW_ERROR;
                break;
            }
        }

        krait_gst_buf_set_u64(out_buf, KRAIT_GST_BUF_PTS_OFFSET, pts);
        krait_gst_buf_set_u64(out_buf, KRAIT_GST_BUF_DTS_OFFSET, KRAIT_GST_CLOCK_TIME_NONE);
        krait_gst_buf_set_u64(out_buf, KRAIT_GST_BUF_DURATION_OFFSET, dur);

        last_flow = g_gst.gst_pad_push(srcpad, out_buf);
        if (last_flow != KRAIT_GST_FLOW_OK) {
            break;
        }
    }

    g_ff.av_frame_free(&local_frame);
    return last_flow;
}

static int krait_sink_chain_impl(KraitAvDecState* st, void* buffer) {
    KraitGstMapInfo in_map;
    memset(&in_map, 0, sizeof(in_map));
    if (!g_gst.gst_buffer_map(buffer, &in_map, KRAIT_GST_MAP_READ)) {
        g_gst.gst_mini_object_unref(buffer);
        return KRAIT_GST_FLOW_ERROR;
    }

    if (in_map.size > (size_t)INT_MAX - AV_INPUT_BUFFER_PADDING_SIZE || (in_map.size > 0 && !in_map.data)) {
        g_gst.gst_buffer_unmap(buffer, &in_map);
        g_gst.gst_mini_object_unref(buffer);
        return KRAIT_GST_FLOW_ERROR;
    }

    uint64_t pts = krait_gst_buf_get_u64(buffer, KRAIT_GST_BUF_PTS_OFFSET);
    uint64_t dts = krait_gst_buf_get_u64(buffer, KRAIT_GST_BUF_DTS_OFFSET);
    uint64_t dur = krait_gst_buf_get_u64(buffer, KRAIT_GST_BUF_DURATION_OFFSET);

    pthread_mutex_lock(&st->lock);
    if (!st->ctx && krait_open_codec_locked(st) != 0) {
        pthread_mutex_unlock(&st->lock);
        g_gst.gst_buffer_unmap(buffer, &in_map);
        g_gst.gst_mini_object_unref(buffer);
        return KRAIT_GST_FLOW_ERROR;
    }

    size_t need = in_map.size + AV_INPUT_BUFFER_PADDING_SIZE;
    if (need > st->in_buf_cap) {
        uint8_t* grown = (uint8_t*)realloc(st->in_buf, need);
        if (!grown) {
            pthread_mutex_unlock(&st->lock);
            g_gst.gst_buffer_unmap(buffer, &in_map);
            g_gst.gst_mini_object_unref(buffer);
            return KRAIT_GST_FLOW_ERROR;
        }
        st->in_buf = grown;
        st->in_buf_cap = need;
    }
    if (in_map.size > 0) {
        memcpy(st->in_buf, in_map.data, in_map.size);
    }
    memset(st->in_buf + in_map.size, 0, AV_INPUT_BUFFER_PADDING_SIZE);
    pthread_mutex_unlock(&st->lock);

    g_gst.gst_buffer_unmap(buffer, &in_map);
    g_gst.gst_mini_object_unref(buffer);

    int send_rc = 0;
    for (int attempt = 0; attempt < 16; ++attempt) {
        pthread_mutex_lock(&st->lock);
        if (!st->ctx || !st->pkt || !st->in_buf) {
            pthread_mutex_unlock(&st->lock);
            return KRAIT_GST_FLOW_ERROR;
        }
        g_ff.av_packet_unref(st->pkt);
        st->pkt->data = st->in_buf;
        st->pkt->size = (int)in_map.size;
        st->pkt->pts = (pts != KRAIT_GST_CLOCK_TIME_NONE) ? (int64_t)pts : AV_NOPTS_VALUE;
        st->pkt->dts = (dts != KRAIT_GST_CLOCK_TIME_NONE) ? (int64_t)dts : AV_NOPTS_VALUE;
        st->pkt->duration = (dur != KRAIT_GST_CLOCK_TIME_NONE) ? (int64_t)dur : 0;

        send_rc = g_ff.avcodec_send_packet(st->ctx, st->pkt);
        g_ff.av_packet_unref(st->pkt);
        pthread_mutex_unlock(&st->lock);

        if (send_rc != AVERROR(EAGAIN)) {
            break;
        }
        int drain_flow = krait_drain_frames(st);
        if (drain_flow != KRAIT_GST_FLOW_OK) {
            return drain_flow;
        }
    }

    if (send_rc < 0 && send_rc != AVERROR(EAGAIN) && send_rc != AVERROR_EOF) {
        return KRAIT_GST_FLOW_OK;
    }
    return krait_drain_frames(st);
}

static int krait_pack_xiph_extradata(const uint8_t* const* packets, const size_t* sizes, size_t count,
                                     uint8_t** out_buf, size_t* out_size) {
    if (!packets || !sizes || !out_buf || !out_size || count == 0) {
        return -1;
    }
    size_t total = 0;
    for (size_t i = 0; i < count; ++i) {
        if (sizes[i] > UINT16_MAX || (sizes[i] > 0 && !packets[i])) {
            return -1;
        }
        if (2u + sizes[i] > SIZE_MAX - total) {
            return -1;
        }
        total += 2u + sizes[i];
    }
    uint8_t* dst = (uint8_t*)malloc(total);
    if (!dst) {
        return -1;
    }
    size_t off = 0;
    for (size_t i = 0; i < count; ++i) {
        dst[off++] = (uint8_t)((sizes[i] >> 8) & 0xFFu);
        dst[off++] = (uint8_t)(sizes[i] & 0xFFu);
        if (sizes[i] > 0 && packets[i]) {
            memcpy(dst + off, packets[i], sizes[i]);
        }
        off += sizes[i];
    }
    *out_buf = dst;
    *out_size = total;
    return 0;
}

static void krait_apply_streamheader(KraitAvDecState* st, const uint8_t* const* ptrs, const size_t* lens,
                                     unsigned int n) {
    switch (st->spec->streamheader_mode) {
    case KRAIT_SH_XIPH:
        (void)krait_pack_xiph_extradata(ptrs, lens, n, &st->extradata, &st->extradata_size);
        break;
    case KRAIT_SH_FIRST:
        if (n >= 1 && ptrs[0] && lens[0] > 0) {
            st->extradata = (uint8_t*)malloc(lens[0]);
            if (st->extradata) {
                memcpy(st->extradata, ptrs[0], lens[0]);
                st->extradata_size = lens[0];
            }
        }
        break;
    case KRAIT_SH_FLAC:
        if (n >= 1 && ptrs[0]) {
            size_t off = 0;
            if (lens[0] >= 51 && ptrs[0][0] == 0x7F && memcmp(ptrs[0] + 1, "FLAC", 4) == 0) {
                off = 17;
            } else if (lens[0] >= 42 && memcmp(ptrs[0], "fLaC", 4) == 0) {
                off = 8;
            }
            if (off > 0) {
                st->extradata = (uint8_t*)malloc(34);
                if (st->extradata) {
                    memcpy(st->extradata, ptrs[0] + off, 34);
                    st->extradata_size = 34;
                }
            }
        }
        break;
    default:
        break;
    }
}

static void krait_parse_audio_caps(KraitAvDecState* st, const void* s) {
    int v = 0;
    const char* name = st->spec->gst_name;
    if (g_gst.gst_structure_get_int(s, "rate", &v) && v > 0) {
        st->sample_rate = v;
    }
    if (g_gst.gst_structure_get_int(s, "channels", &v) && v > 0) {
        st->channels = v;
    }
    if (g_gst.gst_structure_get_int(s, "block_align", &v) && v > 0) {
        st->block_align = v;
    }
    if (g_gst.gst_structure_get_int(s, "bitrate", &v) && v > 0) {
        st->bit_rate = v;
    }
    if (strcmp(name, "kraitavdec_aac") == 0) {
        const char* fmt = g_gst.gst_structure_get_string(s, "stream-format");
        if (fmt && strcmp(fmt, "loas") == 0) {
            st->codec_id = AV_CODEC_ID_AAC_LATM;
        }
    } else if (strcmp(name, "kraitavdec_mpega") == 0) {
        int layer = 3;
        (void)g_gst.gst_structure_get_int(s, "layer", &layer);
        st->codec_id = layer == 1 ? AV_CODEC_ID_MP1 : (layer == 2 ? AV_CODEC_ID_MP2 : AV_CODEC_ID_MP3);
    } else if (strcmp(name, "kraitavdec_wma") == 0) {
        int ver = 2;
        (void)g_gst.gst_structure_get_int(s, "wmaversion", &ver);
        st->codec_id = ver == 1   ? AV_CODEC_ID_WMAV1
                       : ver == 3 ? AV_CODEC_ID_WMAPRO
                       : ver == 4 ? AV_CODEC_ID_WMALOSSLESS
                                  : AV_CODEC_ID_WMAV2;
    } else if (strcmp(name, "kraitavdec_adpcm") == 0) {
        const char* layout = g_gst.gst_structure_get_string(s, "layout");
        if (layout && strcmp(layout, "dvi") == 0) {
            st->codec_id = AV_CODEC_ID_ADPCM_IMA_WAV;
        }
    }
}

static int krait_sink_event_impl(KraitAvDecState* st, void* event) {
    uint32_t etype = krait_gst_event_type(event);

    if (etype == KRAIT_GST_EVENT_CAPS) {
        void* caps = NULL;
        g_gst.gst_event_parse_caps(event, &caps);
        void* out_caps = NULL;
        void* pending_seg = NULL;
        void* srcpad = st->srcpad;
        int open_ok = 0;

        pthread_mutex_lock(&st->lock);
        st->width = 0;
        st->height = 0;
        st->out_width = 0;
        st->out_height = 0;
        st->src_caps_sent = 0;
        st->last_pts = KRAIT_GST_CLOCK_TIME_NONE;
        st->fps_num = 30;
        st->fps_den = 1;
        st->par_num = 1;
        st->par_den = 1;
        st->sample_rate = 0;
        st->channels = 0;
        st->block_align = 0;
        st->bit_rate = 0;
        st->out_rate = 0;
        st->out_channels = 0;
        st->out_channel_mask = 0;
        st->codec_id = st->spec->default_codec_id;
        free(st->extradata);
        st->extradata = NULL;
        st->extradata_size = 0;

        int caps_ok = 1;
        if (caps && (!g_gst.gst_caps_get_size || g_gst.gst_caps_get_size(caps) > 0)) {
            const void* s = g_gst.gst_caps_get_structure(caps, 0);
            if (s) {
                int v = 0;
                if (g_gst.gst_structure_get_int(s, "width", &v) && v > 0) {
                    st->width = v;
                }
                if (g_gst.gst_structure_get_int(s, "height", &v) && v > 0) {
                    st->height = v;
                }
                int fn = 0;
                int fd = 0;
                if (g_gst.gst_structure_get_fraction(s, "framerate", &fn, &fd) && fn > 0 && fd > 0) {
                    st->fps_num = fn;
                    st->fps_den = fd;
                }
                int pn = 0;
                int pd = 0;
                if (g_gst.gst_structure_get_fraction(s, "pixel-aspect-ratio", &pn, &pd) && pn > 0 && pd > 0) {
                    st->par_num = pn;
                    st->par_den = pd;
                }
                if (st->spec->is_wmv) {
                    int wmvver = 3;
                    (void)g_gst.gst_structure_get_int(s, "wmvversion", &wmvver);
                    const char* fmt = g_gst.gst_structure_get_string(s, "format");
                    if (fmt && (strcmp(fmt, "WVC1") == 0 || strcmp(fmt, "WMVA") == 0)) {
                        st->codec_id = AV_CODEC_ID_VC1;
                    } else if (wmvver == 1) {
                        st->codec_id = AV_CODEC_ID_WMV1;
                    } else if (wmvver == 2) {
                        st->codec_id = AV_CODEC_ID_WMV2;
                    } else {
                        st->codec_id = AV_CODEC_ID_WMV3;
                    }
                }
                if (st->spec->is_audio) {
                    krait_parse_audio_caps(st, s);
                }
                const void* cd_val = g_gst.gst_structure_get_value(s, "codec_data");
                if (cd_val) {
                    int cd_type_ok = !g_gst.g_type_check_value_holds || !g_gst.gst_buffer_get_type ||
                                     g_gst.g_type_check_value_holds(cd_val, g_gst.gst_buffer_get_type());
                    void* cd_buf = cd_type_ok ? g_gst.g_value_get_boxed(cd_val) : NULL;
                    if (!cd_type_ok) {
                        caps_ok = 0;
                    } else if (cd_buf) {
                        KraitGstMapInfo cm;
                        memset(&cm, 0, sizeof(cm));
                        if (g_gst.gst_buffer_map(cd_buf, &cm, KRAIT_GST_MAP_READ)) {
                            if (cm.size > (size_t)INT_MAX - AV_INPUT_BUFFER_PADDING_SIZE) {
                                caps_ok = 0;
                            } else if (cm.size > 0 && cm.data) {
                                st->extradata = (uint8_t*)malloc(cm.size);
                                if (st->extradata) {
                                    memcpy(st->extradata, cm.data, cm.size);
                                    st->extradata_size = cm.size;
                                } else {
                                    caps_ok = 0;
                                }
                            }
                            g_gst.gst_buffer_unmap(cd_buf, &cm);
                        }
                    }
                } else if (st->spec->streamheader_mode != KRAIT_SH_NONE && g_gst.gst_value_array_get_size &&
                           g_gst.gst_value_array_get_value) {
                    const void* sh_val = g_gst.gst_structure_get_value(s, "streamheader");
                    if (sh_val) {
                        int sh_type_ok = !g_gst.g_type_check_value_holds || !g_gst.gst_value_array_get_type ||
                                         g_gst.g_type_check_value_holds(sh_val, g_gst.gst_value_array_get_type());
                        if (sh_type_ok) {
                            unsigned int n = g_gst.gst_value_array_get_size(sh_val);
                            if (n >= 1 && n <= 3) {
                                void* bufs[3] = {NULL, NULL, NULL};
                                KraitGstMapInfo maps[3];
                                const uint8_t* ptrs[3] = {NULL, NULL, NULL};
                                size_t lens[3] = {0, 0, 0};
                                unsigned int mapped = 0;
                                memset(maps, 0, sizeof(maps));
                                for (unsigned int k = 0; k < n; ++k) {
                                    const void* item = g_gst.gst_value_array_get_value(sh_val, k);
                                    if (!item) {
                                        break;
                                    }
                                    if (g_gst.g_type_check_value_holds && g_gst.gst_buffer_get_type &&
                                        !g_gst.g_type_check_value_holds(item, g_gst.gst_buffer_get_type())) {
                                        break;
                                    }
                                    bufs[k] = g_gst.g_value_get_boxed(item);
                                    if (!bufs[k] || !g_gst.gst_buffer_map(bufs[k], &maps[k], KRAIT_GST_MAP_READ)) {
                                        break;
                                    }
                                    ptrs[k] = maps[k].data;
                                    lens[k] = maps[k].size;
                                    mapped++;
                                }
                                if (mapped == n) {
                                    krait_apply_streamheader(st, ptrs, lens, n);
                                }
                                for (unsigned int k = 0; k < mapped; ++k) {
                                    g_gst.gst_buffer_unmap(bufs[k], &maps[k]);
                                }
                            }
                        }
                    }
                }
            }
        }

        open_ok = caps_ok && (krait_open_codec_locked(st) == 0);
        if (open_ok && !st->spec->is_audio && st->width > 0 && st->height > 0) {
            out_caps = krait_make_nv12_caps(st->width, st->height, st->fps_num, st->fps_den, st->par_num, st->par_den);
            if (out_caps) {
                st->out_width = st->width;
                st->out_height = st->height;
                st->src_caps_sent = 1;
                if (st->pending_segment) {
                    pending_seg = st->pending_segment;
                    st->pending_segment = NULL;
                }
            }
        }
        pthread_mutex_unlock(&st->lock);

        g_gst.gst_mini_object_unref(event);
        if (out_caps || pending_seg) {
            if (!krait_push_caps_and_segment(srcpad, out_caps, pending_seg)) {
                return 0;
            }
        }
        return open_ok ? 1 : 0;
    }

    if (etype == KRAIT_GST_EVENT_SEGMENT) {
        int defer = 0;
        pthread_mutex_lock(&st->lock);
        if (!st->src_caps_sent) {
            if (st->pending_segment) {
                g_gst.gst_mini_object_unref(st->pending_segment);
            }
            st->pending_segment = event;
            defer = 1;
        }
        pthread_mutex_unlock(&st->lock);
        if (defer) {
            return 1;
        }
        return g_gst.gst_pad_push_event(st->srcpad, event);
    }

    if (etype == KRAIT_GST_EVENT_FLUSH_START) {
        return g_gst.gst_pad_push_event(st->srcpad, event);
    }

    if (etype == KRAIT_GST_EVENT_FLUSH_STOP) {
        pthread_mutex_lock(&st->lock);
        if (st->ctx) {
            g_ff.avcodec_flush_buffers(st->ctx);
        }
        if (st->pending_segment) {
            g_gst.gst_mini_object_unref(st->pending_segment);
            st->pending_segment = NULL;
        }
        st->last_pts = KRAIT_GST_CLOCK_TIME_NONE;
        pthread_mutex_unlock(&st->lock);
        return g_gst.gst_pad_push_event(st->srcpad, event);
    }

    if (etype == KRAIT_GST_EVENT_EOS) {
        pthread_mutex_lock(&st->lock);
        if (st->ctx) {
            (void)g_ff.avcodec_send_packet(st->ctx, NULL);
        }
        pthread_mutex_unlock(&st->lock);
        (void)krait_drain_frames(st);
        return g_gst.gst_pad_push_event(st->srcpad, event);
    }

    return g_gst.gst_pad_push_event(st->srcpad, event);
}

static KraitGBoolean krait_src_event_impl(KraitAvDecState* st, void* event) {
    return g_gst.gst_pad_push_event(st->sinkpad, event);
}

#define DEFINE_SPEC_TRAMPOLINES(idx)                                                                                   \
    static int krait_sink_chain_##idx(void* pad, void* parent, void* buffer) {                                         \
        (void)pad;                                                                                                     \
        if (!parent) {                                                                                                 \
            g_gst.gst_mini_object_unref(buffer);                                                                       \
            return KRAIT_GST_FLOW_ERROR;                                                                               \
        }                                                                                                              \
        return krait_sink_chain_impl(krait_state_from_elem(parent, &g_specs[idx]), buffer);                            \
    }                                                                                                                  \
    static KraitGBoolean krait_sink_event_##idx(void* pad, void* parent, void* event) {                                \
        (void)pad;                                                                                                     \
        if (!parent) {                                                                                                 \
            g_gst.gst_mini_object_unref(event);                                                                        \
            return 0;                                                                                                  \
        }                                                                                                              \
        return krait_sink_event_impl(krait_state_from_elem(parent, &g_specs[idx]), event);                             \
    }                                                                                                                  \
    static KraitGBoolean krait_src_event_##idx(void* pad, void* parent, void* event) {                                 \
        (void)pad;                                                                                                     \
        if (!parent) {                                                                                                 \
            g_gst.gst_mini_object_unref(event);                                                                        \
            return 0;                                                                                                  \
        }                                                                                                              \
        return krait_src_event_impl(krait_state_from_elem(parent, &g_specs[idx]), event);                              \
    }                                                                                                                  \
    static void krait_finalize_##idx(void* obj) {                                                                      \
        KraitAvDecState* st = krait_state_from_elem(obj, &g_specs[idx]);                                               \
        pthread_mutex_lock(&st->lock);                                                                                 \
        krait_close_codec_locked(st);                                                                                  \
        if (st->pkt) {                                                                                                 \
            g_ff.av_packet_free(&st->pkt);                                                                             \
            st->pkt = NULL;                                                                                            \
        }                                                                                                              \
        if (st->frame) {                                                                                               \
            g_ff.av_frame_free(&st->frame);                                                                            \
            st->frame = NULL;                                                                                          \
        }                                                                                                              \
        if (st->pending_segment) {                                                                                     \
            g_gst.gst_mini_object_unref(st->pending_segment);                                                          \
            st->pending_segment = NULL;                                                                                \
        }                                                                                                              \
        free(st->extradata);                                                                                           \
        st->extradata = NULL;                                                                                          \
        st->extradata_size = 0;                                                                                        \
        free(st->in_buf);                                                                                              \
        st->in_buf = NULL;                                                                                             \
        st->in_buf_cap = 0;                                                                                            \
        pthread_mutex_unlock(&st->lock);                                                                               \
        pthread_mutex_destroy(&st->lock);                                                                              \
        if (g_specs[idx].parent_finalize) {                                                                            \
            g_specs[idx].parent_finalize(obj);                                                                         \
        }                                                                                                              \
    }                                                                                                                  \
    static void krait_class_init_##idx(void* g_class, void* class_data) {                                              \
        (void)class_data;                                                                                              \
        KraitCodecSpec* sp = &g_specs[idx];                                                                            \
        sp->parent_class = g_gst.g_type_class_peek_parent(g_class);                                                    \
        KraitGObjFinalizeFunc* fin_slot =                                                                              \
            (KraitGObjFinalizeFunc*)((uint8_t*)g_class + KRAIT_GOBJ_CLASS_FINALIZE_OFFSET);                            \
        sp->parent_finalize = *fin_slot;                                                                               \
        *fin_slot = krait_finalize_##idx;                                                                              \
        g_gst.gst_element_class_set_static_metadata(g_class, sp->long_name, sp->classification, sp->description,       \
                                                    "Krait <krait@example.org>");                                      \
        g_gst.gst_element_class_add_static_pad_template(g_class, &sp->sink_tmpl);                                      \
        g_gst.gst_element_class_add_static_pad_template(g_class, &sp->src_tmpl);                                       \
    }                                                                                                                  \
    static void krait_instance_init_##idx(void* obj, void* g_class) {                                                  \
        (void)g_class;                                                                                                 \
        KraitCodecSpec* sp = &g_specs[idx];                                                                            \
        KraitAvDecState* st = krait_state_from_elem(obj, sp);                                                          \
        memset(st, 0, sizeof(*st));                                                                                    \
        pthread_mutex_init(&st->lock, NULL);                                                                           \
        st->spec = sp;                                                                                                 \
        st->codec_id = sp->default_codec_id;                                                                           \
        st->fps_num = 30;                                                                                              \
        st->fps_den = 1;                                                                                               \
        st->par_num = 1;                                                                                               \
        st->par_den = 1;                                                                                               \
        st->last_pts = KRAIT_GST_CLOCK_TIME_NONE;                                                                      \
        st->sinkpad = g_gst.gst_pad_new_from_static_template(&sp->sink_tmpl, "sink");                                  \
        st->srcpad = g_gst.gst_pad_new_from_static_template(&sp->src_tmpl, "src");                                     \
        g_gst.gst_pad_set_chain_function_full(st->sinkpad, krait_sink_chain_##idx, NULL, NULL);                        \
        g_gst.gst_pad_set_event_function_full(st->sinkpad, krait_sink_event_##idx, NULL, NULL);                        \
        g_gst.gst_pad_set_query_function_full(st->sinkpad, g_gst.gst_pad_query_default, NULL, NULL);                   \
        g_gst.gst_pad_set_event_function_full(st->srcpad, krait_src_event_##idx, NULL, NULL);                          \
        g_gst.gst_pad_set_query_function_full(st->srcpad, g_gst.gst_pad_query_default, NULL, NULL);                    \
        (void)g_gst.gst_element_add_pad(obj, st->sinkpad);                                                             \
        (void)g_gst.gst_element_add_pad(obj, st->srcpad);                                                              \
    }

DEFINE_SPEC_TRAMPOLINES(0)
DEFINE_SPEC_TRAMPOLINES(1)
DEFINE_SPEC_TRAMPOLINES(2)
DEFINE_SPEC_TRAMPOLINES(3)
DEFINE_SPEC_TRAMPOLINES(4)
DEFINE_SPEC_TRAMPOLINES(5)
DEFINE_SPEC_TRAMPOLINES(6)
DEFINE_SPEC_TRAMPOLINES(7)
DEFINE_SPEC_TRAMPOLINES(8)
DEFINE_SPEC_TRAMPOLINES(9)
DEFINE_SPEC_TRAMPOLINES(10)
DEFINE_SPEC_TRAMPOLINES(11)
DEFINE_SPEC_TRAMPOLINES(12)
DEFINE_SPEC_TRAMPOLINES(13)
DEFINE_SPEC_TRAMPOLINES(14)
DEFINE_SPEC_TRAMPOLINES(15)
DEFINE_SPEC_TRAMPOLINES(16)
DEFINE_SPEC_TRAMPOLINES(17)
DEFINE_SPEC_TRAMPOLINES(18)
DEFINE_SPEC_TRAMPOLINES(19)

static int krait_gst_plugin_init(void* plugin) {
    if (krait_gst_load_runtime() != 0) {
        return 0;
    }
    if (krait_ff_load() != 0) {
        return 0;
    }

    KraitGType elem_type = g_gst.gst_element_get_type();
    KraitGTypeQuery q;
    memset(&q, 0, sizeof(q));
    g_gst.g_type_query(elem_type, &q);
    if (q.class_size == 0 || q.instance_size == 0) {
        return 0;
    }

    unsigned int aligned_state_off = (q.instance_size + 15u) & ~15u;
    size_t total_inst_size = (size_t)aligned_state_off + sizeof(KraitAvDecState);
    if (total_inst_size > UINT16_MAX || q.class_size > UINT16_MAX) {
        return 0;
    }

    void (*class_inits[KRAIT_NUM_CODEC_SPECS])(void*, void*) = {
        krait_class_init_0,  krait_class_init_1,  krait_class_init_2,  krait_class_init_3,  krait_class_init_4,
        krait_class_init_5,  krait_class_init_6,  krait_class_init_7,  krait_class_init_8,  krait_class_init_9,
        krait_class_init_10, krait_class_init_11, krait_class_init_12, krait_class_init_13, krait_class_init_14,
        krait_class_init_15, krait_class_init_16, krait_class_init_17, krait_class_init_18, krait_class_init_19,
    };
    void (*inst_inits[KRAIT_NUM_CODEC_SPECS])(void*, void*) = {
        krait_instance_init_0,  krait_instance_init_1,  krait_instance_init_2,  krait_instance_init_3,
        krait_instance_init_4,  krait_instance_init_5,  krait_instance_init_6,  krait_instance_init_7,
        krait_instance_init_8,  krait_instance_init_9,  krait_instance_init_10, krait_instance_init_11,
        krait_instance_init_12, krait_instance_init_13, krait_instance_init_14, krait_instance_init_15,
        krait_instance_init_16, krait_instance_init_17, krait_instance_init_18, krait_instance_init_19,
    };

    int registered = 0;
    for (size_t i = 0; i < KRAIT_NUM_CODEC_SPECS; ++i) {
        KraitCodecSpec* sp = &g_specs[i];
        if (!g_ff.avcodec_find_decoder(sp->default_codec_id)) {
            continue;
        }
        sp->parent_type = elem_type;
        sp->state_offset = aligned_state_off;
        sp->sink_tmpl.name_template = "sink";
        sp->sink_tmpl.direction = KRAIT_GST_PAD_SINK;
        sp->sink_tmpl.presence = KRAIT_GST_PAD_ALWAYS;
        sp->sink_tmpl.static_caps.caps = NULL;
        sp->sink_tmpl.static_caps.string = sp->sink_caps;
        sp->src_tmpl.name_template = "src";
        sp->src_tmpl.direction = KRAIT_GST_PAD_SRC;
        sp->src_tmpl.presence = KRAIT_GST_PAD_ALWAYS;
        sp->src_tmpl.static_caps.caps = NULL;
        sp->src_tmpl.static_caps.string = sp->is_audio ? "audio/x-raw, format=(string)F32LE, layout=(string)interleaved"
                                                       : "video/x-raw, format=(string)NV12";

        KraitGTypeInfo info;
        memset(&info, 0, sizeof(info));
        info.class_size = (uint16_t)q.class_size;
        info.class_init = class_inits[i];
        info.instance_size = (uint16_t)total_inst_size;
        info.instance_init = inst_inits[i];

        KraitGType gtype = g_gst.g_type_register_static(elem_type, sp->type_name, &info, 0);
        if (gtype != 0 && g_gst.gst_element_register(plugin, sp->gst_name, KRAIT_GST_RANK_PRIMARY_PLUS, gtype)) {
            registered++;
        }
    }

    return registered > 0 ? 1 : 0;
}

static KraitGstPluginDesc g_plugin_desc = {
    .major_version = KRAIT_GST_VERSION_MAJOR,
    .minor_version = KRAIT_GST_VERSION_MINOR,
    .name = "kraitavdec",
    .description = "Krait FFmpeg audio/video decoder plugin",
    .plugin_init = krait_gst_plugin_init,
    .version = "0.1.0",
    .license = "GPL",
    .source = "krait",
    .package = "krait",
    .origin = "https://example.org/krait",
    .release_datetime = NULL,
    ._gst_reserved = {NULL, NULL, NULL, NULL},
};

KRAIT_EXPORT const KraitGstPluginDesc* gst_plugin_kraitavdec_get_desc(void) {
    return &g_plugin_desc;
}

KRAIT_EXPORT void gst_plugin_kraitavdec_register(void) {
    if (krait_gst_load_runtime() != 0) {
        return;
    }
    (void)g_gst.gst_plugin_register_static(g_plugin_desc.major_version, g_plugin_desc.minor_version, g_plugin_desc.name,
                                           g_plugin_desc.description, g_plugin_desc.plugin_init, g_plugin_desc.version,
                                           g_plugin_desc.license, g_plugin_desc.source, g_plugin_desc.package,
                                           g_plugin_desc.origin);
}

/* Minimal synthetic 16x16 H.264 Baseline Annex-B IDR frame (SPS + PPS + IDR). */
static const uint8_t k_test_h264_16x16[54] = {
    0x00, 0x00, 0x00, 0x01, 0x67, 0x42, 0xc0, 0x0a, 0xdd, 0xec, 0x04, 0x40, 0x00, 0x00, 0x03, 0x00, 0x40, 0x00,
    0x00, 0x0f, 0x03, 0xc4, 0x89, 0xe0, 0x00, 0x00, 0x00, 0x01, 0x68, 0xce, 0x3c, 0x80, 0x00, 0x00, 0x01, 0x65,
    0x88, 0x84, 0x3f, 0x11, 0x8a, 0x00, 0x02, 0x08, 0x71, 0xc0, 0x00, 0x40, 0xca, 0x38, 0x00, 0x08, 0x00, 0x60,
};

/* Minimal synthetic 16x16 VP8 keyframe generated via libvpx. */
static const uint8_t k_test_vp8_16x16[56] = {
    0xb0, 0x02, 0x00, 0x9d, 0x01, 0x2a, 0x10, 0x00, 0x10, 0x00, 0x00, 0x47, 0x08, 0x85, 0x85, 0x88, 0x85, 0x84, 0x88,
    0x02, 0x02, 0x02, 0x75, 0xaa, 0x03, 0xf8, 0x02, 0x0c, 0xfd, 0x28, 0x00, 0xfe, 0xff, 0x4d, 0x12, 0xff, 0xfc, 0x58,
    0x57, 0xf1, 0x61, 0x5f, 0xc5, 0x85, 0x7f, 0xf1, 0x61, 0x5f, 0xfc, 0xfc, 0xce, 0xed, 0xc5, 0xfc, 0xe6, 0x00,
};

static int krait_self_test_decode_16x16(enum AVCodecID cid, const uint8_t* data, size_t len) {
    const AVCodec* codec = g_ff.avcodec_find_decoder(cid);
    AVCodecContext* ctx = g_ff.avcodec_alloc_context3(codec);
    AVPacket* pkt = g_ff.av_packet_alloc();
    AVFrame* frame = g_ff.av_frame_alloc();
    if (!codec || !ctx || !pkt || !frame) {
        if (ctx) {
            g_ff.avcodec_free_context(&ctx);
        }
        if (pkt) {
            g_ff.av_packet_free(&pkt);
        }
        if (frame) {
            g_ff.av_frame_free(&frame);
        }
        return 20;
    }

    int rc = 21;
    if (g_ff.avcodec_open2(ctx, codec, NULL) == 0) {
        uint8_t* padded = (uint8_t*)calloc(1, len + AV_INPUT_BUFFER_PADDING_SIZE);
        if (padded) {
            memcpy(padded, data, len);
            pkt->data = padded;
            pkt->size = (int)len;
            int sr = g_ff.avcodec_send_packet(ctx, pkt);
            g_ff.av_packet_unref(pkt);
            if (sr == 0) {
                (void)g_ff.avcodec_send_packet(ctx, NULL);
                if (g_ff.avcodec_receive_frame(ctx, frame) == 0 && frame->width == 16 && frame->height == 16) {
                    uint8_t nv12_16[384];
                    rc = (krait_pack_frame_nv12(frame, nv12_16, sizeof(nv12_16)) == 0) ? 0 : 24;
                } else {
                    rc = 23;
                }
            } else {
                rc = 22;
            }
            free(padded);
        }
    }

    g_ff.av_frame_free(&frame);
    g_ff.av_packet_free(&pkt);
    g_ff.avcodec_free_context(&ctx);
    return rc;
}

static int krait_self_test_audio_pack(void) {
    float out[8];
    AVFrame f;

    /* FLTP stereo -> interleaved. */
    {
        float l[2] = {0.25f, 0.5f};
        float r[2] = {-0.25f, -0.5f};
        memset(&f, 0, sizeof(f));
        f.format = AV_SAMPLE_FMT_FLTP;
        f.nb_samples = 2;
        f.data[0] = (uint8_t*)l;
        f.data[1] = (uint8_t*)r;
        if (krait_pack_audio_f32(&f, 2, out, 8) != 0 || out[0] != 0.25f || out[1] != -0.25f || out[2] != 0.5f ||
            out[3] != -0.5f) {
            return 40;
        }
    }
    /* S16 interleaved. */
    {
        int16_t s[2] = {-32768, 16384};
        memset(&f, 0, sizeof(f));
        f.format = AV_SAMPLE_FMT_S16;
        f.nb_samples = 1;
        f.data[0] = (uint8_t*)s;
        if (krait_pack_audio_f32(&f, 2, out, 8) != 0 || out[0] != -1.0f || out[1] != 0.5f) {
            return 41;
        }
    }
    /* S16 planar. */
    {
        int16_t l[1] = {8192};
        int16_t r[1] = {-8192};
        memset(&f, 0, sizeof(f));
        f.format = AV_SAMPLE_FMT_S16P;
        f.nb_samples = 1;
        f.data[0] = (uint8_t*)l;
        f.data[1] = (uint8_t*)r;
        if (krait_pack_audio_f32(&f, 2, out, 8) != 0 || out[0] != 0.25f || out[1] != -0.25f) {
            return 42;
        }
    }
    /* S32 interleaved. */
    {
        int32_t s[2] = {INT32_MIN, 1073741824};
        memset(&f, 0, sizeof(f));
        f.format = AV_SAMPLE_FMT_S32;
        f.nb_samples = 1;
        f.data[0] = (uint8_t*)s;
        if (krait_pack_audio_f32(&f, 2, out, 8) != 0 || out[0] != -1.0f || out[1] != 0.5f) {
            return 43;
        }
    }
    /* U8 interleaved. */
    {
        uint8_t s[2] = {0, 128};
        memset(&f, 0, sizeof(f));
        f.format = AV_SAMPLE_FMT_U8;
        f.nb_samples = 1;
        f.data[0] = s;
        if (krait_pack_audio_f32(&f, 2, out, 8) != 0 || out[0] != -1.0f || out[1] != 0.0f) {
            return 44;
        }
    }
    /* DBLP planar. */
    {
        double l[1] = {0.5};
        double r[1] = {-0.125};
        memset(&f, 0, sizeof(f));
        f.format = AV_SAMPLE_FMT_DBLP;
        f.nb_samples = 1;
        f.data[0] = (uint8_t*)l;
        f.data[1] = (uint8_t*)r;
        if (krait_pack_audio_f32(&f, 2, out, 8) != 0 || out[0] != 0.5f || out[1] != -0.125f) {
            return 45;
        }
        /* NULL plane rejected. */
        f.data[1] = NULL;
        if (krait_pack_audio_f32(&f, 2, out, 8) == 0) {
            return 46;
        }
        /* Undersized destination rejected. */
        f.data[1] = (uint8_t*)r;
        if (krait_pack_audio_f32(&f, 2, out, 1) == 0) {
            return 47;
        }
    }
    /* Unsupported format rejected. */
    {
        memset(&f, 0, sizeof(f));
        f.format = AV_SAMPLE_FMT_NONE;
        f.nb_samples = 1;
        f.data[0] = (uint8_t*)out;
        if (krait_pack_audio_f32(&f, 2, out, 8) == 0) {
            return 48;
        }
    }
    return 0;
}

#if LIBAVUTIL_VERSION_INT >= AV_VERSION_INT(57, 24, 100)
typedef struct {
    const AVCodec* (*find_encoder)(enum AVCodecID id);
    int (*send_frame)(AVCodecContext* ctx, const AVFrame* frame);
    int (*receive_packet)(AVCodecContext* ctx, AVPacket* pkt);
    int (*frame_get_buffer)(AVFrame* frame, int align);
    int (*ch_layout_default)(AVChannelLayout* layout, int nb_channels);
} KraitFfEncApi;

static int krait_ff_sym(void* handle, const char* name, void* out_fn) {
    void* p = dlsym(handle, name);
    memcpy(out_fn, &p, sizeof(p));
    return p != NULL;
}

static int krait_self_test_flac_roundtrip(void) {
    KraitFfEncApi e;
    memset(&e, 0, sizeof(e));
    if (!krait_ff_sym(g_ff.avcodec_handle, "avcodec_find_encoder", &e.find_encoder) ||
        !krait_ff_sym(g_ff.avcodec_handle, "avcodec_send_frame", &e.send_frame) ||
        !krait_ff_sym(g_ff.avcodec_handle, "avcodec_receive_packet", &e.receive_packet) ||
        !krait_ff_sym(g_ff.avutil_handle, "av_frame_get_buffer", &e.frame_get_buffer) ||
        !krait_ff_sym(g_ff.avutil_handle, "av_channel_layout_default", &e.ch_layout_default)) {
        return 0;
    }
    const AVCodec* enc = e.find_encoder(AV_CODEC_ID_FLAC);
    const AVCodec* dec = g_ff.avcodec_find_decoder(AV_CODEC_ID_FLAC);
    if (!enc || !dec) {
        return 0;
    }

    enum { kSamples = 4608, kChannels = 2 };
    int16_t src[kSamples * kChannels];
    for (int i = 0; i < kSamples; ++i) {
        for (int c = 0; c < kChannels; ++c) {
            src[i * kChannels + c] = (int16_t)(((i * 7 + c * 1000) % 20000) - 10000);
        }
    }

    int rc = 50;
    AVCodecContext* ectx = g_ff.avcodec_alloc_context3(enc);
    AVCodecContext* dctx = g_ff.avcodec_alloc_context3(dec);
    AVFrame* in = g_ff.av_frame_alloc();
    AVFrame* out = g_ff.av_frame_alloc();
    AVPacket* pkt = g_ff.av_packet_alloc();
    float* decoded = (float*)calloc((size_t)kSamples * kChannels, sizeof(float));
    size_t decoded_frames = 0;
    if (!ectx || !dctx || !in || !out || !pkt || !decoded) {
        goto done;
    }

    ectx->sample_fmt = AV_SAMPLE_FMT_S16;
    ectx->sample_rate = 48000;
    ectx->time_base.num = 1;
    ectx->time_base.den = 48000;
    e.ch_layout_default(&ectx->ch_layout, kChannels);
    if (g_ff.avcodec_open2(ectx, enc, NULL) < 0) {
        rc = 51;
        goto done;
    }

    in->nb_samples = kSamples;
    in->format = AV_SAMPLE_FMT_S16;
    in->sample_rate = 48000;
    e.ch_layout_default(&in->ch_layout, kChannels);
    if (e.frame_get_buffer(in, 0) < 0) {
        rc = 52;
        goto done;
    }
    memcpy(in->data[0], src, sizeof(src));

    dctx->sample_rate = 48000;
    e.ch_layout_default(&dctx->ch_layout, kChannels);
    if (ectx->extradata && ectx->extradata_size > 0) {
        dctx->extradata = (uint8_t*)g_ff.av_mallocz((size_t)ectx->extradata_size + AV_INPUT_BUFFER_PADDING_SIZE);
        if (!dctx->extradata) {
            goto done;
        }
        memcpy(dctx->extradata, ectx->extradata, (size_t)ectx->extradata_size);
        dctx->extradata_size = ectx->extradata_size;
    }
    if (g_ff.avcodec_open2(dctx, dec, NULL) < 0) {
        rc = 53;
        goto done;
    }

    if (e.send_frame(ectx, in) < 0 || e.send_frame(ectx, NULL) < 0) {
        rc = 54;
        goto done;
    }
    while (e.receive_packet(ectx, pkt) == 0) {
        if (g_ff.avcodec_send_packet(dctx, pkt) < 0) {
            g_ff.av_packet_unref(pkt);
            rc = 55;
            goto done;
        }
        g_ff.av_packet_unref(pkt);
        while (g_ff.avcodec_receive_frame(dctx, out) == 0) {
            size_t n = (size_t)out->nb_samples;
            if (decoded_frames + n > kSamples ||
                krait_pack_audio_f32(out, kChannels, decoded + decoded_frames * kChannels,
                                     ((size_t)kSamples - decoded_frames) * kChannels) != 0) {
                g_ff.av_frame_unref(out);
                rc = 56;
                goto done;
            }
            decoded_frames += n;
            g_ff.av_frame_unref(out);
        }
    }
    if (decoded_frames != kSamples) {
        rc = 57;
        goto done;
    }
    rc = 0;
    for (int i = 0; i < kSamples * kChannels; ++i) {
        float want = (float)src[i] / 32768.0f;
        float diff = decoded[i] - want;
        if (diff > 1e-6f || diff < -1e-6f) {
            rc = 58;
            break;
        }
    }

done:
    free(decoded);
    if (ectx) {
        g_ff.avcodec_free_context(&ectx);
    }
    if (dctx) {
        g_ff.avcodec_free_context(&dctx);
    }
    if (in) {
        g_ff.av_frame_free(&in);
    }
    if (out) {
        g_ff.av_frame_free(&out);
    }
    if (pkt) {
        g_ff.av_packet_free(&pkt);
    }
    return rc;
}
#else
static int krait_self_test_flac_roundtrip(void) {
    return 0;
}
#endif

KRAIT_EXPORT int krait_avdec_self_test(void) {
    if (krait_ff_load() != 0) {
        return 1;
    }

    enum AVCodecID required[] = {
        AV_CODEC_ID_H264, AV_CODEC_ID_HEVC, AV_CODEC_ID_MPEG4,  AV_CODEC_ID_MPEG2VIDEO, AV_CODEC_ID_WMV3,
        AV_CODEC_ID_VP8,  AV_CODEC_ID_VP9,  AV_CODEC_ID_THEORA, AV_CODEC_ID_MJPEG,
    };
    for (size_t i = 0; i < sizeof(required) / sizeof(required[0]); ++i) {
        if (!g_ff.avcodec_find_decoder(required[i])) {
            return 2 + (int)i;
        }
    }

    /* Verify Xiph 2-byte big-endian length-prefixed extradata packing (Theora). */
    {
        const uint8_t p0[3] = {0x80, 't', 'h'};
        const uint8_t p1[2] = {0x81, 'c'};
        const uint8_t p2[4] = {0x82, 0x11, 0x22, 0x33};
        const uint8_t* ptrs[3] = {p0, p1, p2};
        const size_t lens[3] = {sizeof(p0), sizeof(p1), sizeof(p2)};
        uint8_t* packed = NULL;
        size_t packed_len = 0;
        if (krait_pack_xiph_extradata(ptrs, lens, 3, &packed, &packed_len) != 0) {
            return 14;
        }
        int ok = (packed_len == 15) && (packed[0] == 0x00 && packed[1] == 0x03 && packed[2] == 0x80) &&
                 (packed[5] == 0x00 && packed[6] == 0x02 && packed[7] == 0x81) &&
                 (packed[9] == 0x00 && packed[10] == 0x04 && packed[14] == 0x33);
        free(packed);
        if (!ok) {
            return 15;
        }
    }

    /* Verify NV12 stride and plane packing at aligned (64x64) and unaligned (854x480) sizes. */
    if (krait_nv12_stride(64) != 64 || krait_nv12_total_size(64, 64) != 6144) {
        return 10;
    }
    if (krait_nv12_stride(854) != 856 || krait_nv12_total_size(854, 480) != 616320) {
        return 11;
    }

    {
        const int w = 854;
        const int h = 480;
        const int cw = w / 2;
        const int ch = h / 2;
        uint8_t* y_src = (uint8_t*)malloc((size_t)(w * h));
        uint8_t* u_src = (uint8_t*)malloc((size_t)(cw * ch));
        uint8_t* v_src = (uint8_t*)malloc((size_t)(cw * ch));
        size_t total = krait_nv12_total_size(w, h);
        uint8_t* nv12 = (uint8_t*)calloc(1, total);
        if (!y_src || !u_src || !v_src || !nv12) {
            free(y_src);
            free(u_src);
            free(v_src);
            free(nv12);
            return 12;
        }
        memset(y_src, 0x5A, (size_t)(w * h));
        memset(u_src, 0x33, (size_t)(cw * ch));
        memset(v_src, 0xCC, (size_t)(cw * ch));
        y_src[w * 2 + 17] = 0x99;
        u_src[cw + 8] = 0x44;
        v_src[cw + 8] = 0xBB;

        AVFrame syn;
        memset(&syn, 0, sizeof(syn));
        syn.format = AV_PIX_FMT_YUV420P;
        syn.width = w;
        syn.height = h;
        syn.data[0] = y_src;
        syn.data[1] = u_src;
        syn.data[2] = v_src;
        syn.linesize[0] = w;
        syn.linesize[1] = cw;
        syn.linesize[2] = cw;

        int pack_rc = krait_pack_frame_nv12(&syn, nv12, total);
        int ok = (pack_rc == 0) && (nv12[856 * 2 + 17] == 0x99) && (nv12[410880 + 856 + 16] == 0x44) &&
                 (nv12[410880 + 856 + 17] == 0xBB);
        free(y_src);
        free(u_src);
        free(v_src);
        free(nv12);
        if (!ok) {
            return 13;
        }
    }

    /* Verify MJPEG YUVJ422P/YUVJ444P packing and NULL plane rejection. */
    {
        uint8_t y[16];
        uint8_t u[16];
        uint8_t v[16];
        uint8_t nv12[24];
        memset(y, 0x70, sizeof(y));
        memset(u, 0x22, sizeof(u));
        memset(v, 0xdd, sizeof(v));

        AVFrame f;
        memset(&f, 0, sizeof(f));
        f.format = AV_PIX_FMT_YUVJ422P;
        f.width = 4;
        f.height = 4;
        f.data[0] = y;
        f.data[1] = u;
        f.data[2] = v;
        f.linesize[0] = 4;
        f.linesize[1] = 2;
        f.linesize[2] = 2;
        if (krait_pack_frame_nv12(&f, nv12, sizeof(nv12)) != 0 || nv12[16] != 0x22 || nv12[17] != 0xdd) {
            return 16;
        }

        f.format = AV_PIX_FMT_YUVJ444P;
        f.linesize[1] = 4;
        f.linesize[2] = 4;
        if (krait_pack_frame_nv12(&f, nv12, sizeof(nv12)) != 0 || nv12[16] != 0x22 || nv12[17] != 0xdd) {
            return 17;
        }

        f.data[2] = NULL;
        if (krait_pack_frame_nv12(&f, nv12, sizeof(nv12)) == 0) {
            return 18;
        }

        f.format = AV_PIX_FMT_NV12;
        f.data[1] = NULL;
        if (krait_pack_frame_nv12(&f, nv12, sizeof(nv12)) == 0) {
            return 19;
        }
    }

    /* Verify NULL Xiph packet rejection, undersized linesize rejection, padding zeroing, and odd 10-bit stride. */
    {
        const uint8_t* bad_ptrs[1] = {NULL};
        const size_t bad_lens[1] = {4};
        uint8_t* packed = NULL;
        size_t packed_len = 0;
        if (krait_pack_xiph_extradata(bad_ptrs, bad_lens, 1, &packed, &packed_len) == 0) {
            free(packed);
            return 20;
        }

        uint8_t y5[15];
        uint8_t u5[6];
        uint8_t v5[6];
        uint8_t nv12_5[48];
        memset(y5, 0x41, sizeof(y5));
        memset(u5, 0x52, sizeof(u5));
        memset(v5, 0x63, sizeof(v5));
        memset(nv12_5, 0xEE, sizeof(nv12_5));
        AVFrame odd;
        memset(&odd, 0, sizeof(odd));
        odd.format = AV_PIX_FMT_YUV420P;
        odd.width = 5;
        odd.height = 3;
        odd.data[0] = y5;
        odd.data[1] = u5;
        odd.data[2] = v5;
        odd.linesize[0] = 4;
        odd.linesize[1] = 3;
        odd.linesize[2] = 3;
        if (krait_pack_frame_nv12(&odd, nv12_5, sizeof(nv12_5)) == 0) {
            return 21;
        }
        odd.linesize[0] = 5;
        if (krait_pack_frame_nv12(&odd, nv12_5, sizeof(nv12_5)) != 0) {
            return 22;
        }
        if (nv12_5[5] != 0 || nv12_5[6] != 0 || nv12_5[7] != 0) {
            return 23;
        }

        uint8_t y10[2 * 9];
        uint8_t u10[2 * 5];
        uint8_t v10[2 * 5];
        uint8_t nv12_10[12];
        memset(y10, 0, sizeof(y10));
        memset(u10, 0, sizeof(u10));
        memset(v10, 0, sizeof(v10));
        uint16_t s_val = 0x0200u;
        memcpy(y10 + 1, &s_val, sizeof(s_val));
        AVFrame f10;
        memset(&f10, 0, sizeof(f10));
        f10.format = AV_PIX_FMT_YUV420P10LE;
        f10.width = 2;
        f10.height = 2;
        f10.data[0] = y10 + 1;
        f10.data[1] = u10 + 1;
        f10.data[2] = v10 + 1;
        f10.linesize[0] = 5;
        f10.linesize[1] = 3;
        f10.linesize[2] = 3;
        if (krait_pack_frame_nv12(&f10, nv12_10, sizeof(nv12_10)) != 0 || nv12_10[0] != 0x80u) {
            return 24;
        }
    }

    /* Required host audio decoders. */
    {
        enum AVCodecID audio_required[] = {
            AV_CODEC_ID_AAC,    AV_CODEC_ID_MP3,  AV_CODEC_ID_WMAV2, AV_CODEC_ID_AC3,
            AV_CODEC_ID_VORBIS, AV_CODEC_ID_FLAC, AV_CODEC_ID_OPUS,
        };
        for (size_t i = 0; i < sizeof(audio_required) / sizeof(audio_required[0]); ++i) {
            if (!g_ff.avcodec_find_decoder(audio_required[i])) {
                return 30 + (int)i;
            }
        }
    }

    {
        int arc = krait_self_test_audio_pack();
        if (arc != 0) {
            return arc;
        }
        arc = krait_self_test_flac_roundtrip();
        if (arc != 0) {
            return arc;
        }
    }

    /* Decode embedded 16x16 H.264 IDR and VP8 keyframe through host libavcodec. */
    int rc = krait_self_test_decode_16x16(AV_CODEC_ID_H264, k_test_h264_16x16, sizeof(k_test_h264_16x16));
    if (rc != 0) {
        return rc;
    }
    rc = krait_self_test_decode_16x16(AV_CODEC_ID_VP8, k_test_vp8_16x16, sizeof(k_test_vp8_16x16));
    if (rc != 0) {
        return 100 + rc;
    }
    return 0;
}

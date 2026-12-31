// SPDX-License-Identifier: GPL-3.0-only
#include <stdint.h>

#ifdef KRAIT_APPMODEL_HOST_TEST
extern void* GetProcessHeap(void);
extern void* HeapAlloc(void* heap, uint32_t flags, uint64_t bytes);
extern int32_t HeapFree(void* heap, uint32_t flags, void* mem);
extern void OutputDebugStringA(const char* msg);
extern uint32_t GetEnvironmentVariableA(const char* name, char* buf, uint32_t size);
extern void* LoadLibraryA(const char* name);
extern void* GetProcAddress(void* mod, const char* proc);
#else
int _fltused = 0;
extern void* GetProcessHeap(void);
extern void* HeapAlloc(void* heap, uint32_t flags, uint64_t bytes);
extern int32_t HeapFree(void* heap, uint32_t flags, void* mem);
extern void OutputDebugStringA(const char* msg);
extern uint32_t GetEnvironmentVariableA(const char* name, char* buf, uint32_t size);
extern void* LoadLibraryA(const char* name);
extern void* GetProcAddress(void* mod, const char* proc);
#endif

#define AM_ERROR_SUCCESS 0
#define AM_ERROR_INVALID_PARAMETER 87
#define AM_ERROR_INSUFFICIENT_BUFFER 122
#define AM_ERROR_NOT_FOUND 1168
#define AM_ERROR_APPMODEL_NO_PACKAGE 15700

#define AM_PROCESSOR_ARCH_AMD64 9u
#define AM_PKG_INFO_MAGIC 0x4B504D41u

#define AM_E_POINTER ((int32_t)0x80004003u)
#define AM_E_OUTOFMEMORY ((int32_t)0x8007000Eu)
#define AM_E_INVALIDARG ((int32_t)0x80070057u)
#define AM_E_BOUNDS ((int32_t)0x8000000Bu)
#define AM_CLASS_E_NOAGGREGATION ((int32_t)0x80040110u)

typedef struct AmGuid {
    uint32_t data1;
    uint16_t data2;
    uint16_t data3;
    uint8_t data4[8];
} AmGuid;

typedef struct AmPackageVersion {
    uint16_t revision;
    uint16_t build;
    uint16_t minor;
    uint16_t major;
} AmPackageVersion;

typedef struct AmPackageId {
    uint32_t reserved;
    uint32_t processor_architecture;
    AmPackageVersion version;
    uint16_t* name;
    uint16_t* publisher;
    uint16_t* resource_id;
    uint16_t* publisher_id;
} AmPackageId;

typedef struct AmPackageInfo {
    uint32_t reserved;
    uint32_t flags;
    uint16_t* path;
    uint16_t* package_full_name;
    uint16_t* package_family_name;
    AmPackageId package_id;
} AmPackageInfo;

typedef struct AmPackageInfoRef {
    uint32_t magic;
    uint32_t flags;
} AmPackageInfoRef;

typedef struct AmRect {
    float x;
    float y;
    float width;
    float height;
} AmRect;

typedef struct AmColor {
    uint8_t a;
    uint8_t r;
    uint8_t g;
    uint8_t b;
} AmColor;

typedef struct AmObj {
    const void* const* vtbl;
    int32_t ref_count;
    struct AmObj* inner_result;
    void* completed_handler;
    uint32_t overlay_pos;
    uint32_t item_kind;
    uint32_t fullscreen;
    uint64_t next_token;
} AmObj;

static uint64_t g_am_token = 1u;

static void am_zero(void* dst, uint64_t n) {
    volatile uint8_t* p = (volatile uint8_t*)dst;
    uint64_t i;
    for (i = 0u; i < n; ++i) {
        p[i] = 0u;
    }
}

static int am_wstr_contains(const uint16_t* hay, const char* needle) {
    uint32_t i = 0u;
    if (!hay || !needle || needle[0] == '\0') {
        return 0;
    }
    while (hay[i] != 0u) {
        uint32_t j = 0u;
        while (needle[j] != '\0' && hay[i + j] != 0u) {
            uint16_t c1 = hay[i + j];
            uint16_t c2 = (uint16_t)(unsigned char)needle[j];
            if (c1 >= 'A' && c1 <= 'Z') {
                c1 = (uint16_t)(c1 + 32u);
            }
            if (c2 >= 'A' && c2 <= 'Z') {
                c2 = (uint16_t)(c2 + 32u);
            }
            if (c1 != c2) {
                break;
            }
            ++j;
        }
        if (needle[j] == '\0') {
            return 1;
        }
        ++i;
    }
    return 0;
}

static uint32_t am_add_ref(AmObj* self) {
    if (!self) {
        return 0u;
    }
    return (uint32_t)__atomic_add_fetch(&self->ref_count, 1, __ATOMIC_ACQ_REL);
}

typedef uint32_t (*AmUnkRefFn)(void*);
typedef int32_t (*AmAsyncCompletedFn)(void*, void*, uint32_t);

static uint32_t am_release(AmObj* self) {
    int32_t rem;
    if (!self) {
        return 0u;
    }
    rem = __atomic_sub_fetch(&self->ref_count, 1, __ATOMIC_ACQ_REL);
    if (rem <= 0) {
        if (self->inner_result) {
            am_release(self->inner_result);
        }
        if (self->completed_handler) {
            void** hvtbl = *(void***)self->completed_handler;
            if (hvtbl && hvtbl[2]) {
                ((AmUnkRefFn)(uintptr_t)hvtbl[2])(self->completed_handler);
            }
        }
        HeapFree(GetProcessHeap(), 0u, self);
        return 0u;
    }
    return (uint32_t)rem;
}

static AmObj* am_alloc(const void* const* vtbl) {
    AmObj* obj = (AmObj*)HeapAlloc(GetProcessHeap(), 8u, (uint64_t)sizeof(AmObj));
    if (!obj) {
        return (AmObj*)0;
    }
    am_zero(obj, (uint64_t)sizeof(AmObj));
    obj->vtbl = vtbl;
    obj->ref_count = 1;
    return obj;
}

static int32_t am_qi(AmObj* self, const AmGuid* riid, void** out) {
    (void)riid;
    if (!out) {
        return AM_E_POINTER;
    }
    *out = (void*)0;
    if (!self) {
        return AM_E_POINTER;
    }
    am_add_ref(self);
    *out = self;
    return 0;
}

static int32_t am_get_iids(AmObj* self, uint32_t* count, void** iids) {
    (void)self;
    if (count) {
        *count = 0u;
    }
    if (iids) {
        *iids = (void*)0;
    }
    return 0;
}

static int32_t am_get_runtime_class_name(AmObj* self, void** name) {
    (void)self;
    if (name) {
        *name = (void*)0;
    }
    return 0;
}

static int32_t am_get_trust_level(AmObj* self, uint32_t* level) {
    (void)self;
    if (level) {
        *level = 0u;
    }
    return 0;
}

static int32_t am_ok(void) {
    return 0;
}

static int32_t am_out_zero_u32(AmObj* self, uint32_t* out) {
    (void)self;
    if (!out) {
        return AM_E_POINTER;
    }
    *out = 0u;
    return 0;
}

static int32_t am_out_zero_u8(AmObj* self, uint8_t* out) {
    (void)self;
    if (!out) {
        return AM_E_POINTER;
    }
    *out = 0u;
    return 0;
}

static int32_t am_out_one_u8(AmObj* self, uint8_t* out) {
    (void)self;
    if (!out) {
        return AM_E_POINTER;
    }
    *out = 1u;
    return 0;
}

static int32_t am_add_event_token(AmObj* self, void* handler, int64_t* token) {
    (void)self;
    (void)handler;
    if (!token) {
        return AM_E_POINTER;
    }
    *token = (int64_t)__atomic_fetch_add(&g_am_token, 1u, __ATOMIC_ACQ_REL);
    return 0;
}

static int32_t am_remove_event_token(AmObj* self, int64_t token) {
    (void)self;
    (void)token;
    return 0;
}

/* ---- Forward vtable declarations ---- */
static const void* const g_async_op_vtbl[14];
static const void* const g_vector_view_vtbl[10];
static const void* const g_store_license_vtbl[12];
static const void* const g_store_product_vtbl[16];
static const void* const g_store_product_res_vtbl[8];
static const void* const g_store_consumable_res_vtbl[9];
static const void* const g_store_context_vtbl[20];
static const void* const g_store_context_statics_vtbl[8];
static const void* const g_license_info_vtbl[12];
static const void* const g_current_app_statics_vtbl[10];
static const void* const g_gamebar_statics_vtbl[12];
static const void* const g_gamechat_overlay_vtbl[9];
static const void* const g_gamechat_overlay_statics_vtbl[7];
static const void* const g_gamelist_statics_vtbl[10];
static const void* const g_generic_factory_vtbl[7];
static const void* const g_cf_vtbl[5];
static const void* const g_xaudio2_fallback_vtbl[28];

/* ---- IAsyncOperation<T> ---- */
static int32_t async_put_completed(AmObj* self, void* handler) {
    if (!self) {
        return AM_E_POINTER;
    }
    if (self->completed_handler) {
        void** oldv = *(void***)self->completed_handler;
        if (oldv && oldv[2]) {
            ((AmUnkRefFn)(uintptr_t)oldv[2])(self->completed_handler);
        }
    }
    self->completed_handler = handler;
    if (handler) {
        void** hvtbl = *(void***)handler;
        if (hvtbl && hvtbl[1]) {
            ((AmUnkRefFn)(uintptr_t)hvtbl[1])(handler);
        }
        if (hvtbl && hvtbl[3]) {
            ((AmAsyncCompletedFn)(uintptr_t)hvtbl[3])(handler, self, 1u);
        }
    }
    return 0;
}

static int32_t async_get_completed(AmObj* self, void** out) {
    if (!self || !out) {
        return AM_E_POINTER;
    }
    *out = self->completed_handler;
    if (*out) {
        void** hvtbl = *(void***)(*out);
        if (hvtbl && hvtbl[1]) {
            ((AmUnkRefFn)(uintptr_t)hvtbl[1])(*out);
        }
    }
    return 0;
}

static int32_t async_get_results(AmObj* self, void** out) {
    if (!self || !out) {
        return AM_E_POINTER;
    }
    *out = self->inner_result;
    if (self->inner_result) {
        am_add_ref(self->inner_result);
    }
    return 0;
}

static int32_t async_get_id(AmObj* self, uint32_t* out) {
    (void)self;
    if (!out) {
        return AM_E_POINTER;
    }
    *out = 1u;
    return 0;
}

static int32_t async_get_status(AmObj* self, uint32_t* out) {
    (void)self;
    if (!out) {
        return AM_E_POINTER;
    }
    *out = 1u; /* AsyncStatus::Completed */
    return 0;
}

static int32_t async_get_error_code(AmObj* self, int32_t* out) {
    (void)self;
    if (!out) {
        return AM_E_POINTER;
    }
    *out = 0;
    return 0;
}

static AmObj* make_async_with_result(AmObj* result_owned) {
    AmObj* op = am_alloc(g_async_op_vtbl);
    if (!op) {
        if (result_owned) {
            am_release(result_owned);
        }
        return (AmObj*)0;
    }
    op->inner_result = result_owned;
    return op;
}

static const void* const g_async_op_vtbl[14] = {
    (const void*)am_qi,
    (const void*)am_add_ref,
    (const void*)am_release,
    (const void*)am_get_iids,
    (const void*)am_get_runtime_class_name,
    (const void*)am_get_trust_level,
    (const void*)async_put_completed,
    (const void*)async_get_completed,
    (const void*)async_get_results,
    (const void*)async_get_id,
    (const void*)async_get_status,
    (const void*)async_get_error_code,
    (const void*)am_ok,
    (const void*)am_ok,
};

/* ---- Empty IVectorView ---- */
static int32_t vv_get_at(AmObj* self, uint32_t idx, void** out) {
    (void)self;
    (void)idx;
    if (out) {
        *out = (void*)0;
    }
    return (int32_t)0x8000000Bu; /* E_BOUNDS */
}

static int32_t vv_index_of(AmObj* self, void* val, uint32_t* idx, uint8_t* found) {
    (void)self;
    (void)val;
    if (idx) {
        *idx = 0u;
    }
    if (found) {
        *found = 0u;
    }
    return 0;
}

static const void* const g_vector_view_vtbl[10] = {
    (const void*)am_qi,
    (const void*)am_add_ref,
    (const void*)am_release,
    (const void*)am_get_iids,
    (const void*)am_get_runtime_class_name,
    (const void*)am_get_trust_level,
    (const void*)vv_get_at,
    (const void*)am_out_zero_u32,
    (const void*)vv_index_of,
    (const void*)am_out_zero_u32,
};

/* ---- Windows.Services.Store ---- */
static int32_t store_out_null_ptr(AmObj* self, void** out) {
    (void)self;
    if (!out) {
        return AM_E_POINTER;
    }
    *out = (void*)0;
    return 0;
}

static int32_t store_out_zero_i64(AmObj* self, int64_t* out) {
    (void)self;
    if (!out) {
        return AM_E_POINTER;
    }
    *out = 0;
    return 0;
}

static int32_t store_out_max_time(AmObj* self, int64_t* out) {
    (void)self;
    if (!out) {
        return AM_E_POINTER;
    }
    *out = 0x7FFFFFFFFFFFFFFFLL;
    return 0;
}

static const void* const g_store_license_vtbl[12] = {
    (const void*)am_qi,
    (const void*)am_add_ref,
    (const void*)am_release,
    (const void*)am_get_iids,
    (const void*)am_get_runtime_class_name,
    (const void*)am_get_trust_level,
    (const void*)store_out_null_ptr, /* get_SkuStoreId */
    (const void*)am_out_one_u8,      /* get_IsActive */
    (const void*)am_out_zero_u8,     /* get_IsTrial */
    (const void*)store_out_max_time, /* get_ExpirationDate */
    (const void*)store_out_null_ptr, /* get_ExtendedJsonData */
    (const void*)store_out_null_ptr, /* get_AddOnLicenses */
};

static const void* const g_store_product_vtbl[16] = {
    (const void*)am_qi,
    (const void*)am_add_ref,
    (const void*)am_release,
    (const void*)am_get_iids,
    (const void*)am_get_runtime_class_name,
    (const void*)am_get_trust_level,
    (const void*)store_out_null_ptr,
    (const void*)store_out_null_ptr,
    (const void*)store_out_null_ptr,
    (const void*)store_out_null_ptr,
    (const void*)store_out_null_ptr,
    (const void*)store_out_null_ptr,
    (const void*)am_out_zero_u8,
    (const void*)store_out_null_ptr,
    (const void*)store_out_null_ptr,
    (const void*)store_out_null_ptr,
};

static int32_t store_product_res_get_product(AmObj* self, void** out) {
    (void)self;
    if (!out) {
        return AM_E_POINTER;
    }
    *out = am_alloc(g_store_product_vtbl);
    return *out ? 0 : AM_E_OUTOFMEMORY;
}

static const void* const g_store_product_res_vtbl[8] = {
    (const void*)am_qi,
    (const void*)am_add_ref,
    (const void*)am_release,
    (const void*)am_get_iids,
    (const void*)am_get_runtime_class_name,
    (const void*)am_get_trust_level,
    (const void*)store_product_res_get_product,
    (const void*)am_out_zero_u32, /* get_ExtendedError */
};

static const void* const g_store_consumable_res_vtbl[9] = {
    (const void*)am_qi,
    (const void*)am_add_ref,
    (const void*)am_release,
    (const void*)am_get_iids,
    (const void*)am_get_runtime_class_name,
    (const void*)am_get_trust_level,
    (const void*)store_out_null_ptr, /* get_TrackingId */
    (const void*)am_out_zero_u32,    /* get_Status (Succeeded=0) */
    (const void*)am_out_zero_u32,    /* get_BalanceRemaining */
};

static int32_t store_ctx_get_app_license_async(AmObj* self, void** out) {
    AmObj* lic;
    (void)self;
    if (!out) {
        return AM_E_POINTER;
    }
    lic = am_alloc(g_store_license_vtbl);
    if (!lic) {
        return AM_E_OUTOFMEMORY;
    }
    *out = make_async_with_result(lic);
    return *out ? 0 : AM_E_OUTOFMEMORY;
}

static int32_t store_ctx_get_product_for_app_async(AmObj* self, void** out) {
    AmObj* res;
    (void)self;
    if (!out) {
        return AM_E_POINTER;
    }
    res = am_alloc(g_store_product_res_vtbl);
    if (!res) {
        return AM_E_OUTOFMEMORY;
    }
    *out = make_async_with_result(res);
    return *out ? 0 : AM_E_OUTOFMEMORY;
}

static int32_t store_ctx_get_products_async(AmObj* self, void* a, void* b, void** out) {
    AmObj* vv;
    (void)self;
    (void)a;
    (void)b;
    if (!out) {
        return AM_E_POINTER;
    }
    vv = am_alloc(g_vector_view_vtbl);
    if (!vv) {
        return AM_E_OUTOFMEMORY;
    }
    *out = make_async_with_result(vv);
    return *out ? 0 : AM_E_OUTOFMEMORY;
}

static int32_t store_ctx_get_assoc_products_async(AmObj* self, void* a, void** out) {
    return store_ctx_get_products_async(self, a, (void*)0, out);
}

static int32_t store_ctx_get_consumable_balance_async(AmObj* self, void* store_id, void** out) {
    AmObj* res;
    (void)self;
    (void)store_id;
    if (!out) {
        return AM_E_POINTER;
    }
    res = am_alloc(g_store_consumable_res_vtbl);
    if (!res) {
        return AM_E_OUTOFMEMORY;
    }
    *out = make_async_with_result(res);
    return *out ? 0 : AM_E_OUTOFMEMORY;
}

static int32_t store_ctx_get_id_async(AmObj* self, void* a, void* b, void** out) {
    (void)self;
    (void)a;
    (void)b;
    if (!out) {
        return AM_E_POINTER;
    }
    *out = make_async_with_result((AmObj*)0);
    return *out ? 0 : AM_E_OUTOFMEMORY;
}

static const void* const g_store_context_vtbl[20] = {
    (const void*)am_qi,
    (const void*)am_add_ref,
    (const void*)am_release,
    (const void*)am_get_iids,
    (const void*)am_get_runtime_class_name,
    (const void*)am_get_trust_level,
    (const void*)store_out_null_ptr,                     /* get_User */
    (const void*)am_add_event_token,                     /* add_OfflineLicensesChanged */
    (const void*)am_remove_event_token,                  /* remove_OfflineLicensesChanged */
    (const void*)store_ctx_get_id_async,                 /* GetCustomerPurchaseIdAsync */
    (const void*)store_ctx_get_id_async,                 /* GetCustomerCollectionsIdAsync */
    (const void*)store_ctx_get_app_license_async,        /* GetAppLicenseAsync */
    (const void*)store_ctx_get_product_for_app_async,    /* GetStoreProductForCurrentAppAsync */
    (const void*)store_ctx_get_products_async,           /* GetStoreProductsAsync */
    (const void*)store_ctx_get_assoc_products_async,     /* GetAssociatedStoreProductsAsync */
    (const void*)store_ctx_get_assoc_products_async,     /* GetAssociatedStoreProductsWithPagingAsync */
    (const void*)store_ctx_get_assoc_products_async,     /* GetUserCollectionAsync */
    (const void*)store_ctx_get_assoc_products_async,     /* GetUserCollectionWithPagingAsync */
    (const void*)store_ctx_get_consumable_balance_async, /* ReportConsumableFulfillmentAsync */
    (const void*)store_ctx_get_consumable_balance_async, /* GetConsumableBalanceRemainingAsync */
};

static int32_t store_statics_get_default(AmObj* self, void** out) {
    (void)self;
    if (!out) {
        return AM_E_POINTER;
    }
    *out = am_alloc(g_store_context_vtbl);
    return *out ? 0 : AM_E_OUTOFMEMORY;
}

static int32_t store_statics_get_for_user(AmObj* self, void* user, void** out) {
    (void)user;
    return store_statics_get_default(self, out);
}

static const void* const g_store_context_statics_vtbl[8] = {
    (const void*)am_qi,
    (const void*)am_add_ref,
    (const void*)am_release,
    (const void*)am_get_iids,
    (const void*)am_get_runtime_class_name,
    (const void*)am_get_trust_level,
    (const void*)store_statics_get_default,
    (const void*)store_statics_get_for_user,
};

/* ---- Windows.ApplicationModel.Store ---- */
static const void* const g_license_info_vtbl[12] = {
    (const void*)am_qi,
    (const void*)am_add_ref,
    (const void*)am_release,
    (const void*)am_get_iids,
    (const void*)am_get_runtime_class_name,
    (const void*)am_get_trust_level,
    (const void*)store_out_null_ptr,    /* get_ProductLicenses */
    (const void*)am_out_one_u8,         /* get_IsActive */
    (const void*)am_out_zero_u8,        /* get_IsTrial */
    (const void*)store_out_max_time,    /* get_ExpirationDate */
    (const void*)am_add_event_token,    /* add_LicenseChanged */
    (const void*)am_remove_event_token, /* remove_LicenseChanged */
};

static int32_t current_app_get_license_info(AmObj* self, void** out) {
    (void)self;
    if (!out) {
        return AM_E_POINTER;
    }
    *out = am_alloc(g_license_info_vtbl);
    return *out ? 0 : AM_E_OUTOFMEMORY;
}

static int32_t current_app_get_app_id(AmObj* self, AmGuid* out) {
    (void)self;
    if (!out) {
        return AM_E_POINTER;
    }
    am_zero(out, (uint64_t)sizeof(AmGuid));
    return 0;
}

static const void* const g_current_app_statics_vtbl[10] = {
    (const void*)am_qi,
    (const void*)am_add_ref,
    (const void*)am_release,
    (const void*)am_get_iids,
    (const void*)am_get_runtime_class_name,
    (const void*)am_get_trust_level,
    (const void*)current_app_get_license_info,
    (const void*)store_out_null_ptr,
    (const void*)current_app_get_app_id,
    (const void*)store_out_zero_i64,
};

/* ---- Windows.Gaming.UI ---- */
static const void* const g_gamebar_statics_vtbl[12] = {
    (const void*)am_qi,
    (const void*)am_add_ref,
    (const void*)am_release,
    (const void*)am_get_iids,
    (const void*)am_get_runtime_class_name,
    (const void*)am_get_trust_level,
    (const void*)am_add_event_token,
    (const void*)am_remove_event_token,
    (const void*)am_add_event_token,
    (const void*)am_remove_event_token,
    (const void*)am_out_zero_u8, /* get_Visible */
    (const void*)am_out_zero_u8, /* get_IsInputRedirected */
};

static int32_t overlay_get_pos(AmObj* self, uint32_t* out) {
    if (!self || !out) {
        return AM_E_POINTER;
    }
    *out = self->overlay_pos;
    return 0;
}

static int32_t overlay_put_pos(AmObj* self, uint32_t pos) {
    if (!self) {
        return AM_E_POINTER;
    }
    self->overlay_pos = pos;
    return 0;
}

static int32_t overlay_add_message(AmObj* self, void* sender, void* msg, uint32_t origin) {
    (void)self;
    (void)sender;
    (void)msg;
    (void)origin;
    return 0;
}

static const void* const g_gamechat_overlay_vtbl[9] = {
    (const void*)am_qi,
    (const void*)am_add_ref,
    (const void*)am_release,
    (const void*)am_get_iids,
    (const void*)am_get_runtime_class_name,
    (const void*)am_get_trust_level,
    (const void*)overlay_get_pos,
    (const void*)overlay_put_pos,
    (const void*)overlay_add_message,
};

static int32_t overlay_statics_get_default(AmObj* self, void** out) {
    (void)self;
    if (!out) {
        return AM_E_POINTER;
    }
    *out = am_alloc(g_gamechat_overlay_vtbl);
    return *out ? 0 : AM_E_OUTOFMEMORY;
}

static const void* const g_gamechat_overlay_statics_vtbl[7] = {
    (const void*)am_qi,
    (const void*)am_add_ref,
    (const void*)am_release,
    (const void*)am_get_iids,
    (const void*)am_get_runtime_class_name,
    (const void*)am_get_trust_level,
    (const void*)overlay_statics_get_default,
};

/* ---- Windows.Gaming.Preview.GamesEnumeration ---- */
static int32_t gamelist_find_all_async(AmObj* self, void** out) {
    AmObj* vv;
    (void)self;
    if (!out) {
        return AM_E_POINTER;
    }
    vv = am_alloc(g_vector_view_vtbl);
    if (!vv) {
        return AM_E_OUTOFMEMORY;
    }
    *out = make_async_with_result(vv);
    return *out ? 0 : AM_E_OUTOFMEMORY;
}

static const void* const g_gamelist_statics_vtbl[10] = {
    (const void*)am_qi,
    (const void*)am_add_ref,
    (const void*)am_release,
    (const void*)am_get_iids,
    (const void*)am_get_runtime_class_name,
    (const void*)am_get_trust_level,
    (const void*)gamelist_find_all_async,
    (const void*)gamelist_find_all_async,
    (const void*)gamelist_find_all_async,
    (const void*)gamelist_find_all_async,
};

/* ---- Generic IActivationFactory & IClassFactory ---- */
static int32_t am_generic_activate(AmObj* self, void** inst) {
    (void)self;
    if (!inst) {
        return AM_E_POINTER;
    }
    *inst = am_alloc(g_store_context_vtbl);
    return *inst ? 0 : AM_E_OUTOFMEMORY;
}

static const void* const g_generic_factory_vtbl[7] = {
    (const void*)am_qi,
    (const void*)am_add_ref,
    (const void*)am_release,
    (const void*)am_get_iids,
    (const void*)am_get_runtime_class_name,
    (const void*)am_get_trust_level,
    (const void*)am_generic_activate,
};

static int32_t am_cf_create_instance(AmObj* self, void* outer, const AmGuid* riid, void** out) {
    (void)self;
    (void)riid;
    if (!out) {
        return AM_E_POINTER;
    }
    *out = (void*)0;
    if (outer) {
        return AM_CLASS_E_NOAGGREGATION;
    }
    *out = am_alloc(g_generic_factory_vtbl);
    return *out ? 0 : AM_E_OUTOFMEMORY;
}

static const void* const g_cf_vtbl[5] = {
    (const void*)am_qi, (const void*)am_add_ref, (const void*)am_release, (const void*)am_cf_create_instance,
    (const void*)am_ok,
};

/* ---- Fallback XAudio2 COM object ---- */
static const void* const g_xaudio2_fallback_vtbl[28] = {
    (const void*)am_qi, (const void*)am_add_ref, (const void*)am_release, (const void*)am_ok, (const void*)am_ok,
    (const void*)am_ok, (const void*)am_ok,      (const void*)am_ok,      (const void*)am_ok, (const void*)am_ok,
    (const void*)am_ok, (const void*)am_ok,      (const void*)am_ok,      (const void*)am_ok, (const void*)am_ok,
    (const void*)am_ok, (const void*)am_ok,      (const void*)am_ok,      (const void*)am_ok, (const void*)am_ok,
    (const void*)am_ok, (const void*)am_ok,      (const void*)am_ok,      (const void*)am_ok, (const void*)am_ok,
    (const void*)am_ok, (const void*)am_ok,      (const void*)am_ok,
};

typedef const uint16_t* (*WinGetStrRawFn)(const void* hstr, uint32_t* len);
typedef int32_t (*WinCreateStrFn)(const uint16_t* src, uint32_t len, void** out);
static int32_t g_combase_init = 0;
static WinGetStrRawFn g_get_str_raw = (WinGetStrRawFn)0;
static WinCreateStrFn g_create_str = (WinCreateStrFn)0;

static void am_ensure_combase(void) {
    if (!__atomic_load_n(&g_combase_init, __ATOMIC_ACQUIRE)) {
        void* cb = LoadLibraryA("combase.dll");
        if (cb) {
            g_get_str_raw = (WinGetStrRawFn)(uintptr_t)GetProcAddress(cb, "WindowsGetStringRawBuffer");
            g_create_str = (WinCreateStrFn)(uintptr_t)GetProcAddress(cb, "WindowsCreateString");
        }
        __atomic_store_n(&g_combase_init, 1, __ATOMIC_RELEASE);
    }
}

static uint32_t am_strlen(const char* s) {
    uint32_t n = 0u;
    if (!s) {
        return 0u;
    }
    while (s[n] != '\0') {
        ++n;
    }
    return n;
}

static uint32_t am_wstrlen(const uint16_t* s) {
    uint32_t n = 0u;
    if (!s) {
        return 0u;
    }
    while (s[n] != 0u) {
        ++n;
    }
    return n;
}

static void am_strcpy(char* dst, uint32_t cap, const char* src) {
    uint32_t i = 0u;
    if (!dst || cap == 0u) {
        return;
    }
    if (src) {
        while (src[i] != '\0' && i + 1u < cap) {
            dst[i] = src[i];
            ++i;
        }
    }
    dst[i] = '\0';
}

static void am_ascii_to_wstr(uint16_t* dst, uint32_t cap, const char* src) {
    uint32_t i = 0u;
    if (!dst || cap == 0u) {
        return;
    }
    if (src) {
        while (src[i] != '\0' && i + 1u < cap) {
            dst[i] = (uint16_t)(unsigned char)src[i];
            ++i;
        }
    }
    dst[i] = 0u;
}

static void am_wstr_to_ascii(char* dst, uint32_t cap, const uint16_t* src) {
    uint32_t i = 0u;
    if (!dst || cap == 0u) {
        return;
    }
    if (src) {
        while (src[i] != 0u && i + 1u < cap) {
            uint16_t c = src[i];
            dst[i] = (c < 128u) ? (char)c : '?';
            ++i;
        }
    }
    dst[i] = '\0';
}

static int am_streq_ascii(const char* a, const char* b) {
    uint32_t i = 0u;
    if (!a || !b) {
        return 0;
    }
    while (a[i] != '\0' && b[i] != '\0') {
        unsigned char c1 = (unsigned char)a[i];
        unsigned char c2 = (unsigned char)b[i];
        if (c1 >= 'A' && c1 <= 'Z') {
            c1 = (unsigned char)(c1 + 32u);
        }
        if (c2 >= 'A' && c2 <= 'Z') {
            c2 = (unsigned char)(c2 + 32u);
        }
        if (c1 != c2) {
            return 0;
        }
        ++i;
    }
    return a[i] == b[i];
}

static void am_env_or_default(const char* name, const char* fallback, char* buf, uint32_t cap) {
    uint32_t n;
    if (!buf || cap == 0u) {
        return;
    }
    n = GetEnvironmentVariableA(name, buf, cap);
    if (n > 0u && n < cap) {
        buf[n] = '\0';
        return;
    }
    am_strcpy(buf, cap, fallback);
}

static void am_parse_version(const char* ver_str, AmPackageVersion* out) {
    uint16_t parts[4] = {1u, 0u, 0u, 0u};
    uint32_t p = 0u;
    uint32_t i = 0u;
    uint32_t cur = 0u;
    int has_digit = 0;
    if (!out) {
        return;
    }
    if (ver_str && ver_str[0] != '\0') {
        while (ver_str[i] != '\0' && p < 4u) {
            char c = ver_str[i];
            if (c >= '0' && c <= '9') {
                cur = cur * 10u + (uint32_t)(c - '0');
                has_digit = 1;
            } else if (c == '.') {
                parts[p++] = (uint16_t)(cur & 0xFFFFu);
                cur = 0u;
                has_digit = 0;
            } else {
                break;
            }
            ++i;
        }
        if (has_digit && p < 4u) {
            parts[p] = (uint16_t)(cur & 0xFFFFu);
        }
    }
    out->major = parts[0];
    out->minor = parts[1];
    out->build = parts[2];
    out->revision = parts[3];
}

static void am_format_u16(char* dst, uint32_t cap, uint32_t* pos, uint16_t val) {
    char tmp[8];
    uint32_t n = 0u;
    if (val == 0u) {
        tmp[n++] = '0';
    } else {
        while (val > 0u && n < 7u) {
            tmp[n++] = (char)('0' + (val % 10u));
            val = (uint16_t)(val / 10u);
        }
    }
    while (n > 0u && *pos + 1u < cap) {
        dst[(*pos)++] = tmp[--n];
    }
    if (*pos < cap) {
        dst[*pos] = '\0';
    }
}

static void am_format_version(const AmPackageVersion* v, char* buf, uint32_t cap) {
    uint32_t pos = 0u;
    if (!buf || cap == 0u) {
        return;
    }
    buf[0] = '\0';
    am_format_u16(buf, cap, &pos, v->major);
    if (pos + 1u < cap) {
        buf[pos++] = '.';
    }
    am_format_u16(buf, cap, &pos, v->minor);
    if (pos + 1u < cap) {
        buf[pos++] = '.';
    }
    am_format_u16(buf, cap, &pos, v->build);
    if (pos + 1u < cap) {
        buf[pos++] = '.';
    }
    am_format_u16(buf, cap, &pos, v->revision);
}

static void am_load_identity(char* name, uint32_t name_cap, char* pub_id, uint32_t pub_cap, char* ver, uint32_t ver_cap,
                             char* family, uint32_t fam_cap, char* full, uint32_t full_cap, char* path,
                             uint32_t path_cap) {
    char raw_ver[64];
    char raw_fam[128];
    char raw_full[256];
    uint32_t pos;
    uint32_t i;

    am_env_or_default("KRAIT_PACKAGE_NAME", "SampleTitle", name, name_cap);
    am_env_or_default("KRAIT_PACKAGE_PUBLISHER_ID", "8wekyb3d8bbwe", pub_id, pub_cap);
    am_env_or_default("KRAIT_PACKAGE_VERSION", "1.0.0.0", raw_ver, (uint32_t)sizeof(raw_ver));
    am_strcpy(ver, ver_cap, raw_ver);
    am_env_or_default("KRAIT_PACKAGE_PATH", "C:\\Game", path, path_cap);

    {
        uint32_t n = GetEnvironmentVariableA("KRAIT_PACKAGE_FAMILY_NAME", raw_fam, (uint32_t)sizeof(raw_fam));
        if (n > 0u && n < (uint32_t)sizeof(raw_fam)) {
            raw_fam[n] = '\0';
            am_strcpy(family, fam_cap, raw_fam);
        } else {
            pos = 0u;
            for (i = 0u; name[i] != '\0' && pos + 1u < fam_cap; ++i) {
                family[pos++] = name[i];
            }
            if (pos + 1u < fam_cap) {
                family[pos++] = '_';
            }
            for (i = 0u; pub_id[i] != '\0' && pos + 1u < fam_cap; ++i) {
                family[pos++] = pub_id[i];
            }
            family[pos] = '\0';
        }
    }
    {
        uint32_t n = GetEnvironmentVariableA("KRAIT_PACKAGE_FULL_NAME", raw_full, (uint32_t)sizeof(raw_full));
        if (n > 0u && n < (uint32_t)sizeof(raw_full)) {
            raw_full[n] = '\0';
            am_strcpy(full, full_cap, raw_full);
        } else {
            const char* mid = "_x64__";
            pos = 0u;
            for (i = 0u; name[i] != '\0' && pos + 1u < full_cap; ++i) {
                full[pos++] = name[i];
            }
            if (pos + 1u < full_cap) {
                full[pos++] = '_';
            }
            for (i = 0u; ver[i] != '\0' && pos + 1u < full_cap; ++i) {
                full[pos++] = ver[i];
            }
            for (i = 0u; mid[i] != '\0' && pos + 1u < full_cap; ++i) {
                full[pos++] = mid[i];
            }
            for (i = 0u; pub_id[i] != '\0' && pos + 1u < full_cap; ++i) {
                full[pos++] = pub_id[i];
            }
            full[pos] = '\0';
        }
    }
}

static int32_t am_write_wstr_out(const char* src, uint32_t* length, uint16_t* buf) {
    uint32_t needed;
    if (!length) {
        return AM_ERROR_INVALID_PARAMETER;
    }
    needed = am_strlen(src) + 1u;
    if (!buf || *length < needed) {
        *length = needed;
        return AM_ERROR_INSUFFICIENT_BUFFER;
    }
    am_ascii_to_wstr(buf, needed, src);
    *length = needed;
    return AM_ERROR_SUCCESS;
}

static uint64_t am_align8(uint64_t v) {
    return (v + 7u) & ~7u;
}

static int32_t am_create_hstring_ascii(const char* s, void** out) {
    uint16_t wbuf[260];
    uint32_t len;
    if (!out) {
        return AM_E_POINTER;
    }
    *out = (void*)0;
    if (!s || s[0] == '\0') {
        return 0;
    }
    am_ensure_combase();
    if (!g_create_str) {
        return 0;
    }
    am_ascii_to_wstr(wbuf, 260u, s);
    len = am_wstrlen(wbuf);
    return g_create_str(wbuf, len, out);
}

static const uint16_t* am_hstring_raw(const void* hstr) {
    if (!hstr) {
        return (const uint16_t*)0;
    }
    am_ensure_combase();
    if (g_get_str_raw) {
        uint32_t len = 0u;
        return g_get_str_raw(hstr, &len);
    }
#ifdef KRAIT_APPMODEL_HOST_TEST
    return (const uint16_t*)hstr;
#else
    return (const uint16_t*)0;
#endif
}

static const void* const g_pkg_id_vtbl[14];
static const void* const g_storage_folder_vtbl[26];
static const void* const g_pkg_vtbl[11];
static const void* const g_pkg_statics_vtbl[7];
static const void* const g_design_mode_statics_vtbl[7];
static const void* const g_core_app_statics_vtbl[10];
static const void* const g_app_data_vtbl[14];
static const void* const g_app_data_statics_vtbl[8];
static const void* const g_known_folders_statics_vtbl[12];
static const void* const g_file_io_statics_vtbl[10];
static const void* const g_str_vector_view_vtbl[10];
static const void* const g_glob_prefs_statics_vtbl[10];
static const void* const g_user_info_statics_vtbl[10];
static const void* const g_web_token_resp_vtbl[9];
static const void* const g_web_token_vv_vtbl[10];
static const void* const g_web_token_result_vtbl[9];
static const void* const g_web_auth_statics_vtbl[11];
static const void* const g_app_view_vtbl[14];
static const void* const g_app_view_statics_vtbl[7];
static const void* const g_ui_settings_vtbl[10];
static const void* const g_accessibility_vtbl[8];
static const void* const g_conn_profile_vtbl[9];
static const void* const g_net_info_statics_vtbl[10];

/* ---- Windows.ApplicationModel ---- */
static int32_t pkg_id_get_name(AmObj* self, void** out) {
    char name[128], pub[32], ver[32], fam[160], full[256], path[260];
    (void)self;
    am_load_identity(name, 128u, pub, 32u, ver, 32u, fam, 160u, full, 256u, path, 260u);
    return am_create_hstring_ascii(name, out);
}

static int32_t pkg_id_get_version(AmObj* self, AmPackageVersion* out) {
    char name[128], pub[32], ver[32], fam[160], full[256], path[260];
    (void)self;
    if (!out) {
        return AM_E_POINTER;
    }
    am_load_identity(name, 128u, pub, 32u, ver, 32u, fam, 160u, full, 256u, path, 260u);
    am_parse_version(ver, out);
    return 0;
}

static int32_t pkg_id_get_arch(AmObj* self, uint32_t* out) {
    (void)self;
    if (!out) {
        return AM_E_POINTER;
    }
    *out = AM_PROCESSOR_ARCH_AMD64;
    return 0;
}

static int32_t pkg_id_get_resource_id(AmObj* self, void** out) {
    (void)self;
    return am_create_hstring_ascii("", out);
}

static int32_t pkg_id_get_publisher(AmObj* self, void** out) {
    char pub_dn[128];
    (void)self;
    am_env_or_default("KRAIT_PACKAGE_PUBLISHER", "CN=SamplePublisher", pub_dn, (uint32_t)sizeof(pub_dn));
    return am_create_hstring_ascii(pub_dn, out);
}

static int32_t pkg_id_get_publisher_id(AmObj* self, void** out) {
    char name[128], pub[32], ver[32], fam[160], full[256], path[260];
    (void)self;
    am_load_identity(name, 128u, pub, 32u, ver, 32u, fam, 160u, full, 256u, path, 260u);
    return am_create_hstring_ascii(pub, out);
}

static int32_t pkg_id_get_full_name(AmObj* self, void** out) {
    char name[128], pub[32], ver[32], fam[160], full[256], path[260];
    (void)self;
    am_load_identity(name, 128u, pub, 32u, ver, 32u, fam, 160u, full, 256u, path, 260u);
    return am_create_hstring_ascii(full, out);
}

static int32_t pkg_id_get_family_name(AmObj* self, void** out) {
    char name[128], pub[32], ver[32], fam[160], full[256], path[260];
    (void)self;
    am_load_identity(name, 128u, pub, 32u, ver, 32u, fam, 160u, full, 256u, path, 260u);
    return am_create_hstring_ascii(fam, out);
}

static const void* const g_pkg_id_vtbl[14] = {
    (const void*)am_qi,
    (const void*)am_add_ref,
    (const void*)am_release,
    (const void*)am_get_iids,
    (const void*)am_get_runtime_class_name,
    (const void*)am_get_trust_level,
    (const void*)pkg_id_get_name,
    (const void*)pkg_id_get_version,
    (const void*)pkg_id_get_arch,
    (const void*)pkg_id_get_resource_id,
    (const void*)pkg_id_get_publisher,
    (const void*)pkg_id_get_publisher_id,
    (const void*)pkg_id_get_full_name,
    (const void*)pkg_id_get_family_name,
};

static int32_t sf_get_name(AmObj* self, void** out) {
    const char* name = "LocalState";
    if (!self) {
        return AM_E_POINTER;
    }
    switch (self->item_kind) {
    case 0u:
        name = "Game";
        break;
    case 1u:
        name = "LocalState";
        break;
    case 2u:
        name = "RoamingState";
        break;
    case 3u:
        name = "TempState";
        break;
    case 4u:
        name = "LocalCache";
        break;
    default:
        name = "Folder";
        break;
    }
    return am_create_hstring_ascii(name, out);
}

static int32_t sf_get_path(AmObj* self, void** out) {
    char buf[260];
    if (!self) {
        return AM_E_POINTER;
    }
    switch (self->item_kind) {
    case 0u:
        am_env_or_default("KRAIT_PACKAGE_PATH", "C:\\Game", buf, (uint32_t)sizeof(buf));
        break;
    case 1u:
        am_env_or_default("KRAIT_SAVE_DIR", "C:\\ProgramData\\Krait\\Packages\\LocalState", buf, (uint32_t)sizeof(buf));
        break;
    case 2u:
        am_strcpy(buf, (uint32_t)sizeof(buf), "C:\\ProgramData\\Krait\\Packages\\RoamingState");
        break;
    case 3u:
        am_env_or_default("KRAIT_TEMP_DIR", "C:\\ProgramData\\Krait\\Temp", buf, (uint32_t)sizeof(buf));
        break;
    case 4u:
        am_strcpy(buf, (uint32_t)sizeof(buf), "C:\\ProgramData\\Krait\\Packages\\LocalCache");
        break;
    default:
        am_strcpy(buf, (uint32_t)sizeof(buf), "C:\\ProgramData\\Krait\\Documents");
        break;
    }
    return am_create_hstring_ascii(buf, out);
}

static int32_t sf_get_attrs(AmObj* self, uint32_t* out) {
    (void)self;
    if (!out) {
        return AM_E_POINTER;
    }
    *out = 0x10u; /* FILE_ATTRIBUTE_DIRECTORY */
    return 0;
}

static int32_t sf_is_of_type(AmObj* self, uint32_t item_type, uint8_t* out) {
    (void)self;
    if (!out) {
        return AM_E_POINTER;
    }
    *out = (item_type == 2u) ? 1u : 0u; /* StorageItemTypes::Folder */
    return 0;
}

static int32_t sf_async_empty_vv(AmObj* self, void** out) {
    AmObj* vv;
    (void)self;
    if (!out) {
        return AM_E_POINTER;
    }
    vv = am_alloc(g_vector_view_vtbl);
    if (!vv) {
        return AM_E_OUTOFMEMORY;
    }
    *out = make_async_with_result(vv);
    return *out ? 0 : AM_E_OUTOFMEMORY;
}

static int32_t sf_async_null(AmObj* self, void** out) {
    (void)self;
    if (!out) {
        return AM_E_POINTER;
    }
    *out = make_async_with_result((AmObj*)0);
    return *out ? 0 : AM_E_OUTOFMEMORY;
}

static int32_t sf_async_self_folder(AmObj* self, void* name, void** out) {
    AmObj* f;
    (void)name;
    if (!out) {
        return AM_E_POINTER;
    }
    f = am_alloc(g_storage_folder_vtbl);
    if (!f) {
        return AM_E_OUTOFMEMORY;
    }
    f->item_kind = self ? self->item_kind : 1u;
    *out = make_async_with_result(f);
    return *out ? 0 : AM_E_OUTOFMEMORY;
}

static int32_t sf_async_folder_opts(AmObj* self, void* name, uint32_t opts, void** out) {
    (void)opts;
    return sf_async_self_folder(self, name, out);
}

static int32_t sf_async_null_1(AmObj* self, void* a, void** out) {
    (void)a;
    return sf_async_null(self, out);
}

static int32_t sf_async_null_2(AmObj* self, void* a, uint32_t b, void** out) {
    (void)a;
    (void)b;
    return sf_async_null(self, out);
}

static const void* const g_storage_folder_vtbl[26] = {
    (const void*)am_qi,
    (const void*)am_add_ref,
    (const void*)am_release,
    (const void*)am_get_iids,
    (const void*)am_get_runtime_class_name,
    (const void*)am_get_trust_level,
    (const void*)sf_async_null_1,      /* RenameAsyncOverloadDefaultOptions */
    (const void*)sf_async_null_2,      /* RenameAsync */
    (const void*)sf_async_null,        /* DeleteAsyncOverloadDefaultOptions */
    (const void*)sf_async_null_1,      /* DeleteAsync */
    (const void*)sf_async_null,        /* GetBasicPropertiesAsync */
    (const void*)sf_get_name,          /* get_Name */
    (const void*)sf_get_path,          /* get_Path */
    (const void*)sf_get_attrs,         /* get_Attributes */
    (const void*)store_out_zero_i64,   /* get_DateCreated */
    (const void*)sf_is_of_type,        /* IsOfType */
    (const void*)sf_async_null_1,      /* CreateFileAsyncOverloadDefaultOptions */
    (const void*)sf_async_null_2,      /* CreateFileAsync */
    (const void*)sf_async_self_folder, /* CreateFolderAsyncOverloadDefaultOptions */
    (const void*)sf_async_folder_opts, /* CreateFolderAsync */
    (const void*)sf_async_null_1,      /* GetFileAsync */
    (const void*)sf_async_self_folder, /* GetFolderAsync */
    (const void*)sf_async_null_1,      /* GetItemAsync / TryGetItemAsync */
    (const void*)sf_async_empty_vv,    /* GetFilesAsync */
    (const void*)sf_async_empty_vv,    /* GetFoldersAsync */
    (const void*)sf_async_empty_vv,    /* GetItemsAsync */
};

static int32_t pkg_get_id(AmObj* self, void** out) {
    (void)self;
    if (!out) {
        return AM_E_POINTER;
    }
    *out = am_alloc(g_pkg_id_vtbl);
    return *out ? 0 : AM_E_OUTOFMEMORY;
}

static int32_t pkg_get_installed_loc(AmObj* self, void** out) {
    AmObj* f;
    (void)self;
    if (!out) {
        return AM_E_POINTER;
    }
    f = am_alloc(g_storage_folder_vtbl);
    if (!f) {
        return AM_E_OUTOFMEMORY;
    }
    f->item_kind = 0u;
    *out = f;
    return 0;
}

static int32_t pkg_get_dependencies(AmObj* self, void** out) {
    (void)self;
    if (!out) {
        return AM_E_POINTER;
    }
    *out = am_alloc(g_vector_view_vtbl);
    return *out ? 0 : AM_E_OUTOFMEMORY;
}

static int32_t pkg_get_display_name(AmObj* self, void** out) {
    char name[128], pub[32], ver[32], fam[160], full[256], path[260];
    (void)self;
    am_load_identity(name, 128u, pub, 32u, ver, 32u, fam, 160u, full, 256u, path, 260u);
    return am_create_hstring_ascii(name, out);
}

static const void* const g_pkg_vtbl[11] = {
    (const void*)am_qi,
    (const void*)am_add_ref,
    (const void*)am_release,
    (const void*)am_get_iids,
    (const void*)am_get_runtime_class_name,
    (const void*)am_get_trust_level,
    (const void*)pkg_get_id,
    (const void*)pkg_get_installed_loc,
    (const void*)am_out_zero_u8,
    (const void*)pkg_get_dependencies,
    (const void*)pkg_get_display_name,
};

static int32_t pkg_statics_get_current(AmObj* self, void** out) {
    (void)self;
    if (!out) {
        return AM_E_POINTER;
    }
    *out = am_alloc(g_pkg_vtbl);
    return *out ? 0 : AM_E_OUTOFMEMORY;
}

static const void* const g_pkg_statics_vtbl[7] = {
    (const void*)am_qi,
    (const void*)am_add_ref,
    (const void*)am_release,
    (const void*)am_get_iids,
    (const void*)am_get_runtime_class_name,
    (const void*)am_get_trust_level,
    (const void*)pkg_statics_get_current,
};

static const void* const g_design_mode_statics_vtbl[7] = {
    (const void*)am_qi,
    (const void*)am_add_ref,
    (const void*)am_release,
    (const void*)am_get_iids,
    (const void*)am_get_runtime_class_name,
    (const void*)am_get_trust_level,
    (const void*)am_out_zero_u8, /* get_DesignModeEnabled */
};

static int32_t core_app_get_id(AmObj* self, void** out) {
    char name[128], pub[32], ver[32], fam[160], full[256], path[260];
    (void)self;
    am_load_identity(name, 128u, pub, 32u, ver, 32u, fam, 160u, full, 256u, path, 260u);
    return am_create_hstring_ascii(full, out);
}

static const void* const g_core_app_statics_vtbl[10] = {
    (const void*)am_qi,
    (const void*)am_add_ref,
    (const void*)am_release,
    (const void*)am_get_iids,
    (const void*)am_get_runtime_class_name,
    (const void*)am_get_trust_level,
    (const void*)core_app_get_id,
    (const void*)am_add_event_token,
    (const void*)am_remove_event_token,
    (const void*)am_ok,
};

/* ---- Windows.Storage ---- */
static int32_t app_data_make_folder(uint32_t kind, void** out) {
    AmObj* f;
    if (!out) {
        return AM_E_POINTER;
    }
    f = am_alloc(g_storage_folder_vtbl);
    if (!f) {
        return AM_E_OUTOFMEMORY;
    }
    f->item_kind = kind;
    *out = f;
    return 0;
}

static int32_t app_data_local_folder(AmObj* self, void** out) {
    (void)self;
    return app_data_make_folder(1u, out);
}

static int32_t app_data_roaming_folder(AmObj* self, void** out) {
    (void)self;
    return app_data_make_folder(2u, out);
}

static int32_t app_data_temp_folder(AmObj* self, void** out) {
    (void)self;
    return app_data_make_folder(3u, out);
}

static int32_t app_data_local_cache_folder(AmObj* self, void** out) {
    (void)self;
    return app_data_make_folder(4u, out);
}

static const void* const g_app_data_vtbl[14] = {
    (const void*)am_qi,
    (const void*)am_add_ref,
    (const void*)am_release,
    (const void*)am_get_iids,
    (const void*)am_get_runtime_class_name,
    (const void*)am_get_trust_level,
    (const void*)am_out_zero_u32,             /* get_Version */
    (const void*)store_out_null_ptr,          /* get_LocalSettings */
    (const void*)store_out_null_ptr,          /* get_RoamingSettings */
    (const void*)app_data_local_folder,       /* get_LocalFolder */
    (const void*)app_data_roaming_folder,     /* get_RoamingFolder */
    (const void*)app_data_temp_folder,        /* get_TemporaryFolder */
    (const void*)app_data_local_cache_folder, /* get_LocalCacheFolder */
    (const void*)sf_async_null,               /* ClearAsync */
};

static int32_t app_data_statics_get_current(AmObj* self, void** out) {
    (void)self;
    if (!out) {
        return AM_E_POINTER;
    }
    *out = am_alloc(g_app_data_vtbl);
    return *out ? 0 : AM_E_OUTOFMEMORY;
}

static const void* const g_app_data_statics_vtbl[8] = {
    (const void*)am_qi,
    (const void*)am_add_ref,
    (const void*)am_release,
    (const void*)am_get_iids,
    (const void*)am_get_runtime_class_name,
    (const void*)am_get_trust_level,
    (const void*)app_data_statics_get_current,
    (const void*)app_data_statics_get_current,
};

static int32_t known_folders_get_folder(AmObj* self, void** out) {
    (void)self;
    return app_data_make_folder(5u, out);
}

static const void* const g_known_folders_statics_vtbl[12] = {
    (const void*)am_qi,
    (const void*)am_add_ref,
    (const void*)am_release,
    (const void*)am_get_iids,
    (const void*)am_get_runtime_class_name,
    (const void*)am_get_trust_level,
    (const void*)known_folders_get_folder,
    (const void*)known_folders_get_folder,
    (const void*)known_folders_get_folder,
    (const void*)known_folders_get_folder,
    (const void*)known_folders_get_folder,
    (const void*)known_folders_get_folder,
};

static const void* const g_file_io_statics_vtbl[10] = {
    (const void*)am_qi,
    (const void*)am_add_ref,
    (const void*)am_release,
    (const void*)am_get_iids,
    (const void*)am_get_runtime_class_name,
    (const void*)am_get_trust_level,
    (const void*)sf_async_null_1,
    (const void*)sf_async_null_2,
    (const void*)sf_async_null_1,
    (const void*)sf_async_null_2,
};

/* ---- Windows.System.UserProfile ---- */
static int32_t str_vv_get_at(AmObj* self, uint32_t idx, void** out) {
    (void)self;
    if (!out) {
        return AM_E_POINTER;
    }
    if (idx != 0u) {
        *out = (void*)0;
        return AM_E_BOUNDS;
    }
    return am_create_hstring_ascii("en-US", out);
}

static int32_t str_vv_size(AmObj* self, uint32_t* out) {
    (void)self;
    if (!out) {
        return AM_E_POINTER;
    }
    *out = 1u;
    return 0;
}

static const void* const g_str_vector_view_vtbl[10] = {
    (const void*)am_qi,
    (const void*)am_add_ref,
    (const void*)am_release,
    (const void*)am_get_iids,
    (const void*)am_get_runtime_class_name,
    (const void*)am_get_trust_level,
    (const void*)str_vv_get_at,
    (const void*)str_vv_size,
    (const void*)vv_index_of,
    (const void*)am_out_zero_u32,
};

static int32_t glob_prefs_get_languages(AmObj* self, void** out) {
    (void)self;
    if (!out) {
        return AM_E_POINTER;
    }
    *out = am_alloc(g_str_vector_view_vtbl);
    return *out ? 0 : AM_E_OUTOFMEMORY;
}

static int32_t glob_prefs_get_region(AmObj* self, void** out) {
    (void)self;
    return am_create_hstring_ascii("US", out);
}

static const void* const g_glob_prefs_statics_vtbl[10] = {
    (const void*)am_qi,
    (const void*)am_add_ref,
    (const void*)am_release,
    (const void*)am_get_iids,
    (const void*)am_get_runtime_class_name,
    (const void*)am_get_trust_level,
    (const void*)store_out_null_ptr,
    (const void*)store_out_null_ptr,
    (const void*)glob_prefs_get_languages,
    (const void*)glob_prefs_get_region,
};

static int32_t user_info_get_display_name(AmObj* self, void** out) {
    char gt[128];
    (void)self;
    am_env_or_default("KRAIT_GAMERTAG", "KraitPlayer", gt, (uint32_t)sizeof(gt));
    return am_create_hstring_ascii(gt, out);
}

static const void* const g_user_info_statics_vtbl[10] = {
    (const void*)am_qi,
    (const void*)am_add_ref,
    (const void*)am_release,
    (const void*)am_get_iids,
    (const void*)am_get_runtime_class_name,
    (const void*)am_get_trust_level,
    (const void*)am_out_one_u8,
    (const void*)am_out_one_u8,
    (const void*)user_info_get_display_name,
    (const void*)sf_async_null,
};

/* ---- Windows.Security.Authentication.Web.Core ---- */
static int32_t web_token_resp_get_token(AmObj* self, void** out) {
    char tok[512];
    (void)self;
    am_env_or_default("KRAIT_XSTS_TOKEN", "offline-token", tok, (uint32_t)sizeof(tok));
    return am_create_hstring_ascii(tok, out);
}

static const void* const g_web_token_resp_vtbl[9] = {
    (const void*)am_qi,
    (const void*)am_add_ref,
    (const void*)am_release,
    (const void*)am_get_iids,
    (const void*)am_get_runtime_class_name,
    (const void*)am_get_trust_level,
    (const void*)web_token_resp_get_token,
    (const void*)store_out_null_ptr,
    (const void*)store_out_null_ptr,
};

static int32_t web_token_vv_get_at(AmObj* self, uint32_t idx, void** out) {
    (void)self;
    if (!out) {
        return AM_E_POINTER;
    }
    if (idx != 0u) {
        *out = (void*)0;
        return AM_E_BOUNDS;
    }
    *out = am_alloc(g_web_token_resp_vtbl);
    return *out ? 0 : AM_E_OUTOFMEMORY;
}

static const void* const g_web_token_vv_vtbl[10] = {
    (const void*)am_qi,
    (const void*)am_add_ref,
    (const void*)am_release,
    (const void*)am_get_iids,
    (const void*)am_get_runtime_class_name,
    (const void*)am_get_trust_level,
    (const void*)web_token_vv_get_at,
    (const void*)str_vv_size,
    (const void*)vv_index_of,
    (const void*)am_out_zero_u32,
};

static int32_t web_token_result_get_data(AmObj* self, void** out) {
    (void)self;
    if (!out) {
        return AM_E_POINTER;
    }
    *out = am_alloc(g_web_token_vv_vtbl);
    return *out ? 0 : AM_E_OUTOFMEMORY;
}

static const void* const g_web_token_result_vtbl[9] = {
    (const void*)am_qi,
    (const void*)am_add_ref,
    (const void*)am_release,
    (const void*)am_get_iids,
    (const void*)am_get_runtime_class_name,
    (const void*)am_get_trust_level,
    (const void*)web_token_result_get_data,
    (const void*)am_out_zero_u32, /* ResponseStatus::Success */
    (const void*)store_out_null_ptr,
};

static int32_t web_auth_request_token_async(AmObj* self, void* req, void** out) {
    AmObj* res;
    (void)self;
    (void)req;
    if (!out) {
        return AM_E_POINTER;
    }
    res = am_alloc(g_web_token_result_vtbl);
    if (!res) {
        return AM_E_OUTOFMEMORY;
    }
    *out = make_async_with_result(res);
    return *out ? 0 : AM_E_OUTOFMEMORY;
}

static int32_t web_auth_find_provider_async(AmObj* self, void* id, void** out) {
    (void)self;
    (void)id;
    if (!out) {
        return AM_E_POINTER;
    }
    *out = make_async_with_result(am_alloc(g_generic_factory_vtbl));
    return *out ? 0 : AM_E_OUTOFMEMORY;
}

static const void* const g_web_auth_statics_vtbl[11] = {
    (const void*)am_qi,
    (const void*)am_add_ref,
    (const void*)am_release,
    (const void*)am_get_iids,
    (const void*)am_get_runtime_class_name,
    (const void*)am_get_trust_level,
    (const void*)web_auth_request_token_async, /* RequestTokenAsync */
    (const void*)web_auth_request_token_async, /* RequestTokenWithWebAccountAsync */
    (const void*)web_auth_request_token_async, /* GetTokenSilentlyAsync */
    (const void*)web_auth_request_token_async, /* GetTokenSilentlyWithWebAccountAsync */
    (const void*)web_auth_find_provider_async, /* FindAccountProviderAsync */
};

/* ---- Windows.UI.ViewManagement ---- */
static int32_t app_view_get_fullscreen(AmObj* self, uint8_t* out) {
    if (!self || !out) {
        return AM_E_POINTER;
    }
    *out = self->fullscreen ? 1u : 0u;
    return 0;
}

static int32_t app_view_try_enter_fullscreen(AmObj* self, uint8_t* out) {
    if (!self || !out) {
        return AM_E_POINTER;
    }
    self->fullscreen = 1u;
    *out = 1u;
    return 0;
}

static int32_t app_view_exit_fullscreen(AmObj* self) {
    if (!self) {
        return AM_E_POINTER;
    }
    self->fullscreen = 0u;
    return 0;
}

static int32_t app_view_get_title(AmObj* self, void** out) {
    char name[128], pub[32], ver[32], fam[160], full[256], path[260];
    (void)self;
    am_load_identity(name, 128u, pub, 32u, ver, 32u, fam, 160u, full, 256u, path, 260u);
    return am_create_hstring_ascii(name, out);
}

static int32_t app_view_get_visible_bounds(AmObj* self, AmRect* out) {
    (void)self;
    if (!out) {
        return AM_E_POINTER;
    }
    out->x = 0.0f;
    out->y = 0.0f;
    out->width = 1920.0f;
    out->height = 1080.0f;
    return 0;
}

static const void* const g_app_view_vtbl[14] = {
    (const void*)am_qi,
    (const void*)am_add_ref,
    (const void*)am_release,
    (const void*)am_get_iids,
    (const void*)am_get_runtime_class_name,
    (const void*)am_get_trust_level,
    (const void*)app_view_get_fullscreen,
    (const void*)app_view_try_enter_fullscreen,
    (const void*)app_view_exit_fullscreen,
    (const void*)app_view_get_title,
    (const void*)am_ok,
    (const void*)app_view_get_visible_bounds,
    (const void*)am_add_event_token,
    (const void*)am_remove_event_token,
};

static int32_t app_view_statics_get_current(AmObj* self, void** out) {
    (void)self;
    if (!out) {
        return AM_E_POINTER;
    }
    *out = am_alloc(g_app_view_vtbl);
    return *out ? 0 : AM_E_OUTOFMEMORY;
}

static const void* const g_app_view_statics_vtbl[7] = {
    (const void*)am_qi,
    (const void*)am_add_ref,
    (const void*)am_release,
    (const void*)am_get_iids,
    (const void*)am_get_runtime_class_name,
    (const void*)am_get_trust_level,
    (const void*)app_view_statics_get_current,
};

static int32_t ui_settings_get_color(AmObj* self, uint32_t color_type, AmColor* out) {
    (void)self;
    if (!out) {
        return AM_E_POINTER;
    }
    out->a = 255u;
    if (color_type == 0u) {
        /* Background */
        out->r = 16u;
        out->g = 16u;
        out->b = 16u;
    } else if (color_type == 1u) {
        /* Foreground */
        out->r = 255u;
        out->g = 255u;
        out->b = 255u;
    } else {
        /* Accent */
        out->r = 16u;
        out->g = 124u;
        out->b = 16u;
    }
    return 0;
}

static int32_t ui_settings_get_text_scale(AmObj* self, double* out) {
    (void)self;
    if (!out) {
        return AM_E_POINTER;
    }
    *out = 1.0;
    return 0;
}

static const void* const g_ui_settings_vtbl[10] = {
    (const void*)am_qi,
    (const void*)am_add_ref,
    (const void*)am_release,
    (const void*)am_get_iids,
    (const void*)am_get_runtime_class_name,
    (const void*)am_get_trust_level,
    (const void*)ui_settings_get_color,
    (const void*)ui_settings_get_text_scale,
    (const void*)am_out_one_u8, /* get_AnimationsEnabled */
    (const void*)am_add_event_token,
};

static const void* const g_accessibility_vtbl[8] = {
    (const void*)am_qi,
    (const void*)am_add_ref,
    (const void*)am_release,
    (const void*)am_get_iids,
    (const void*)am_get_runtime_class_name,
    (const void*)am_get_trust_level,
    (const void*)am_out_zero_u8, /* get_HighContrast */
    (const void*)store_out_null_ptr,
};

/* ---- Windows.Networking.Connectivity ---- */
static int32_t conn_profile_get_name(AmObj* self, void** out) {
    (void)self;
    return am_create_hstring_ascii("Ethernet", out);
}

static int32_t conn_profile_get_level(AmObj* self, uint32_t* out) {
    (void)self;
    if (!out) {
        return AM_E_POINTER;
    }
    *out = 3u; /* NetworkConnectivityLevel::InternetAccess */
    return 0;
}

static const void* const g_conn_profile_vtbl[9] = {
    (const void*)am_qi,
    (const void*)am_add_ref,
    (const void*)am_release,
    (const void*)am_get_iids,
    (const void*)am_get_runtime_class_name,
    (const void*)am_get_trust_level,
    (const void*)conn_profile_get_name,
    (const void*)conn_profile_get_level,
    (const void*)am_out_zero_u8,
};

static int32_t net_info_get_internet_profile(AmObj* self, void** out) {
    (void)self;
    if (!out) {
        return AM_E_POINTER;
    }
    *out = am_alloc(g_conn_profile_vtbl);
    return *out ? 0 : AM_E_OUTOFMEMORY;
}

static int32_t net_info_get_profiles(AmObj* self, void** out) {
    (void)self;
    if (!out) {
        return AM_E_POINTER;
    }
    *out = am_alloc(g_vector_view_vtbl);
    return *out ? 0 : AM_E_OUTOFMEMORY;
}

static const void* const g_net_info_statics_vtbl[10] = {
    (const void*)am_qi,
    (const void*)am_add_ref,
    (const void*)am_release,
    (const void*)am_get_iids,
    (const void*)am_get_runtime_class_name,
    (const void*)am_get_trust_level,
    (const void*)net_info_get_profiles,
    (const void*)net_info_get_internet_profile,
    (const void*)am_add_event_token,
    (const void*)am_remove_event_token,
};

#ifndef KRAIT_APPMODEL_HOST_TEST
int32_t DllMain(void* hinst, uint32_t reason, void* reserved) {
    (void)hinst;
    (void)reserved;
    if (reason == 1u) {
        OutputDebugStringA("[krait:appmodel_winrt] loaded freestanding PE32+ shim\n");
    }
    return 1;
}
#endif

int32_t DllGetActivationFactory(const void* class_id, void** out) {
    const uint16_t* raw;
    const void* const* vtbl = g_generic_factory_vtbl;
    if (!out) {
        return AM_E_POINTER;
    }
    *out = (void*)0;
    raw = am_hstring_raw(class_id);
    if (raw) {
        if (am_wstr_contains(raw, "StoreContext")) {
            vtbl = g_store_context_statics_vtbl;
        } else if (am_wstr_contains(raw, "CurrentApp")) {
            vtbl = g_current_app_statics_vtbl;
        } else if (am_wstr_contains(raw, "GameChatOverlay")) {
            vtbl = g_gamechat_overlay_statics_vtbl;
        } else if (am_wstr_contains(raw, "GameBar")) {
            vtbl = g_gamebar_statics_vtbl;
        } else if (am_wstr_contains(raw, "GameList")) {
            vtbl = g_gamelist_statics_vtbl;
        } else if (am_wstr_contains(raw, "ApplicationData")) {
            vtbl = g_app_data_statics_vtbl;
        } else if (am_wstr_contains(raw, "StorageFolder")) {
            vtbl = g_storage_folder_vtbl;
        } else if (am_wstr_contains(raw, "KnownFolders")) {
            vtbl = g_known_folders_statics_vtbl;
        } else if (am_wstr_contains(raw, "FileIO")) {
            vtbl = g_file_io_statics_vtbl;
        } else if (am_wstr_contains(raw, "GlobalizationPreferences")) {
            vtbl = g_glob_prefs_statics_vtbl;
        } else if (am_wstr_contains(raw, "UserInformation")) {
            vtbl = g_user_info_statics_vtbl;
        } else if (am_wstr_contains(raw, "WebAuthenticationCoreManager")) {
            vtbl = g_web_auth_statics_vtbl;
        } else if (am_wstr_contains(raw, "ApplicationView")) {
            vtbl = g_app_view_statics_vtbl;
        } else if (am_wstr_contains(raw, "UISettings")) {
            vtbl = g_ui_settings_vtbl;
        } else if (am_wstr_contains(raw, "AccessibilitySettings")) {
            vtbl = g_accessibility_vtbl;
        } else if (am_wstr_contains(raw, "NetworkInformation")) {
            vtbl = g_net_info_statics_vtbl;
        } else if (am_wstr_contains(raw, "CoreApplication")) {
            vtbl = g_core_app_statics_vtbl;
        } else if (am_wstr_contains(raw, "DesignMode")) {
            vtbl = g_design_mode_statics_vtbl;
        } else if (am_wstr_contains(raw, "Package")) {
            vtbl = g_pkg_statics_vtbl;
        }
    }
    *out = am_alloc(vtbl);
    return *out ? 0 : AM_E_OUTOFMEMORY;
}

/* ---- Win32 AppModel Package Identity APIs ---- */
int32_t GetCurrentPackageFullName(uint32_t* package_full_name_length, uint16_t* package_full_name) {
    char name[128], pub[32], ver[32], fam[160], full[256], path[260];
    am_load_identity(name, 128u, pub, 32u, ver, 32u, fam, 160u, full, 256u, path, 260u);
    return am_write_wstr_out(full, package_full_name_length, package_full_name);
}

int32_t GetPackageFullName(void* hprocess, uint32_t* package_full_name_length, uint16_t* package_full_name) {
    (void)hprocess;
    return GetCurrentPackageFullName(package_full_name_length, package_full_name);
}

int32_t GetCurrentPackageFamilyName(uint32_t* package_family_name_length, uint16_t* package_family_name) {
    char name[128], pub[32], ver[32], fam[160], full[256], path[260];
    am_load_identity(name, 128u, pub, 32u, ver, 32u, fam, 160u, full, 256u, path, 260u);
    return am_write_wstr_out(fam, package_family_name_length, package_family_name);
}

int32_t GetPackageFamilyName(void* hprocess, uint32_t* package_family_name_length, uint16_t* package_family_name) {
    (void)hprocess;
    return GetCurrentPackageFamilyName(package_family_name_length, package_family_name);
}

static int32_t am_write_package_id(const char* name, const char* pub_dn, const char* pub_id, const char* ver_str,
                                   uint32_t* buf_len, uint8_t* buf) {
    uint32_t name_bytes = (am_strlen(name) + 1u) * 2u;
    uint32_t pub_bytes = (am_strlen(pub_dn) + 1u) * 2u;
    uint32_t res_bytes = 2u;
    uint32_t pid_bytes = (am_strlen(pub_id) + 1u) * 2u;
    uint64_t hdr = am_align8((uint64_t)sizeof(AmPackageId));
    uint64_t total = hdr + name_bytes + pub_bytes + res_bytes + pid_bytes;
    AmPackageId* pid;
    uint8_t* cursor;

    if (!buf_len) {
        return AM_ERROR_INVALID_PARAMETER;
    }
    if (!buf || (uint64_t)(*buf_len) < total) {
        *buf_len = (uint32_t)total;
        return AM_ERROR_INSUFFICIENT_BUFFER;
    }
    am_zero(buf, total);
    pid = (AmPackageId*)buf;
    pid->processor_architecture = AM_PROCESSOR_ARCH_AMD64;
    am_parse_version(ver_str, &pid->version);
    cursor = buf + hdr;
    pid->name = (uint16_t*)cursor;
    am_ascii_to_wstr(pid->name, am_strlen(name) + 1u, name);
    cursor += name_bytes;
    pid->publisher = (uint16_t*)cursor;
    am_ascii_to_wstr(pid->publisher, am_strlen(pub_dn) + 1u, pub_dn);
    cursor += pub_bytes;
    pid->resource_id = (uint16_t*)cursor;
    pid->resource_id[0] = 0u;
    cursor += res_bytes;
    pid->publisher_id = (uint16_t*)cursor;
    am_ascii_to_wstr(pid->publisher_id, am_strlen(pub_id) + 1u, pub_id);
    *buf_len = (uint32_t)total;
    return AM_ERROR_SUCCESS;
}

int32_t GetCurrentPackageId(uint32_t* buffer_length, uint8_t* buffer) {
    char name[128], pub[32], pub_dn[128], ver[32], fam[160], full[256], path[260];
    am_load_identity(name, 128u, pub, 32u, ver, 32u, fam, 160u, full, 256u, path, 260u);
    am_env_or_default("KRAIT_PACKAGE_PUBLISHER", "CN=SamplePublisher", pub_dn, (uint32_t)sizeof(pub_dn));
    return am_write_package_id(name, pub_dn, pub, ver, buffer_length, buffer);
}

int32_t GetPackageId(void* hprocess, uint32_t* buffer_length, uint8_t* buffer) {
    (void)hprocess;
    return GetCurrentPackageId(buffer_length, buffer);
}

static int32_t am_write_package_info(uint32_t* buf_len, uint8_t* buf, uint32_t* count) {
    char name[128], pub[32], pub_dn[128], ver[32], fam[160], full[256], path[260];
    uint32_t path_bytes, full_bytes, fam_bytes, name_bytes, pub_bytes, res_bytes, pid_bytes;
    uint64_t hdr, total;
    AmPackageInfo* info;
    uint8_t* cursor;

    if (!buf_len) {
        return AM_ERROR_INVALID_PARAMETER;
    }
    am_load_identity(name, 128u, pub, 32u, ver, 32u, fam, 160u, full, 256u, path, 260u);
    am_env_or_default("KRAIT_PACKAGE_PUBLISHER", "CN=SamplePublisher", pub_dn, (uint32_t)sizeof(pub_dn));
    path_bytes = (am_strlen(path) + 1u) * 2u;
    full_bytes = (am_strlen(full) + 1u) * 2u;
    fam_bytes = (am_strlen(fam) + 1u) * 2u;
    name_bytes = (am_strlen(name) + 1u) * 2u;
    pub_bytes = (am_strlen(pub_dn) + 1u) * 2u;
    res_bytes = 2u;
    pid_bytes = (am_strlen(pub) + 1u) * 2u;
    hdr = am_align8((uint64_t)sizeof(AmPackageInfo));
    total = hdr + path_bytes + full_bytes + fam_bytes + name_bytes + pub_bytes + res_bytes + pid_bytes;

    if (!buf || (uint64_t)(*buf_len) < total) {
        *buf_len = (uint32_t)total;
        if (count) {
            *count = 1u;
        }
        return AM_ERROR_INSUFFICIENT_BUFFER;
    }
    am_zero(buf, total);
    info = (AmPackageInfo*)buf;
    info->package_id.processor_architecture = AM_PROCESSOR_ARCH_AMD64;
    am_parse_version(ver, &info->package_id.version);
    cursor = buf + hdr;
    info->path = (uint16_t*)cursor;
    am_ascii_to_wstr(info->path, am_strlen(path) + 1u, path);
    cursor += path_bytes;
    info->package_full_name = (uint16_t*)cursor;
    am_ascii_to_wstr(info->package_full_name, am_strlen(full) + 1u, full);
    cursor += full_bytes;
    info->package_family_name = (uint16_t*)cursor;
    am_ascii_to_wstr(info->package_family_name, am_strlen(fam) + 1u, fam);
    cursor += fam_bytes;
    info->package_id.name = (uint16_t*)cursor;
    am_ascii_to_wstr(info->package_id.name, am_strlen(name) + 1u, name);
    cursor += name_bytes;
    info->package_id.publisher = (uint16_t*)cursor;
    am_ascii_to_wstr(info->package_id.publisher, am_strlen(pub_dn) + 1u, pub_dn);
    cursor += pub_bytes;
    info->package_id.resource_id = (uint16_t*)cursor;
    info->package_id.resource_id[0] = 0u;
    cursor += res_bytes;
    info->package_id.publisher_id = (uint16_t*)cursor;
    am_ascii_to_wstr(info->package_id.publisher_id, am_strlen(pub) + 1u, pub);
    *buf_len = (uint32_t)total;
    if (count) {
        *count = 1u;
    }
    return AM_ERROR_SUCCESS;
}

int32_t GetCurrentPackageInfo(uint32_t flags, uint32_t* buffer_length, uint8_t* buffer, uint32_t* count) {
    (void)flags;
    return am_write_package_info(buffer_length, buffer, count);
}

int32_t GetCurrentPackageInfo2(uint32_t flags, uint32_t path_type, uint32_t* buffer_length, uint8_t* buffer,
                               uint32_t* count) {
    (void)flags;
    (void)path_type;
    return am_write_package_info(buffer_length, buffer, count);
}

int32_t GetCurrentPackagePath(uint32_t* path_length, uint16_t* path) {
    char buf[260];
    am_env_or_default("KRAIT_PACKAGE_PATH", "C:\\Game", buf, (uint32_t)sizeof(buf));
    return am_write_wstr_out(buf, path_length, path);
}

int32_t GetCurrentPackagePath2(uint32_t path_type, uint32_t* path_length, uint16_t* path) {
    (void)path_type;
    return GetCurrentPackagePath(path_length, path);
}

int32_t GetPackagePathByFullName(const uint16_t* package_full_name, uint32_t* path_length, uint16_t* path) {
    if (!package_full_name || package_full_name[0] == 0u || !path_length) {
        return AM_ERROR_INVALID_PARAMETER;
    }
    return GetCurrentPackagePath(path_length, path);
}

int32_t GetPackagePathByFullName2(const uint16_t* package_full_name, uint32_t path_type, uint32_t* path_length,
                                  uint16_t* path) {
    (void)path_type;
    return GetPackagePathByFullName(package_full_name, path_length, path);
}

int32_t OpenPackageInfoByFullName(const uint16_t* package_full_name, uint32_t reserved, void** package_info_ref) {
    AmPackageInfoRef* ref;
    (void)reserved;
    if (!package_full_name || package_full_name[0] == 0u || !package_info_ref) {
        return AM_ERROR_INVALID_PARAMETER;
    }
    *package_info_ref = (void*)0;
    ref = (AmPackageInfoRef*)HeapAlloc(GetProcessHeap(), 8u, (uint64_t)sizeof(AmPackageInfoRef));
    if (!ref) {
        return AM_E_OUTOFMEMORY;
    }
    ref->magic = AM_PKG_INFO_MAGIC;
    ref->flags = 0u;
    *package_info_ref = ref;
    return AM_ERROR_SUCCESS;
}

int32_t ClosePackageInfo(void* package_info_ref) {
    AmPackageInfoRef* ref = (AmPackageInfoRef*)package_info_ref;
    if (!ref || ref->magic != AM_PKG_INFO_MAGIC) {
        return AM_ERROR_INVALID_PARAMETER;
    }
    ref->magic = 0u;
    HeapFree(GetProcessHeap(), 0u, ref);
    return AM_ERROR_SUCCESS;
}

int32_t GetPackageInfo(void* package_info_ref, uint32_t flags, uint32_t* buffer_length, uint8_t* buffer,
                       uint32_t* count) {
    AmPackageInfoRef* ref = (AmPackageInfoRef*)package_info_ref;
    (void)flags;
    if (!ref || ref->magic != AM_PKG_INFO_MAGIC) {
        return AM_ERROR_INVALID_PARAMETER;
    }
    return am_write_package_info(buffer_length, buffer, count);
}

int32_t GetPackageInfo2(void* package_info_ref, uint32_t flags, uint32_t path_type, uint32_t* buffer_length,
                        uint8_t* buffer, uint32_t* count) {
    (void)path_type;
    return GetPackageInfo(package_info_ref, flags, buffer_length, buffer, count);
}

int32_t FindPackagesByPackageFamily(const uint16_t* package_family_name, uint32_t package_filters, uint32_t* count,
                                    uint16_t** package_full_names, uint32_t* buffer_length, uint16_t* buffer,
                                    uint32_t* package_properties) {
    char name[128], pub[32], ver[32], fam[160], full[256], path[260], query[160];
    uint32_t needed;
    (void)package_filters;
    if (!package_family_name || !count || !buffer_length) {
        return AM_ERROR_INVALID_PARAMETER;
    }
    am_load_identity(name, 128u, pub, 32u, ver, 32u, fam, 160u, full, 256u, path, 260u);
    am_wstr_to_ascii(query, (uint32_t)sizeof(query), package_family_name);
    if (!am_streq_ascii(query, fam)) {
        *count = 0u;
        *buffer_length = 0u;
        return AM_ERROR_SUCCESS;
    }
    needed = am_strlen(full) + 1u;
    if (!package_full_names || !buffer || *count < 1u || *buffer_length < needed) {
        *count = 1u;
        *buffer_length = needed;
        return AM_ERROR_INSUFFICIENT_BUFFER;
    }
    am_ascii_to_wstr(buffer, needed, full);
    package_full_names[0] = buffer;
    if (package_properties) {
        package_properties[0] = 0u;
    }
    *count = 1u;
    *buffer_length = needed;
    return AM_ERROR_SUCCESS;
}

int32_t PackageIdFromFullName(const uint16_t* package_full_name, uint32_t flags, uint32_t* buffer_length,
                              uint8_t* buffer) {
    char full[256], name[128], ver[64], pub_id[32], pub_dn[128];
    uint32_t i = 0u;
    uint32_t u1 = 0u, u2 = 0u, u3 = 0u;
    uint32_t len;
    (void)flags;
    if (!package_full_name || !buffer_length) {
        return AM_ERROR_INVALID_PARAMETER;
    }
    am_wstr_to_ascii(full, (uint32_t)sizeof(full), package_full_name);
    len = am_strlen(full);
    /* Format: <name>_<ver>_<arch>_<res>_<pub_id> */
    while (i < len && full[i] != '_') {
        ++i;
    }
    if (i == 0u || i >= len) {
        return AM_ERROR_INVALID_PARAMETER;
    }
    u1 = i;
    i++;
    while (i < len && full[i] != '_') {
        ++i;
    }
    if (i == u1 + 1u || i >= len) {
        return AM_ERROR_INVALID_PARAMETER;
    }
    u2 = i;
    i = len;
    while (i > u2 && full[i - 1u] != '_') {
        --i;
    }
    u3 = i;
    if (u3 <= u2 || len - u3 == 0u) {
        return AM_ERROR_INVALID_PARAMETER;
    }
    {
        uint32_t k;
        for (k = 0u; k < u1 && k + 1u < (uint32_t)sizeof(name); ++k) {
            name[k] = full[k];
        }
        name[k] = '\0';
        for (k = 0u; (u1 + 1u + k) < u2 && k + 1u < (uint32_t)sizeof(ver); ++k) {
            ver[k] = full[u1 + 1u + k];
        }
        ver[k] = '\0';
        for (k = 0u; (u3 + k) < len && k + 1u < (uint32_t)sizeof(pub_id); ++k) {
            pub_id[k] = full[u3 + k];
        }
        pub_id[k] = '\0';
    }
    am_env_or_default("KRAIT_PACKAGE_PUBLISHER", "CN=SamplePublisher", pub_dn, (uint32_t)sizeof(pub_dn));
    return am_write_package_id(name, pub_dn, pub_id, ver, buffer_length, buffer);
}

int32_t PackageFamilyNameFromFullName(const uint16_t* package_full_name, uint32_t* package_family_name_length,
                                      uint16_t* package_family_name) {
    char full[256], fam[160];
    uint32_t len, u1 = 0u, u3 = 0u, i = 0u, pos = 0u;
    if (!package_full_name || !package_family_name_length) {
        return AM_ERROR_INVALID_PARAMETER;
    }
    am_wstr_to_ascii(full, (uint32_t)sizeof(full), package_full_name);
    len = am_strlen(full);
    while (i < len && full[i] != '_') {
        ++i;
    }
    u1 = i;
    i = len;
    while (i > u1 && full[i - 1u] != '_') {
        --i;
    }
    u3 = i;
    if (u1 == 0u || u3 <= u1 || len - u3 == 0u) {
        return AM_ERROR_INVALID_PARAMETER;
    }
    for (i = 0u; i < u1 && pos + 1u < (uint32_t)sizeof(fam); ++i) {
        fam[pos++] = full[i];
    }
    if (pos + 1u < (uint32_t)sizeof(fam)) {
        fam[pos++] = '_';
    }
    for (i = u3; i < len && pos + 1u < (uint32_t)sizeof(fam); ++i) {
        fam[pos++] = full[i];
    }
    fam[pos] = '\0';
    return am_write_wstr_out(fam, package_family_name_length, package_family_name);
}

int32_t PackageFullNameFromId(const AmPackageId* package_id, uint32_t* package_full_name_length,
                              uint16_t* package_full_name) {
    char name[128], ver[32], pub_id[32], full[256];
    const char* mid = "_x64__";
    uint32_t pos = 0u, i;
    if (!package_id || !package_id->name || !package_id->publisher_id || !package_full_name_length) {
        return AM_ERROR_INVALID_PARAMETER;
    }
    am_wstr_to_ascii(name, (uint32_t)sizeof(name), package_id->name);
    am_wstr_to_ascii(pub_id, (uint32_t)sizeof(pub_id), package_id->publisher_id);
    am_format_version(&package_id->version, ver, (uint32_t)sizeof(ver));
    for (i = 0u; name[i] != '\0' && pos + 1u < (uint32_t)sizeof(full); ++i) {
        full[pos++] = name[i];
    }
    if (pos + 1u < (uint32_t)sizeof(full)) {
        full[pos++] = '_';
    }
    for (i = 0u; ver[i] != '\0' && pos + 1u < (uint32_t)sizeof(full); ++i) {
        full[pos++] = ver[i];
    }
    for (i = 0u; mid[i] != '\0' && pos + 1u < (uint32_t)sizeof(full); ++i) {
        full[pos++] = mid[i];
    }
    for (i = 0u; pub_id[i] != '\0' && pos + 1u < (uint32_t)sizeof(full); ++i) {
        full[pos++] = pub_id[i];
    }
    full[pos] = '\0';
    return am_write_wstr_out(full, package_full_name_length, package_full_name);
}

int32_t PackageFamilyNameFromId(const AmPackageId* package_id, uint32_t* package_family_name_length,
                                uint16_t* package_family_name) {
    char name[128], pub_id[32], fam[160];
    uint32_t pos = 0u, i;
    if (!package_id || !package_id->name || !package_id->publisher_id || !package_family_name_length) {
        return AM_ERROR_INVALID_PARAMETER;
    }
    am_wstr_to_ascii(name, (uint32_t)sizeof(name), package_id->name);
    am_wstr_to_ascii(pub_id, (uint32_t)sizeof(pub_id), package_id->publisher_id);
    for (i = 0u; name[i] != '\0' && pos + 1u < (uint32_t)sizeof(fam); ++i) {
        fam[pos++] = name[i];
    }
    if (pos + 1u < (uint32_t)sizeof(fam)) {
        fam[pos++] = '_';
    }
    for (i = 0u; pub_id[i] != '\0' && pos + 1u < (uint32_t)sizeof(fam); ++i) {
        fam[pos++] = pub_id[i];
    }
    fam[pos] = '\0';
    return am_write_wstr_out(fam, package_family_name_length, package_family_name);
}

int32_t GetCurrentApplicationUserModelId(uint32_t* aumid_length, uint16_t* aumid) {
    char name[128], pub[32], ver[32], fam[160], full[256], path[260], id[192];
    uint32_t pos = 0u, i;
    const char* app_suffix = "!Game";
    am_load_identity(name, 128u, pub, 32u, ver, 32u, fam, 160u, full, 256u, path, 260u);
    for (i = 0u; fam[i] != '\0' && pos + 1u < (uint32_t)sizeof(id); ++i) {
        id[pos++] = fam[i];
    }
    for (i = 0u; app_suffix[i] != '\0' && pos + 1u < (uint32_t)sizeof(id); ++i) {
        id[pos++] = app_suffix[i];
    }
    id[pos] = '\0';
    return am_write_wstr_out(id, aumid_length, aumid);
}

int32_t GetApplicationUserModelId(void* hprocess, uint32_t* aumid_length, uint16_t* aumid) {
    (void)hprocess;
    return GetCurrentApplicationUserModelId(aumid_length, aumid);
}

int32_t AppPolicyGetProcessTerminationMethod(void* process_token, int32_t* policy) {
    (void)process_token;
    if (!policy) {
        return AM_ERROR_INVALID_PARAMETER;
    }
    *policy = 0; /* AppPolicyProcessTerminationMethod_ExitProcess */
    return AM_ERROR_SUCCESS;
}

int32_t AppPolicyGetThreadInitializationType(void* process_token, int32_t* policy) {
    (void)process_token;
    if (!policy) {
        return AM_ERROR_INVALID_PARAMETER;
    }
    *policy = 0; /* AppPolicyThreadInitializationType_None */
    return AM_ERROR_SUCCESS;
}

int32_t AppPolicyGetWindowingModel(void* process_token, int32_t* policy) {
    (void)process_token;
    if (!policy) {
        return AM_ERROR_INVALID_PARAMETER;
    }
    *policy = 2; /* AppPolicyWindowingModel_ClassicDesktop */
    return AM_ERROR_SUCCESS;
}

int32_t AppPolicyGetShowDeveloperDiagnostic(void* process_token, int32_t* policy) {
    (void)process_token;
    if (!policy) {
        return AM_ERROR_INVALID_PARAMETER;
    }
    *policy = 0; /* AppPolicyShowDeveloperDiagnostic_None */
    return AM_ERROR_SUCCESS;
}

int32_t AppPolicyGetCreateFileAccess(void* process_token, int32_t* policy) {
    (void)process_token;
    if (!policy) {
        return AM_ERROR_INVALID_PARAMETER;
    }
    *policy = 0; /* AppPolicyCreateFileAccess_Full */
    return AM_ERROR_SUCCESS;
}

int32_t DllGetClassObject(const AmGuid* clsid, const AmGuid* riid, void** out) {
    (void)clsid;
    (void)riid;
    if (!out) {
        return AM_E_POINTER;
    }
    *out = am_alloc(g_cf_vtbl);
    return *out ? 0 : AM_E_OUTOFMEMORY;
}

int32_t DllCanUnloadNow(void) {
    return 1;
}

/* ---- Windows App SDK Bootstrap ---- */
int32_t MddBootstrapInitialize(uint32_t major_minor_version, const uint16_t* version_tag, uint64_t min_version) {
    (void)major_minor_version;
    (void)version_tag;
    (void)min_version;
    return 0;
}

int32_t MddBootstrapInitialize2(uint32_t major_minor_version, const uint16_t* version_tag, uint64_t min_version,
                                uint32_t options) {
    (void)major_minor_version;
    (void)version_tag;
    (void)min_version;
    (void)options;
    return 0;
}

void MddBootstrapShutdown(void) {}

/* ---- Gaming Device Information, Expanded Resources & GameMode ---- */
int32_t GetGamingDeviceModelInformation(void* info) {
    volatile uint32_t* p = (volatile uint32_t*)info;
    if (!p) {
        return AM_E_POINTER;
    }
    p[0] = 1u; /* GAMING_DEVICE_VENDOR_ID_MICROSOFT */
    p[1] = 0u; /* GAMING_DEVICE_DEVICE_ID_NONE (PC) */
    return 0;
}

int32_t HasExpandedResources(int32_t* has_expanded_resources) {
    if (!has_expanded_resources) {
        return AM_E_POINTER;
    }
    *has_expanded_resources = 1;
    return 0;
}

int32_t GetExpandedResourceExclusiveCpuCount(uint32_t* exclusive_cpu_count) {
    if (!exclusive_cpu_count) {
        return AM_E_POINTER;
    }
    *exclusive_cpu_count = 0u;
    return 0;
}

int32_t ReleaseExclusiveCpuSets(void) {
    return 0;
}

int32_t GameModeIsActive(int32_t* active) {
    if (!active) {
        return AM_E_POINTER;
    }
    *active = 1;
    return 0;
}

int32_t GameModeSetActive(int32_t active) {
    (void)active;
    return 0;
}

/* ---- Gaming TCUI API-Sets ---- */
typedef void (*AmTcuiCb)(int32_t hr, void* ctx);

static int32_t am_tcui_ok(AmTcuiCb cb, void* ctx) {
    if (cb) {
        cb(0, ctx);
    }
    return 0;
}

int32_t ProcessPendingGameUI(int32_t wait_for_completion) {
    (void)wait_for_completion;
    return 0;
}
int32_t ShowGameInviteUI(void* a, void* b, void* c, void* d, AmTcuiCb cb, void* ctx) {
    (void)a;
    (void)b;
    (void)c;
    (void)d;
    return am_tcui_ok(cb, ctx);
}
int32_t ShowProfileCardUI(void* a, AmTcuiCb cb, void* ctx) {
    (void)a;
    return am_tcui_ok(cb, ctx);
}
int32_t ShowChangeFriendRelationshipUI(void* a, AmTcuiCb cb, void* ctx) {
    (void)a;
    return am_tcui_ok(cb, ctx);
}
int32_t ShowTitleAchievementsUI(uint32_t a, AmTcuiCb cb, void* ctx) {
    (void)a;
    return am_tcui_ok(cb, ctx);
}
int32_t ShowPlayerPickerUI(void* a, void* b, uint32_t c, uint32_t d, uint32_t e, AmTcuiCb cb, void* ctx) {
    (void)a;
    (void)b;
    (void)c;
    (void)d;
    (void)e;
    return am_tcui_ok(cb, ctx);
}
int32_t CheckGamingPrivilegeWithUI(uint32_t a, void* b, void* c, void* d, uint8_t* out) {
    (void)a;
    (void)b;
    (void)c;
    (void)d;
    if (!out) {
        return AM_E_POINTER;
    }
    *out = 1u;
    return 0;
}
int32_t CheckGamingPrivilegeSilently(uint32_t a, void* b, void* c, uint8_t* out) {
    (void)a;
    (void)b;
    (void)c;
    if (!out) {
        return AM_E_POINTER;
    }
    *out = 1u;
    return 0;
}
int32_t ShowGameInviteUIForUser(void* u, void* a, void* b, void* c, AmTcuiCb cb, void* ctx) {
    (void)u;
    (void)a;
    (void)b;
    (void)c;
    return am_tcui_ok(cb, ctx);
}
int32_t ShowProfileCardUIForUser(void* u, void* a, AmTcuiCb cb, void* ctx) {
    (void)u;
    (void)a;
    return am_tcui_ok(cb, ctx);
}
int32_t ShowChangeFriendRelationshipUIForUser(void* u, void* a, AmTcuiCb cb, void* ctx) {
    (void)u;
    (void)a;
    return am_tcui_ok(cb, ctx);
}
int32_t ShowTitleAchievementsUIForUser(void* u, uint32_t a, AmTcuiCb cb, void* ctx) {
    (void)u;
    (void)a;
    return am_tcui_ok(cb, ctx);
}
int32_t ShowPlayerPickerUIForUser(void* u, void* a, uint32_t b, uint32_t c, AmTcuiCb cb, void* ctx) {
    (void)u;
    (void)a;
    (void)b;
    (void)c;
    return am_tcui_ok(cb, ctx);
}
int32_t CheckGamingPrivilegeWithUIForUser(void* u, uint32_t a, void* b, void* c, uint8_t* out) {
    (void)u;
    return CheckGamingPrivilegeWithUI(a, b, c, (void*)0, out);
}
int32_t CheckGamingPrivilegeSilentlyForUser(void* u, uint32_t a, void* b, void* c, uint8_t* out) {
    (void)u;
    return CheckGamingPrivilegeSilently(a, b, c, out);
}
int32_t ShowGameInviteUIWithContext(void* a, void* b, void* c, void* d, void* e, AmTcuiCb cb, void* ctx) {
    (void)a;
    (void)b;
    (void)c;
    (void)d;
    (void)e;
    return am_tcui_ok(cb, ctx);
}
int32_t ShowGameInviteUIWithContextForUser(void* u, void* a, void* b, void* c, void* d, AmTcuiCb cb, void* ctx) {
    (void)u;
    (void)a;
    (void)b;
    (void)c;
    (void)d;
    return am_tcui_ok(cb, ctx);
}
int32_t ShowFindFriendsUI(AmTcuiCb cb, void* ctx) {
    return am_tcui_ok(cb, ctx);
}
int32_t ShowFindFriendsUIForUser(void* u, AmTcuiCb cb, void* ctx) {
    (void)u;
    return am_tcui_ok(cb, ctx);
}
int32_t ShowCustomizeUserProfileUI(AmTcuiCb cb, void* ctx) {
    return am_tcui_ok(cb, ctx);
}
int32_t ShowCustomizeUserProfileUIForUser(void* u, AmTcuiCb cb, void* ctx) {
    (void)u;
    return am_tcui_ok(cb, ctx);
}
int32_t ShowGameInfoUI(AmTcuiCb cb, void* ctx) {
    return am_tcui_ok(cb, ctx);
}
int32_t ShowGameInfoUIForUser(void* u, AmTcuiCb cb, void* ctx) {
    (void)u;
    return am_tcui_ok(cb, ctx);
}
int32_t ShowUserSettingsUI(AmTcuiCb cb, void* ctx) {
    return am_tcui_ok(cb, ctx);
}
int32_t ShowUserSettingsUIForUser(void* u, AmTcuiCb cb, void* ctx) {
    (void)u;
    return am_tcui_ok(cb, ctx);
}
int32_t ShowStoreProductUI(const char* a, AmTcuiCb cb, void* ctx) {
    (void)a;
    return am_tcui_ok(cb, ctx);
}
int32_t ShowAccountPickerUI(AmTcuiCb cb, void* ctx) {
    return am_tcui_ok(cb, ctx);
}
int32_t ShowMessageDialogUI(void* a, void* b, void* c, void* d, void* e, AmTcuiCb cb, void* ctx) {
    (void)a;
    (void)b;
    (void)c;
    (void)d;
    (void)e;
    return am_tcui_ok(cb, ctx);
}
int32_t ShowGamerCardUI(uint64_t a, AmTcuiCb cb, void* ctx) {
    (void)a;
    return am_tcui_ok(cb, ctx);
}
int32_t ShowVirtualKeyboardUI(void* a, void* b, void* c, AmTcuiCb cb, void* ctx) {
    (void)a;
    (void)b;
    (void)c;
    return am_tcui_ok(cb, ctx);
}

/* ---- XAudio2_9Redist (dynamic forward to xaudio2_9.dll + silent COM fallback) ---- */
typedef int32_t (*Xa2CreateFn)(void** out, uint32_t flags, uint32_t proc);
typedef int32_t (*Xa2CreateVerFn)(void** out, uint32_t flags, uint32_t proc, uint32_t win_ver);
typedef int32_t (*Xa2CreateFxFn)(void** out, uint32_t flags);
typedef int32_t (*X3dInitFn)(uint32_t mask, float speed, void* instance);
typedef void (*X3dCalcFn)(const void* instance, const void* listener, const void* emitter, uint32_t flags, void* dsp);

static int32_t g_xa2_loaded = 0;
static Xa2CreateFn g_xa2_create = (Xa2CreateFn)0;
static Xa2CreateVerFn g_xa2_create_ver = (Xa2CreateVerFn)0;
static Xa2CreateFxFn g_xa2_vol_meter = (Xa2CreateFxFn)0;
static Xa2CreateFxFn g_xa2_reverb = (Xa2CreateFxFn)0;
static X3dInitFn g_x3d_init = (X3dInitFn)0;
static X3dCalcFn g_x3d_calc = (X3dCalcFn)0;

static void xa2_ensure_loaded(void) {
    if (__atomic_load_n(&g_xa2_loaded, __ATOMIC_ACQUIRE)) {
        return;
    }
    void* mod = LoadLibraryA("xaudio2_9.dll");
    if (mod) {
        g_xa2_create = (Xa2CreateFn)(uintptr_t)GetProcAddress(mod, "XAudio2Create");
        g_xa2_create_ver = (Xa2CreateVerFn)(uintptr_t)GetProcAddress(mod, "XAudio2CreateWithVersionInfo");
        g_xa2_vol_meter = (Xa2CreateFxFn)(uintptr_t)GetProcAddress(mod, "CreateAudioVolumeMeter");
        g_xa2_reverb = (Xa2CreateFxFn)(uintptr_t)GetProcAddress(mod, "CreateAudioReverb");
        g_x3d_init = (X3dInitFn)(uintptr_t)GetProcAddress(mod, "X3DAudioInitialize");
        g_x3d_calc = (X3dCalcFn)(uintptr_t)GetProcAddress(mod, "X3DAudioCalculate");
    }
    __atomic_store_n(&g_xa2_loaded, 1, __ATOMIC_RELEASE);
}

int32_t XAudio2Create(void** out, uint32_t flags, uint32_t proc) {
    if (!out) {
        return AM_E_POINTER;
    }
    *out = (void*)0;
    xa2_ensure_loaded();
    if (g_xa2_create) {
        return g_xa2_create(out, flags, proc);
    }
    *out = am_alloc(g_xaudio2_fallback_vtbl);
    return *out ? 0 : AM_E_OUTOFMEMORY;
}

int32_t XAudio2CreateWithVersionInfo(void** out, uint32_t flags, uint32_t proc, uint32_t win_ver) {
    if (!out) {
        return AM_E_POINTER;
    }
    *out = (void*)0;
    xa2_ensure_loaded();
    if (g_xa2_create_ver) {
        return g_xa2_create_ver(out, flags, proc, win_ver);
    }
    return XAudio2Create(out, flags, proc);
}

int32_t CreateAudioVolumeMeter(void** out, uint32_t flags) {
    if (!out) {
        return AM_E_POINTER;
    }
    *out = (void*)0;
    xa2_ensure_loaded();
    if (g_xa2_vol_meter) {
        return g_xa2_vol_meter(out, flags);
    }
    *out = am_alloc(g_xaudio2_fallback_vtbl);
    return *out ? 0 : AM_E_OUTOFMEMORY;
}

int32_t CreateAudioReverb(void** out, uint32_t flags) {
    if (!out) {
        return AM_E_POINTER;
    }
    *out = (void*)0;
    xa2_ensure_loaded();
    if (g_xa2_reverb) {
        return g_xa2_reverb(out, flags);
    }
    *out = am_alloc(g_xaudio2_fallback_vtbl);
    return *out ? 0 : AM_E_OUTOFMEMORY;
}

int32_t X3DAudioInitialize(uint32_t mask, float speed, void* instance) {
    (void)mask;
    (void)speed;
    if (!instance) {
        return AM_E_INVALIDARG;
    }
    xa2_ensure_loaded();
    if (g_x3d_init) {
        return g_x3d_init(mask, speed, instance);
    }
    am_zero(instance, 20u);
    return 0;
}

void X3DAudioCalculate(const void* instance, const void* listener, const void* emitter, uint32_t flags, void* dsp) {
    xa2_ensure_loaded();
    if (g_x3d_calc) {
        g_x3d_calc(instance, listener, emitter, flags, dsp);
        return;
    }
    (void)instance;
    (void)listener;
    (void)emitter;
    (void)flags;
    if (dsp) {
        am_zero(dsp, 64u);
    }
}

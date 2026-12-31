// SPDX-License-Identifier: GPL-3.0-only
#include <stdint.h>

#ifdef KRAIT_APPMODEL_HOST_TEST
extern void* GetProcessHeap(void);
extern void* HeapAlloc(void* heap, uint32_t flags, uint64_t bytes);
extern int32_t HeapFree(void* heap, uint32_t flags, void* mem);
extern void OutputDebugStringA(const char* msg);
extern void* LoadLibraryA(const char* name);
extern void* GetProcAddress(void* mod, const char* proc);
#else
int _fltused = 0;
extern void* GetProcessHeap(void);
extern void* HeapAlloc(void* heap, uint32_t flags, uint64_t bytes);
extern int32_t HeapFree(void* heap, uint32_t flags, void* mem);
extern void OutputDebugStringA(const char* msg);
extern void* LoadLibraryA(const char* name);
extern void* GetProcAddress(void* mod, const char* proc);
#endif

#define AM_E_POINTER ((int32_t)0x80004003u)
#define AM_E_OUTOFMEMORY ((int32_t)0x8007000Eu)
#define AM_E_INVALIDARG ((int32_t)0x80070057u)
#define AM_CLASS_E_NOAGGREGATION ((int32_t)0x80040110u)

typedef struct AmGuid {
    uint32_t data1;
    uint16_t data2;
    uint16_t data3;
    uint8_t data4[8];
} AmGuid;

typedef struct AmObj {
    const void* const* vtbl;
    int32_t ref_count;
    struct AmObj* inner_result;
    void* completed_handler;
    uint32_t overlay_pos;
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
                ((uint32_t (*)(void*))(uintptr_t)hvtbl[2])(self->completed_handler);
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
            ((uint32_t (*)(void*))(uintptr_t)oldv[2])(self->completed_handler);
        }
    }
    self->completed_handler = handler;
    if (handler) {
        void** hvtbl = *(void***)handler;
        if (hvtbl && hvtbl[1]) {
            ((uint32_t (*)(void*))(uintptr_t)hvtbl[1])(handler);
        }
        if (hvtbl && hvtbl[3]) {
            ((int32_t (*)(void*, void*, uint32_t))(uintptr_t)hvtbl[3])(handler, self, 1u);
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
            ((uint32_t (*)(void*))(uintptr_t)hvtbl[1])(*out);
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
static int32_t g_combase_init = 0;
static WinGetStrRawFn g_get_str_raw = (WinGetStrRawFn)0;

static const uint16_t* am_hstring_raw(const void* hstr) {
    if (!hstr) {
        return (const uint16_t*)0;
    }
    if (!__atomic_load_n(&g_combase_init, __ATOMIC_ACQUIRE)) {
        void* cb = LoadLibraryA("combase.dll");
        if (cb) {
            g_get_str_raw = (WinGetStrRawFn)(uintptr_t)GetProcAddress(cb, "WindowsGetStringRawBuffer");
        }
        __atomic_store_n(&g_combase_init, 1, __ATOMIC_RELEASE);
    }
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
        }
    }
    *out = am_alloc(vtbl);
    return *out ? 0 : AM_E_OUTOFMEMORY;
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

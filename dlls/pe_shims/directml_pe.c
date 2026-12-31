// SPDX-License-Identifier: GPL-3.0-only
#include <stdint.h>

int _fltused = 0;

extern void* GetProcessHeap(void);
extern void* HeapAlloc(void* heap, uint32_t flags, uint64_t bytes);
extern int32_t HeapFree(void* heap, uint32_t flags, void* mem);
extern void OutputDebugStringA(const char* msg);

typedef struct DmlGuid {
    uint32_t data1;
    uint16_t data2;
    uint16_t data3;
    uint8_t data4[8];
} DmlGuid;

typedef struct DmlObj {
    const void* const* vtbl;
    int32_t ref_count;
    void* parent_d3d12_dev;
} DmlObj;

typedef int32_t (*DmlComQiFn)(void* self, const DmlGuid* riid, void** out);
typedef uint32_t (*DmlComAddRefFn)(void* self);
typedef uint32_t (*DmlComReleaseFn)(void* self);

static void dml_com_addref(void* obj) {
    void** vtbl;
    if (!obj) {
        return;
    }
    vtbl = *(void***)obj;
    if (vtbl && vtbl[1]) {
        ((DmlComAddRefFn)(uintptr_t)vtbl[1])(obj);
    }
}

static void dml_com_release(void* obj) {
    void** vtbl;
    if (!obj) {
        return;
    }
    vtbl = *(void***)obj;
    if (vtbl && vtbl[2]) {
        ((DmlComReleaseFn)(uintptr_t)vtbl[2])(obj);
    }
}

static uint64_t g_next_ml_handle = 1u;

typedef struct DmlBindingProperties {
    uint32_t required_descriptor_count;
    uint64_t temporary_resource_size;
    uint64_t persistent_resource_size;
} DmlBindingProperties;

static uint32_t dml_add_ref(DmlObj* self) {
    if (!self) {
        return 0u;
    }
    return (uint32_t)__atomic_add_fetch(&self->ref_count, 1, __ATOMIC_ACQ_REL);
}

static uint32_t dml_release(DmlObj* self) {
    int32_t rem;
    if (!self) {
        return 0u;
    }
    rem = __atomic_sub_fetch(&self->ref_count, 1, __ATOMIC_ACQ_REL);
    if (rem <= 0) {
        if (self->parent_d3d12_dev) {
            void* parent = self->parent_d3d12_dev;
            self->parent_d3d12_dev = (void*)0;
            dml_com_release(parent);
        }
        HeapFree(GetProcessHeap(), 0u, self);
        return 0u;
    }
    return (uint32_t)rem;
}

static const void* const g_dml_vtbl[];
static const void* const g_dml_child_vtbl[];
static const void* const g_dml_disp_vtbl[];

static DmlObj* dml_alloc_vtbl(const void* const* vtbl, void* parent_d3d12_dev) {
    DmlObj* obj = (DmlObj*)HeapAlloc(GetProcessHeap(), 8u, (uint64_t)sizeof(DmlObj));
    if (!obj) {
        return (DmlObj*)0;
    }
    obj->vtbl = vtbl;
    obj->ref_count = 1;
    obj->parent_d3d12_dev = parent_d3d12_dev;
    if (parent_d3d12_dev) {
        dml_com_addref(parent_d3d12_dev);
    }
    return obj;
}

static DmlObj* dml_alloc(void* parent_d3d12_dev) {
    return dml_alloc_vtbl(g_dml_vtbl, parent_d3d12_dev);
}

static int32_t dml_qi(DmlObj* self, const DmlGuid* riid, void** out) {
    (void)riid;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    dml_add_ref(self);
    *out = self;
    return 0;
}

static int32_t dml_ok(void) {
    return 0;
}
static int32_t dml_check_feature(DmlObj* self, uint32_t feat, uint32_t qs, const void* qd, uint32_t ss, void* sd) {
    (void)self;
    (void)qs;
    (void)qd;
    if (!sd || ss < 4u) {
        return (int32_t)0x80070057u;
    }
    if (feat == 1u) {
        *(uint32_t*)sd = 0x6200u; /* DML_FEATURE_LEVEL_6_2 */
        return 0;
    }
    if (feat == 0u) {
        *(uint32_t*)sd = 1u;
        return 0;
    }
    return (int32_t)0x80070057u;
}
static DmlBindingProperties* dml_get_binding_props(DmlObj* self, DmlBindingProperties* out) {
    (void)self;
    if (out) {
        out->required_descriptor_count = 0u;
        out->temporary_resource_size = 0u;
        out->persistent_resource_size = 0u;
    }
    return out;
}
static int32_t dml_create_op(DmlObj* self, const void* desc, const DmlGuid* riid, void** out) {
    (void)desc;
    (void)riid;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = dml_alloc_vtbl(g_dml_child_vtbl, self ? self->parent_d3d12_dev : (void*)0);
    return *out ? 0 : (int32_t)0x8007000Eu;
}
static int32_t dml_compile_op(DmlObj* self, void* op, uint32_t flags, const DmlGuid* riid, void** out) {
    (void)op;
    (void)flags;
    (void)riid;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = dml_alloc_vtbl(g_dml_disp_vtbl, self ? self->parent_d3d12_dev : (void*)0);
    return *out ? 0 : (int32_t)0x8007000Eu;
}
static int32_t dml_create_op_init(DmlObj* self, uint32_t count, const void* ops, const DmlGuid* riid, void** out) {
    (void)count;
    (void)ops;
    (void)riid;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = dml_alloc_vtbl(g_dml_disp_vtbl, self ? self->parent_d3d12_dev : (void*)0);
    return *out ? 0 : (int32_t)0x8007000Eu;
}
static int32_t dml_create_cmd_recorder(DmlObj* self, const DmlGuid* riid, void** out) {
    (void)riid;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = dml_alloc_vtbl(g_dml_child_vtbl, self ? self->parent_d3d12_dev : (void*)0);
    return *out ? 0 : (int32_t)0x8007000Eu;
}
static int32_t dml_create_binding_table(DmlObj* self, const void* desc, const DmlGuid* riid, void** out) {
    (void)desc;
    (void)riid;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = dml_alloc_vtbl(g_dml_child_vtbl, self ? self->parent_d3d12_dev : (void*)0);
    return *out ? 0 : (int32_t)0x8007000Eu;
}
static int32_t dml_get_parent(DmlObj* self, const DmlGuid* riid, void** out) {
    void** vtbl;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = (void*)0;
    if (!self || !self->parent_d3d12_dev) {
        return (int32_t)0x80004002u; /* E_NOINTERFACE */
    }
    vtbl = *(void***)self->parent_d3d12_dev;
    if (!vtbl || !vtbl[0]) {
        return (int32_t)0x80004002u;
    }
    return ((DmlComQiFn)(uintptr_t)vtbl[0])(self->parent_d3d12_dev, riid, out);
}

static const void* const g_dml_child_vtbl[] = {
    (const void*)dml_qi,         (const void*)dml_add_ref, (const void*)dml_release,
    (const void*)dml_ok, /* GetPrivateData */
    (const void*)dml_ok, /* SetPrivateData */
    (const void*)dml_ok, /* SetPrivateDataInterface */
    (const void*)dml_ok, /* SetName */
    (const void*)dml_get_parent, (const void*)dml_ok,      (const void*)dml_ok,
    (const void*)dml_ok,         (const void*)dml_ok,      (const void*)dml_ok,
};

static const void* const g_dml_disp_vtbl[] = {
    (const void*)dml_qi,         (const void*)dml_add_ref,
    (const void*)dml_release,    (const void*)dml_ok, /* GetPrivateData */
    (const void*)dml_ok,                              /* SetPrivateData */
    (const void*)dml_ok,                              /* SetPrivateDataInterface */
    (const void*)dml_ok,                              /* SetName */
    (const void*)dml_get_parent, (const void*)dml_get_binding_props,
};

static const void* const g_dml_vtbl[] = {
    (const void*)dml_qi,
    (const void*)dml_add_ref,
    (const void*)dml_release,
    (const void*)dml_ok, /* GetPrivateData */
    (const void*)dml_ok, /* SetPrivateData */
    (const void*)dml_ok, /* SetPrivateDataInterface */
    (const void*)dml_ok, /* SetName */
    (const void*)dml_check_feature,
    (const void*)dml_create_op,
    (const void*)dml_compile_op,
    (const void*)dml_create_op_init,
    (const void*)dml_create_cmd_recorder,
    (const void*)dml_create_binding_table,
    (const void*)dml_ok,
    (const void*)dml_ok,
    (const void*)dml_ok,
    (const void*)dml_get_parent,
};

int32_t DllMain(void* hinst, uint32_t reason, void* reserved) {
    (void)hinst;
    (void)reserved;
    if (reason == 1u) {
        OutputDebugStringA("[krait:directml] loaded freestanding PE32+ shim\n");
    }
    return 1;
}

int32_t DMLCreateDevice(void* d3d12_dev, uint32_t flags, const DmlGuid* riid, void** out) {
    (void)flags;
    (void)riid;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = dml_alloc(d3d12_dev);
    return *out ? 0 : (int32_t)0x8007000Eu;
}

int32_t DMLCreateDevice1(void* d3d12_dev, uint32_t flags, uint32_t fl, const DmlGuid* riid, void** out) {
    (void)fl;
    return DMLCreateDevice(d3d12_dev, flags, riid, out);
}

int32_t DMLCreateDeviceAndDirectMLOperator(void* d3d12_dev, uint32_t flags, const void* desc, const DmlGuid* driid,
                                           void** out_dev, const DmlGuid* oriid, void** out_op) {
    int32_t hr;
    (void)desc;
    (void)oriid;
    if (!out_dev || !out_op) {
        return (int32_t)0x80004003u;
    }
    *out_dev = (void*)0;
    *out_op = (void*)0;
    hr = DMLCreateDevice(d3d12_dev, flags, driid, out_dev);
    if (hr != 0) {
        return hr;
    }
    *out_op = dml_alloc_vtbl(g_dml_disp_vtbl, d3d12_dev);
    if (!*out_op) {
        dml_release((DmlObj*)*out_dev);
        *out_dev = (void*)0;
        return (int32_t)0x8007000Eu;
    }
    return 0;
}

int32_t DMLCreateDeviceX(void* d3d12_dev, uint32_t flags, const DmlGuid* riid, void** out) {
    return DMLCreateDevice(d3d12_dev, flags, riid, out);
}

int32_t MLCreateOperatorRegistry(void** out) {
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = dml_alloc((void*)0);
    return *out ? 0 : (int32_t)0x8007000Eu;
}

int32_t WinMLCreateRuntime(void** out) {
    return MLCreateOperatorRegistry(out);
}
int32_t WinMlGetActivationFactory(const uint16_t* id, void** out) {
    (void)id;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = dml_alloc((void*)0);
    return *out ? 0 : (int32_t)0x8007000Eu;
}
int32_t LearningModelCreateFromFilePath(const char* p, uint64_t* out) {
    (void)p;
    if (!out) {
        return (int32_t)0x80070057u;
    }
    *out = __atomic_fetch_add(&g_next_ml_handle, 1u, __ATOMIC_ACQ_REL);
    return 0;
}
int32_t LearningModelCreateFromBuffer(const uint8_t* d, uint32_t sz, uint64_t* out) {
    (void)d;
    (void)sz;
    if (!out) {
        return (int32_t)0x80070057u;
    }
    *out = __atomic_fetch_add(&g_next_ml_handle, 1u, __ATOMIC_ACQ_REL);
    return 0;
}
int32_t LearningModelClose(uint64_t h) {
    (void)h;
    return 0;
}
int32_t LearningModelDeviceCreate(uint32_t k, uint64_t* out) {
    (void)k;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = __atomic_fetch_add(&g_next_ml_handle, 1u, __ATOMIC_ACQ_REL);
    return 0;
}
int32_t LearningModelDeviceClose(uint64_t h) {
    (void)h;
    return 0;
}
int32_t LearningModelSessionCreate(uint64_t m, uint64_t d, uint64_t* out) {
    (void)m;
    (void)d;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = __atomic_fetch_add(&g_next_ml_handle, 1u, __ATOMIC_ACQ_REL);
    return 0;
}
int32_t LearningModelSessionClose(uint64_t h) {
    (void)h;
    return 0;
}
int32_t LearningModelBindingCreate(uint64_t s, uint64_t* out) {
    (void)s;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = __atomic_fetch_add(&g_next_ml_handle, 1u, __ATOMIC_ACQ_REL);
    return 0;
}
int32_t LearningModelBindingBind(uint64_t b, const char* n, uint64_t t) {
    (void)b;
    (void)n;
    (void)t;
    return 0;
}
int32_t LearningModelBindingClear(uint64_t b) {
    (void)b;
    return 0;
}
int32_t LearningModelBindingClose(uint64_t b) {
    (void)b;
    return 0;
}
int32_t LearningModelSessionEvaluate(uint64_t s, uint64_t b, uint64_t* out) {
    (void)s;
    (void)b;
    if (!out) {
        return (int32_t)0x80004003u;
    }
    *out = __atomic_fetch_add(&g_next_ml_handle, 1u, __ATOMIC_ACQ_REL);
    return 0;
}
int32_t LearningModelEvaluationResultGetOutput(uint64_t r, const char* n, uint64_t* out) {
    (void)r;
    (void)n;
    if (!out) {
        return (int32_t)0x80070057u;
    }
    *out = __atomic_fetch_add(&g_next_ml_handle, 1u, __ATOMIC_ACQ_REL);
    return 0;
}
int32_t LearningModelEvaluationResultClose(uint64_t r) {
    (void)r;
    return 0;
}
int32_t TensorFloatCreate(const uint32_t* dims, uint32_t dc, const float* d, uint32_t n, uint64_t* out) {
    (void)dims;
    (void)dc;
    (void)d;
    (void)n;
    if (!out) {
        return (int32_t)0x80070057u;
    }
    *out = __atomic_fetch_add(&g_next_ml_handle, 1u, __ATOMIC_ACQ_REL);
    return 0;
}
int32_t TensorFloatGetData(uint64_t t, float* out, uint32_t max_n, uint32_t* out_n) {
    (void)t;
    (void)out;
    (void)max_n;
    if (!out_n) {
        return (int32_t)0x80004003u;
    }
    *out_n = 0u;
    return 0;
}
int32_t TensorFloatClose(uint64_t t) {
    (void)t;
    return 0;
}

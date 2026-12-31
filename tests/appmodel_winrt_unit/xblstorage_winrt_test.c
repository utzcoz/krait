// SPDX-License-Identifier: GPL-3.0-only
#define _POSIX_C_SOURCE 200809L
#define KRAIT_XBL_STORAGE_WINRT 1
#define KRAIT_XBL_STORAGE_HOST_TEST 1

#include <assert.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int64_t g_live_allocs = 0;

void* GetProcessHeap(void) {
    return (void*)(uintptr_t)0x1;
}
void* HeapAlloc(void* heap, uint32_t flags, uint64_t bytes) {
    void* p;
    (void)heap;
    if (bytes == 0u) {
        bytes = 1u;
    }
    p = malloc((size_t)bytes);
    if (!p) {
        return NULL;
    }
    if (flags & 8u) {
        memset(p, 0, (size_t)bytes);
    }
    g_live_allocs++;
    return p;
}
int32_t HeapFree(void* heap, uint32_t flags, void* mem) {
    (void)heap;
    (void)flags;
    if (!mem) {
        return 1;
    }
    free(mem);
    g_live_allocs--;
    return 1;
}
void OutputDebugStringA(const char* msg) {
    (void)msg;
}
void* CreateFileA(const char* path, uint32_t access, uint32_t share, void* sa, uint32_t disp, uint32_t flags,
                  void* tmpl) {
    (void)path;
    (void)access;
    (void)share;
    (void)sa;
    (void)disp;
    (void)flags;
    (void)tmpl;
    return (void*)(intptr_t)-1;
}
int32_t WriteFile(void* h, const void* buf, uint32_t n, uint32_t* wr, void* ov) {
    (void)h;
    (void)buf;
    (void)n;
    (void)wr;
    (void)ov;
    return 0;
}
int32_t ReadFile(void* h, void* buf, uint32_t n, uint32_t* rd, void* ov) {
    (void)h;
    (void)buf;
    (void)n;
    (void)rd;
    (void)ov;
    return 0;
}
int32_t DeleteFileA(const char* path) {
    (void)path;
    return 0;
}
int32_t CloseHandle(void* h) {
    (void)h;
    return 1;
}
uint32_t GetEnvironmentVariableA(const char* name, char* buf, uint32_t sz) {
    (void)name;
    if (buf && sz > 0u) {
        buf[0] = '\0';
    }
    return 0u;
}
int32_t CreateDirectoryA(const char* path, void* sa) {
    (void)path;
    (void)sa;
    return 1;
}

#include "../../dlls/pe_shims/gamingservices_pe.c"

typedef uint32_t (*ComReleaseFn)(void*);
typedef int32_t (*GetForUserAsyncFn)(void*, void*, void*, void**);
typedef int32_t (*GetObjFn)(void*, void**);
typedef int32_t (*CreateContainerFn)(void*, void*, void**);
typedef int32_t (*GetQuotaResFn)(void*, int64_t*);

static void release_com(void* obj) {
    if (obj) {
        void** vtbl = *(void***)obj;
        ((ComReleaseFn)(uintptr_t)vtbl[2])(obj);
    }
}

int main(void) {
    void* statics = NULL;
    void* op = NULL;
    void* prov = NULL;
    void* cont = NULL;
    void* prov2 = NULL;
    void* qop = NULL;
    void* query = NULL;
    int64_t quota = 0;

    assert(DllGetActivationFactory(NULL, &statics) == 0 && statics != NULL);
    {
        void** sv = *(void***)statics;
        assert(((GetForUserAsyncFn)(uintptr_t)sv[6])(statics, NULL, NULL, &op) == 0 && op != NULL);
        void** ov = *(void***)op;
        assert(((GetObjFn)(uintptr_t)ov[8])(op, &prov) == 0 && prov != NULL);
        release_com(op);
    }
    {
        void** pv = *(void***)prov;
        assert(((CreateContainerFn)(uintptr_t)pv[7])(prov, NULL, &cont) == 0 && cont != NULL);
        void** cv = *(void***)cont;
        assert(((GetObjFn)(uintptr_t)cv[7])(cont, &prov2) == 0 && prov2 == prov);
        release_com(prov2);
        assert(((GetObjFn)(uintptr_t)pv[9])(prov, &query) == 0 && query != NULL);
        release_com(query);
        assert(((GetObjFn)(uintptr_t)pv[10])(prov, &qop) == 0 && qop != NULL);
        void** qov = *(void***)qop;
        assert(((GetQuotaResFn)(uintptr_t)qov[8])(qop, &quota) == 0 && quota == 268435456LL);
        release_com(qop);
        release_com(cont);
        release_com(prov);
    }
    release_com(statics);
    assert(g_live_allocs == 0);
    printf("xblstorage_winrt_unit_test: ALL PASSED\n");
    return 0;
}

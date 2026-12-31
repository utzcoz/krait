// SPDX-License-Identifier: GPL-3.0-only
#include <stdint.h>

struct KraitAsyncBlockPe {
    void* queue;
    void* context;
    void* callback;
    int32_t status;
    uint32_t completed;
    void* result_ptr;
};

__declspec(dllimport) int32_t XGameRuntimeInitialize(void);
__declspec(dllimport) void XGameRuntimeUninitialize(void);
__declspec(dllimport) int32_t XTaskQueueCreate(uint32_t work_mode, uint32_t completion_mode, void** out_queue);
__declspec(dllimport) void XTaskQueueCloseHandle(void* queue);
__declspec(dllimport) int32_t XTaskQueueSubmitCallback(void* queue, uint32_t port, void* context,
                                                       void (*cb)(void*, uint32_t));
__declspec(dllimport) uint8_t XTaskQueueDispatch(void* queue, uint32_t port, uint32_t timeout_ms);
__declspec(dllimport) int32_t XUserAddAsync(uint32_t options, struct KraitAsyncBlockPe* async);
__declspec(dllimport) int32_t XUserAddResult(struct KraitAsyncBlockPe* async, void** out_user);
__declspec(dllimport) int32_t XUserGetId(void* user, uint64_t* out_xuid);
__declspec(dllimport) void XUserCloseHandle(void* user);
__declspec(dllimport) int32_t XGameSaveInitializeProvider(void* user, const char* scid, uint8_t sync_on_demand,
                                                          void** provider);
__declspec(dllimport) void XGameSaveCloseProvider(void* provider);
__declspec(dllimport) int32_t XGameSaveCreateContainer(void* provider, const char* name, void** container);
__declspec(dllimport) void XGameSaveCloseContainer(void* container);
__declspec(dllimport) int32_t XGameSaveCreateUpdate(void* container, const char* display_name, void** update);
__declspec(dllimport) int32_t XGameSaveSubmitBlobWrite(void* update, const char* blob_name, const uint8_t* data,
                                                       uint64_t size);
__declspec(dllimport) int32_t XGameSaveSubmitBlobDelete(void* update, const char* blob_name);
__declspec(dllimport) int32_t XGameSaveSubmitUpdate(void* update);
__declspec(dllimport) void XGameSaveCloseUpdate(void* update);
__declspec(dllimport) int32_t XGameSaveReadBlobData(void* container, const char* blob_name, uint8_t* buffer,
                                                    uint64_t buffer_size, uint64_t* out_read);
__declspec(dllimport) int32_t XGameSaveGetRemainingQuota(void* provider, int64_t* remaining);
__declspec(dllimport) int32_t GameInputCreate(void** out_input);
__declspec(dllimport) void GameInputRelease(void* input);

static int32_t TestGameSaveAtomic(void* user) {
    void* prov = 0;
    void* cont = 0;
    void* upd = 0;
    int64_t q0 = 0, q1 = 0, q2 = 0, q3 = 0;
    uint8_t payload[512];
    uint8_t read_buf[1024];
    uint64_t out_read = 0u;
    uint32_t i;

    for (i = 0u; i < sizeof(payload); ++i) {
        payload[i] = (uint8_t)(i ^ 0x5Au);
    }

    if (XGameSaveInitializeProvider(user, "00000000-0000-0000-0000-000000000001", 0u, &prov) != 0 || !prov) {
        return 20;
    }
    if (XGameSaveCreateContainer(prov, "PeAtomicTest", &cont) != 0 || !cont) {
        XGameSaveCloseProvider(prov);
        return 21;
    }
    if (XGameSaveGetRemainingQuota(prov, &q0) != 0 || q0 <= 0) {
        XGameSaveCloseContainer(cont);
        XGameSaveCloseProvider(prov);
        return 22;
    }

    /* Closing an update without submit must not write to disk. */
    if (XGameSaveCreateUpdate(cont, "abort", &upd) != 0 || !upd) {
        return 23;
    }
    if (XGameSaveSubmitBlobWrite(upd, "slot.bin", payload, sizeof(payload)) != 0) {
        return 24;
    }
    XGameSaveCloseUpdate(upd);
    if (XGameSaveReadBlobData(cont, "slot.bin", read_buf, sizeof(read_buf), &out_read) == 0) {
        return 25;
    }
    if (XGameSaveGetRemainingQuota(prov, &q1) != 0 || q1 != q0) {
        return 26;
    }

    /* Submitting commits atomically and decreases quota. */
    if (XGameSaveCreateUpdate(cont, "commit", &upd) != 0 || !upd) {
        return 27;
    }
    if (XGameSaveSubmitBlobWrite(upd, "slot.bin", payload, sizeof(payload)) != 0) {
        return 28;
    }
    if (XGameSaveSubmitUpdate(upd) != 0) {
        return 29;
    }
    XGameSaveCloseUpdate(upd);
    if (XGameSaveGetRemainingQuota(prov, &q2) != 0 || q2 > q0 - (int64_t)sizeof(payload)) {
        return 30;
    }

    /* Undersized read buffer must fail and still report the blob size. */
    if (XGameSaveReadBlobData(cont, "slot.bin", read_buf, 32u, &out_read) == 0 || out_read != sizeof(payload)) {
        return 31;
    }
    if (XGameSaveReadBlobData(cont, "slot.bin", read_buf, sizeof(read_buf), &out_read) != 0 ||
        out_read != sizeof(payload)) {
        return 32;
    }

    /* Staged delete removes file on submit and recovers quota. */
    if (XGameSaveCreateUpdate(cont, "del", &upd) != 0 || !upd) {
        return 33;
    }
    if (XGameSaveSubmitBlobDelete(upd, "slot.bin") != 0 || XGameSaveSubmitUpdate(upd) != 0) {
        return 34;
    }
    XGameSaveCloseUpdate(upd);
    if (XGameSaveGetRemainingQuota(prov, &q3) != 0 || q3 != q0) {
        return 35;
    }
    XGameSaveCloseContainer(cont);
    XGameSaveCloseProvider(prov);
    return 0;
}

struct TaskCounter {
    volatile int32_t ran;
    volatile int32_t canceled;
};

static struct TaskCounter g_pool_cnt = {0, 0};
static struct TaskCounter g_ser_cnt = {0, 0};

static void OnTask(void* ctx, uint32_t canceled) {
    struct TaskCounter* c = (struct TaskCounter*)ctx;
    if (canceled) {
        c->canceled = c->canceled + 1;
    } else {
        c->ran = c->ran + 1;
    }
}

int32_t XboxGdkEntry(void) {
    if (XGameRuntimeInitialize() != 0) {
        return 1;
    }

    struct KraitAsyncBlockPe async = {0, 0, 0, 0, 0, 0};
    void* user = 0;
    uint64_t xuid = 0;
    if (XUserAddAsync(0, &async) != 0 || XUserAddResult(&async, &user) != 0) {
        XGameRuntimeUninitialize();
        return 2;
    }
    if (XUserGetId(user, &xuid) != 0 || xuid == 0) {
        XUserCloseHandle(user);
        XGameRuntimeUninitialize();
        return 3;
    }

    /* Verify GDK XTaskQueueDispatchMode ABI values: Manual=0, ThreadPool=1, SerializedThreadPool=2, Immediate=3. */
    void* q = 0;
    struct TaskCounter manual_cnt = {0, 0};
    g_pool_cnt.ran = 0;
    g_pool_cnt.canceled = 0;
    if (XTaskQueueCreate(0u, 1u, &q) != 0 || q == 0) {
        XUserCloseHandle(user);
        XGameRuntimeUninitialize();
        return 5;
    }
    if (XTaskQueueSubmitCallback(q, 0u, &manual_cnt, OnTask) != 0 ||
        XTaskQueueSubmitCallback(q, 1u, &g_pool_cnt, OnTask) != 0) {
        XTaskQueueCloseHandle(q);
        XUserCloseHandle(user);
        XGameRuntimeUninitialize();
        return 6;
    }
    for (int32_t spin = 0; spin < 5000000 && g_pool_cnt.ran == 0; ++spin) {
        __asm__ volatile("" ::: "memory");
    }
    if (g_pool_cnt.ran != 1) {
        XTaskQueueCloseHandle(q);
        XUserCloseHandle(user);
        XGameRuntimeUninitialize();
        return 11;
    }
    if (manual_cnt.ran != 0 || manual_cnt.canceled != 0) {
        XTaskQueueCloseHandle(q);
        XUserCloseHandle(user);
        XGameRuntimeUninitialize();
        return 7;
    }
    if (XTaskQueueDispatch(q, 0u, 100u) == 0 || manual_cnt.ran != 1) {
        XTaskQueueCloseHandle(q);
        XUserCloseHandle(user);
        XGameRuntimeUninitialize();
        return 8;
    }
    XTaskQueueCloseHandle(q);

    void* q2 = 0;
    g_ser_cnt.ran = 0;
    g_ser_cnt.canceled = 0;
    struct TaskCounter imm_cnt = {0, 0};
    if (XTaskQueueCreate(2u, 3u, &q2) != 0 || q2 == 0) {
        XUserCloseHandle(user);
        XGameRuntimeUninitialize();
        return 9;
    }
    if (XTaskQueueSubmitCallback(q2, 0u, &g_ser_cnt, OnTask) != 0 ||
        XTaskQueueSubmitCallback(q2, 1u, &imm_cnt, OnTask) != 0 || imm_cnt.ran != 1) {
        XTaskQueueCloseHandle(q2);
        XUserCloseHandle(user);
        XGameRuntimeUninitialize();
        return 10;
    }
    for (int32_t spin = 0; spin < 5000000 && g_ser_cnt.ran == 0; ++spin) {
        __asm__ volatile("" ::: "memory");
    }
    if (g_ser_cnt.ran != 1) {
        XTaskQueueCloseHandle(q2);
        XUserCloseHandle(user);
        XGameRuntimeUninitialize();
        return 12;
    }
    XTaskQueueCloseHandle(q2);

    int32_t gs_rc = TestGameSaveAtomic(user);
    if (gs_rc != 0) {
        XUserCloseHandle(user);
        XGameRuntimeUninitialize();
        return gs_rc;
    }

    void* gi = 0;
    if (GameInputCreate(&gi) != 0 || gi == 0) {
        XUserCloseHandle(user);
        XGameRuntimeUninitialize();
        return 4;
    }
    GameInputRelease(gi);
    XUserCloseHandle(user);
    XGameRuntimeUninitialize();
    return 0;
}

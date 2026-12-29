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
__declspec(dllimport) int32_t GameInputCreate(void** out_input);
__declspec(dllimport) void GameInputRelease(void* input);

struct TaskCounter {
    int32_t ran;
    int32_t canceled;
};

static void OnTask(void* ctx, uint32_t canceled) {
    struct TaskCounter* c = (struct TaskCounter*)ctx;
    if (canceled) {
        c->canceled += 1;
    } else {
        c->ran += 1;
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
    struct TaskCounter pool_cnt = {0, 0};
    if (XTaskQueueCreate(0u, 1u, &q) != 0 || q == 0) {
        XUserCloseHandle(user);
        XGameRuntimeUninitialize();
        return 5;
    }
    if (XTaskQueueSubmitCallback(q, 0u, &manual_cnt, OnTask) != 0 ||
        XTaskQueueSubmitCallback(q, 1u, &pool_cnt, OnTask) != 0) {
        XTaskQueueCloseHandle(q);
        XUserCloseHandle(user);
        XGameRuntimeUninitialize();
        return 6;
    }
    for (volatile int32_t spin = 0; spin < 200000; ++spin) {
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
    struct TaskCounter ser_cnt = {0, 0};
    struct TaskCounter imm_cnt = {0, 0};
    if (XTaskQueueCreate(2u, 3u, &q2) != 0 || q2 == 0) {
        XUserCloseHandle(user);
        XGameRuntimeUninitialize();
        return 9;
    }
    if (XTaskQueueSubmitCallback(q2, 0u, &ser_cnt, OnTask) != 0 ||
        XTaskQueueSubmitCallback(q2, 1u, &imm_cnt, OnTask) != 0 || imm_cnt.ran != 1) {
        XTaskQueueCloseHandle(q2);
        XUserCloseHandle(user);
        XGameRuntimeUninitialize();
        return 10;
    }
    XTaskQueueCloseHandle(q2);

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

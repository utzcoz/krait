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
__declspec(dllimport) int32_t XUserAddAsync(uint32_t options, struct KraitAsyncBlockPe* async);
__declspec(dllimport) int32_t XUserAddResult(struct KraitAsyncBlockPe* async, void** out_user);
__declspec(dllimport) int32_t XUserGetId(void* user, uint64_t* out_xuid);
__declspec(dllimport) void XUserCloseHandle(void* user);
__declspec(dllimport) int32_t GameInputCreate(void** out_input);
__declspec(dllimport) void GameInputRelease(void* input);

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

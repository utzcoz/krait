// SPDX-License-Identifier: GPL-3.0-only
#ifndef KRAIT_XGAMERUNTIME_HPP
#define KRAIT_XGAMERUNTIME_HPP

#include <cstdint>

#include "krait_pe_abi.h"

#ifdef __cplusplus
extern "C" {
#endif

typedef void* KraitTaskQueueHandle;
typedef void* KraitUserHandle;
typedef void* KraitGameSaveProviderHandle;
typedef void* KraitGameSaveContainerHandle;
typedef void* KraitGameSaveUpdateHandle;
typedef void* KraitStoreContextHandle;

enum KraitTaskQueueDispatchMode {
    KRAIT_TASK_QUEUE_DISPATCH_MANUAL = 0,
    KRAIT_TASK_QUEUE_DISPATCH_THREADPOOL = 1,
    KRAIT_TASK_QUEUE_DISPATCH_SERIALIZED_THREADPOOL = 2,
    KRAIT_TASK_QUEUE_DISPATCH_IMMEDIATE = 3,
};

enum KraitTaskQueuePort {
    KRAIT_TASK_QUEUE_PORT_WORK = 0,
    KRAIT_TASK_QUEUE_PORT_COMPLETION = 1,
};

enum KraitUserState {
    KRAIT_USER_STATE_SIGNED_IN = 0,
    KRAIT_USER_STATE_SIGNING_OUT = 1,
    KRAIT_USER_STATE_SIGNED_OUT = 2,
};

enum KraitConnectivityLevel {
    KRAIT_CONNECTIVITY_UNKNOWN = 0,
    KRAIT_CONNECTIVITY_NONE = 1,
    KRAIT_CONNECTIVITY_LOCAL_ACCESS = 2,
    KRAIT_CONNECTIVITY_INTERNET_ACCESS = 3,
};

enum KraitNetworkInitState {
    KRAIT_NETWORK_INIT_UNINITIALIZED = 0,
    KRAIT_NETWORK_INIT_INITIALIZED = 1,
};

struct KraitAsyncBlock {
    KraitTaskQueueHandle queue;
    void* context;
    void(KRAIT_MS_ABI* callback)(struct KraitAsyncBlock* async);
    int32_t status;
    uint32_t completed;
    void* result_ptr;
};

struct KraitStoreLicense {
    uint32_t is_active;
    uint32_t is_trial;
    uint32_t dlc_count;
    uint32_t reserved;
};

struct KraitGameSaveContainerInfo {
    char name[128];
    uint64_t total_size;
    uint32_t blob_count;
    uint32_t reserved;
};

struct KraitGameSaveBlobInfo {
    char name[128];
    uint64_t size;
};

struct KraitStoreProductInfo {
    char store_id[64];
    char title[128];
    uint32_t is_base_game;
    uint32_t is_owned;
};

struct KraitConnectivityHint {
    uint32_t connectivity_level;
    uint32_t network_initialized;
    uint32_t iana_interface_type;
    uint32_t is_offline_mode;
};

typedef void(KRAIT_MS_ABI* KraitTaskQueueCallback)(void* context, uint32_t canceled);

KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XGameRuntimeInitialize(void);
KRAIT_DLLEXPORT KRAIT_MS_ABI void XGameRuntimeUninitialize(void);

KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XTaskQueueCreate(uint32_t work_mode, uint32_t completion_mode,
                                                      KraitTaskQueueHandle* out_queue);
KRAIT_DLLEXPORT KRAIT_MS_ABI void XTaskQueueCloseHandle(KraitTaskQueueHandle queue);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XTaskQueueSubmitCallback(KraitTaskQueueHandle queue, uint32_t port, void* context,
                                                              KraitTaskQueueCallback callback);
KRAIT_DLLEXPORT KRAIT_MS_ABI uint32_t XTaskQueueDispatch(KraitTaskQueueHandle queue, uint32_t port,
                                                         uint32_t timeout_ms);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XAsyncGetStatus(struct KraitAsyncBlock* async, uint32_t wait);

KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XUserAddAsync(uint32_t options, struct KraitAsyncBlock* async);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XUserAddResult(struct KraitAsyncBlock* async, KraitUserHandle* out_user);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XUserGetId(KraitUserHandle user, uint64_t* out_xuid);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XUserGetGamertag(KraitUserHandle user, char* buffer, uint64_t buffer_size,
                                                      uint64_t* out_used);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XUserGetState(KraitUserHandle user, uint32_t* out_state);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XUserGetLocale(KraitUserHandle user, char* buffer, uint64_t buffer_size,
                                                    uint64_t* out_used);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XUserGetTokenAndSignatureAsync(KraitUserHandle user, const char* http_method,
                                                                    const char* url, struct KraitAsyncBlock* async);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XUserGetTokenAndSignatureResult(struct KraitAsyncBlock* async, char* token_buf,
                                                                     uint64_t token_buf_size, uint64_t* out_used);
KRAIT_DLLEXPORT KRAIT_MS_ABI void XUserCloseHandle(KraitUserHandle user);

KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XGameSaveInitializeProvider(KraitUserHandle user, const char* scid,
                                                                 uint32_t sync_on_demand,
                                                                 KraitGameSaveProviderHandle* out_provider);
KRAIT_DLLEXPORT KRAIT_MS_ABI void XGameSaveCloseProvider(KraitGameSaveProviderHandle provider);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XGameSaveCreateContainer(KraitGameSaveProviderHandle provider, const char* name,
                                                              KraitGameSaveContainerHandle* out_container);
KRAIT_DLLEXPORT KRAIT_MS_ABI void XGameSaveCloseContainer(KraitGameSaveContainerHandle container);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XGameSaveCreateUpdate(KraitGameSaveContainerHandle container,
                                                           const char* display_name,
                                                           KraitGameSaveUpdateHandle* out_update);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XGameSaveSubmitBlobWrite(KraitGameSaveUpdateHandle update, const char* blob_name,
                                                              const uint8_t* data, uint64_t size);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XGameSaveSubmitBlobDelete(KraitGameSaveUpdateHandle update, const char* blob_name);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XGameSaveSubmitUpdate(KraitGameSaveUpdateHandle update);
KRAIT_DLLEXPORT KRAIT_MS_ABI void XGameSaveCloseUpdate(KraitGameSaveUpdateHandle update);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XGameSaveReadBlobData(KraitGameSaveContainerHandle container,
                                                           const char* blob_name, uint8_t* buffer, uint64_t buffer_size,
                                                           uint64_t* out_read);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XGameSaveGetRemainingQuota(KraitGameSaveProviderHandle provider,
                                                                int64_t* out_remaining_bytes);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XGameSaveEnumerateContainerInfo(KraitGameSaveProviderHandle provider,
                                                                     const char* prefix,
                                                                     struct KraitGameSaveContainerInfo* out_items,
                                                                     uint32_t max_items, uint32_t* out_count);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XGameSaveEnumerateBlobInfo(KraitGameSaveContainerHandle container,
                                                                const char* prefix,
                                                                struct KraitGameSaveBlobInfo* out_items,
                                                                uint32_t max_items, uint32_t* out_count);

KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XStoreCreateContext(KraitUserHandle user, KraitStoreContextHandle* out_context);
KRAIT_DLLEXPORT KRAIT_MS_ABI void XStoreCloseContext(KraitStoreContextHandle context);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XStoreQueryGameLicenseAsync(KraitStoreContextHandle context,
                                                                 struct KraitAsyncBlock* async);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XStoreQueryGameLicenseResult(struct KraitAsyncBlock* async,
                                                                  struct KraitStoreLicense* out_license);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XStoreEnumerateProductsAsync(KraitStoreContextHandle context,
                                                                  struct KraitAsyncBlock* async);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XStoreEnumerateProductsResult(struct KraitAsyncBlock* async,
                                                                   struct KraitStoreProductInfo* out_items,
                                                                   uint32_t max_items, uint32_t* out_count);

KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t XNetworkingGetConnectivityHint(struct KraitConnectivityHint* out_hint);

#ifdef __cplusplus
}
#endif

#endif /* KRAIT_XGAMERUNTIME_HPP */

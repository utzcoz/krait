// SPDX-License-Identifier: GPL-3.0-only
#ifndef KRAIT_XCURL_HPP
#define KRAIT_XCURL_HPP

#include <cstdint>

#include "krait_pe_abi.h"

#ifdef __cplusplus
extern "C" {
#endif

typedef void* KraitCurlHandle;
typedef uint64_t(KRAIT_MS_ABI* KraitCurlWriteFn)(const char* ptr, uint64_t size, uint64_t nmemb, void* userdata);

enum KraitCurlOpt {
    KRAIT_CURLOPT_URL = 10002,
    KRAIT_CURLOPT_WRITEDATA = 10001,
    KRAIT_CURLOPT_WRITEFUNCTION = 20011,
    KRAIT_CURLOPT_TIMEOUT_MS = 155,
    KRAIT_CURLOPT_SSL_VERIFYPEER = 64,
};

enum KraitCurlInfo {
    KRAIT_CURLINFO_RESPONSE_CODE = 0x200002,
};

KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t KraitCurlGlobalInit(uint64_t flags);
KRAIT_DLLEXPORT KRAIT_MS_ABI void KraitCurlGlobalCleanup(void);
KRAIT_DLLEXPORT KRAIT_MS_ABI KraitCurlHandle KraitCurlEasyInit(void);
KRAIT_DLLEXPORT KRAIT_MS_ABI void KraitCurlEasyCleanup(KraitCurlHandle handle);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t KraitCurlEasySetOptPtr(KraitCurlHandle handle, int32_t opt, void* value);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t KraitCurlEasySetOptLong(KraitCurlHandle handle, int32_t opt, int64_t value);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t KraitCurlEasyPerform(KraitCurlHandle handle);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t KraitCurlEasyGetInfoLong(KraitCurlHandle handle, int32_t info, int64_t* out_value);
KRAIT_DLLEXPORT KRAIT_MS_ABI int32_t KraitCurlProbeTlsContext(void);

#ifdef __cplusplus
}
#endif

#endif /* KRAIT_XCURL_HPP */

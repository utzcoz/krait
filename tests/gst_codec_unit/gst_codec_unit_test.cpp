// SPDX-License-Identifier: GPL-3.0-only

#include <cassert>
#include <cstdio>
#include <cstring>
#include <dlfcn.h>

namespace {

struct KraitGstPluginDesc {
    int major_version;
    int minor_version;
    const char* name;
    const char* description;
    int (*plugin_init)(void* plugin);
    const char* version;
    const char* license;
    const char* source;
    const char* package;
    const char* origin;
    const char* release_datetime;
    void* _gst_reserved[4];
};

using GetDescFn = const KraitGstPluginDesc* (*)();
using RegisterFn = void (*)();
using SelfTestFn = int (*)();

} // namespace

int main() {
    void* handle = dlopen(KRAIT_GST_PLUGIN_PATH, RTLD_NOW | RTLD_LOCAL);
    if (!handle) {
        std::fprintf(stderr, "dlopen(%s) failed: %s\n", KRAIT_GST_PLUGIN_PATH, dlerror());
        return 1;
    }

    auto get_desc = reinterpret_cast<GetDescFn>(dlsym(handle, "gst_plugin_kraitavdec_get_desc"));
    if (!get_desc) {
        std::fprintf(stderr, "missing gst_plugin_kraitavdec_get_desc: %s\n", dlerror());
        dlclose(handle);
        return 2;
    }

    const KraitGstPluginDesc* desc = get_desc();
    assert(desc != nullptr);
    assert(desc->major_version == 1);
    assert(desc->minor_version == 14);
    assert(desc->name != nullptr && std::strcmp(desc->name, "kraitavdec") == 0);
    assert(desc->license != nullptr && std::strcmp(desc->license, "GPL") == 0);
    assert(desc->plugin_init != nullptr);

    auto reg_fn = reinterpret_cast<RegisterFn>(dlsym(handle, "gst_plugin_kraitavdec_register"));
    assert(reg_fn != nullptr);

    auto self_test = reinterpret_cast<SelfTestFn>(dlsym(handle, "krait_avdec_self_test"));
    assert(self_test != nullptr);

    const int rc = self_test();
    if (rc != 0) {
        std::fprintf(stderr, "krait_avdec_self_test() failed with code %d\n", rc);
        dlclose(handle);
        return 3;
    }

    dlclose(handle);
    std::printf("gst_codec_unit_test passed\n");
    return 0;
}

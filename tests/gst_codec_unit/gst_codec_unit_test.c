// SPDX-License-Identifier: GPL-3.0-only

#include <dlfcn.h>
#include <stdio.h>
#include <string.h>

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

typedef const struct KraitGstPluginDesc* (*GetDescFn)(void);
typedef void (*RegisterFn)(void);
typedef int (*SelfTestFn)(void);

int main(void) {
    void* handle = dlopen(KRAIT_GST_PLUGIN_PATH, RTLD_NOW | RTLD_LOCAL);
    if (!handle) {
        fprintf(stderr, "dlopen(%s) failed: %s\n", KRAIT_GST_PLUGIN_PATH, dlerror());
        return 1;
    }

    void* sym_desc = dlsym(handle, "gst_plugin_kraitavdec_get_desc");
    if (!sym_desc) {
        fprintf(stderr, "missing gst_plugin_kraitavdec_get_desc: %s\n", dlerror());
        dlclose(handle);
        return 2;
    }

    GetDescFn get_desc = NULL;
    memcpy(&get_desc, &sym_desc, sizeof(get_desc));

    const struct KraitGstPluginDesc* desc = get_desc();
    if (!desc || desc->major_version != 1 || desc->minor_version != 14 || !desc->name ||
        strcmp(desc->name, "kraitavdec") != 0 || !desc->license || strcmp(desc->license, "GPL") != 0 ||
        !desc->plugin_init) {
        fprintf(stderr, "invalid plugin descriptor returned by gst_plugin_kraitavdec_get_desc\n");
        dlclose(handle);
        return 3;
    }

    void* sym_reg = dlsym(handle, "gst_plugin_kraitavdec_register");
    RegisterFn reg_fn = NULL;
    memcpy(&reg_fn, &sym_reg, sizeof(reg_fn));
    if (!reg_fn) {
        fprintf(stderr, "missing gst_plugin_kraitavdec_register: %s\n", dlerror());
        dlclose(handle);
        return 4;
    }

    void* sym_self_test = dlsym(handle, "krait_avdec_self_test");
    SelfTestFn self_test = NULL;
    memcpy(&self_test, &sym_self_test, sizeof(self_test));
    if (!self_test) {
        fprintf(stderr, "missing krait_avdec_self_test: %s\n", dlerror());
        dlclose(handle);
        return 5;
    }

    const int rc = self_test();
    if (rc != 0) {
        fprintf(stderr, "krait_avdec_self_test() failed with code %d\n", rc);
        dlclose(handle);
        return 6;
    }

    dlclose(handle);
    printf("gst_codec_unit_test passed\n");
    return 0;
}

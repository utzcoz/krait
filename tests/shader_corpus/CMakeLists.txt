# SPDX-License-Identifier: GPL-3.0-only

add_executable(shader_corpus_test shader_corpus_test.cpp)
target_link_libraries(shader_corpus_test PRIVATE
    krait_test_support
    krait_rdna2_shader
    krait_d3d12_xs
    krait_xg_xs
    krait_pe_loader
    krait_xmem
    krait_kernelx
    krait_telemetry
    Vulkan::Vulkan
    OpenSSL::Crypto
    Threads::Threads
)
add_test(
    NAME shader_corpus_test
    COMMAND shader_corpus_test
        "${KRAIT_RUN_BIN}"
        "$<TARGET_FILE:krait-shader-bake>"
)

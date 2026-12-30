# SPDX-License-Identifier: GPL-3.0-only
cmake_minimum_required(VERSION 3.22)
project(krait LANGUAGES C CXX)

set(CMAKE_C_STANDARD 11)
set(CMAKE_C_STANDARD_REQUIRED ON)
set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_EXPORT_COMPILE_COMMANDS ON)

add_compile_options(-Wall -Wextra -Wpedantic)

if(UNIX AND CMAKE_SYSTEM_PROCESSOR MATCHES "^(x86_64|AMD64)$")
    if(CMAKE_CXX_COMPILER_ID MATCHES "GNU|Clang")
        add_compile_options(-fcf-protection=none)
    endif()
    if(CMAKE_CXX_COMPILER_ID STREQUAL "GNU")
        add_compile_options(-maccumulate-outgoing-args)
    endif()
endif()

find_package(Vulkan REQUIRED)
find_package(Threads REQUIRED)
find_package(OpenSSL REQUIRED)
find_package(ZLIB REQUIRED)
find_package(PkgConfig REQUIRED)
pkg_check_modules(AVCODEC REQUIRED IMPORTED_TARGET libavcodec)
pkg_check_modules(AVUTIL REQUIRED IMPORTED_TARGET libavutil)
pkg_check_modules(OPUS REQUIRED IMPORTED_TARGET opus)
enable_testing()

find_program(KRAIT_CLANG_PE NAMES clang-22 clang-21 clang-20 clang-19 clang-18 clang PATHS /usr/bin NO_DEFAULT_PATH)
if(NOT KRAIT_CLANG_PE)
    find_program(KRAIT_CLANG_PE NAMES clang-22 clang-21 clang-20 clang-19 clang-18 clang)
endif()

find_program(KRAIT_DLLTOOL NAMES llvm-dlltool-22 llvm-dlltool-21 llvm-dlltool-20 llvm-dlltool-19 llvm-dlltool-18 llvm-dlltool PATHS /usr/bin NO_DEFAULT_PATH)
if(NOT KRAIT_DLLTOOL)
    find_program(KRAIT_DLLTOOL NAMES llvm-dlltool-22 llvm-dlltool-21 llvm-dlltool-20 llvm-dlltool-19 llvm-dlltool-18 llvm-dlltool)
endif()

find_program(KRAIT_LLD_LINK NAMES lld-link-22 lld-link-21 lld-link-20 lld-link-19 lld-link-18 lld-link PATHS /usr/bin NO_DEFAULT_PATH)
if(NOT KRAIT_LLD_LINK)
    find_program(KRAIT_LLD_LINK NAMES lld-link-22 lld-link-21 lld-link-20 lld-link-19 lld-link-18 lld-link)
endif()

set(KRAIT_INSPECT_BIN "${CMAKE_SOURCE_DIR}/target/debug/krait-inspect" CACHE FILEPATH "Path to krait-inspect binary")
set(KRAIT_RUN_BIN "${CMAKE_SOURCE_DIR}/target/debug/krait-run" CACHE FILEPATH "Path to krait-run binary")
set(KRAIT_BAKE_BIN "${CMAKE_BINARY_DIR}/shaders/rdna2-spirv/krait-shader-bake" CACHE FILEPATH "Path to krait-shader-bake binary")

add_library(krait_abi INTERFACE)
target_include_directories(krait_abi INTERFACE "${CMAKE_SOURCE_DIR}/include")

add_library(krait_test_support INTERFACE)
target_include_directories(krait_test_support INTERFACE "${CMAKE_SOURCE_DIR}/tests/common")

add_library(krait_xmem STATIC
    dlls/xmem/src/xmem.cpp
)
target_include_directories(krait_xmem PUBLIC
    "${CMAKE_SOURCE_DIR}/dlls/xmem/include"
)
target_link_libraries(krait_xmem PUBLIC krait_abi Threads::Threads)

add_library(krait_kernelx STATIC
    dlls/kernelx/src/log.cpp
    dlls/kernelx/src/kernelx.cpp
)
target_include_directories(krait_kernelx PUBLIC
    "${CMAKE_SOURCE_DIR}/dlls/kernelx/include"
)
target_link_libraries(krait_kernelx PUBLIC krait_abi krait_xmem Threads::Threads)

add_library(krait_telemetry STATIC
    dlls/etwplus/src/etwplus.cpp
    dlls/pixevt/src/pixevt.cpp
)
target_include_directories(krait_telemetry PUBLIC
    "${CMAKE_SOURCE_DIR}/dlls/pixevt/include"
)
target_link_libraries(krait_telemetry PUBLIC krait_abi Threads::Threads)

add_library(krait_xgameruntime STATIC
    dlls/xgameruntime/src/xgameruntime.cpp
)
target_include_directories(krait_xgameruntime PUBLIC
    "${CMAKE_SOURCE_DIR}/dlls/xgameruntime/include"
)
target_link_libraries(krait_xgameruntime PUBLIC krait_abi Threads::Threads)

add_library(krait_xcurl STATIC
    dlls/xcurl/src/xcurl.cpp
)
target_include_directories(krait_xcurl PUBLIC
    "${CMAKE_SOURCE_DIR}/dlls/xcurl/include"
)
target_link_libraries(krait_xcurl PUBLIC krait_abi OpenSSL::SSL OpenSSL::Crypto)

add_library(krait_gameinput STATIC
    dlls/gameinput_x/src/gameinput.cpp
)
target_include_directories(krait_gameinput PUBLIC
    "${CMAKE_SOURCE_DIR}/dlls/gameinput_x/include"
)
target_link_libraries(krait_gameinput PUBLIC krait_abi Threads::Threads ${CMAKE_DL_LIBS})

set(KRAIT_GEN_SHADER_DIR "${CMAKE_BINARY_DIR}/generated_shaders")
file(MAKE_DIRECTORY "${KRAIT_GEN_SHADER_DIR}")

function(krait_compile_glsl_header TARGET_NAME INPUT_SRC STAGE HEADER_NAME SYMBOL_NAME)
    set(SPV_OUT "${KRAIT_GEN_SHADER_DIR}/${HEADER_NAME}.spv")
    set(HPP_OUT "${KRAIT_GEN_SHADER_DIR}/${HEADER_NAME}.hpp")
    add_custom_command(
        OUTPUT "${SPV_OUT}" "${HPP_OUT}"
        COMMAND "${Vulkan_GLSLANG_VALIDATOR_EXECUTABLE}" -V --target-env vulkan1.3 -S "${STAGE}" "${INPUT_SRC}" -o "${SPV_OUT}"
        COMMAND spirv-val --target-env vulkan1.3 "${SPV_OUT}"
        COMMAND python3 "${CMAKE_SOURCE_DIR}/scripts/bin_to_header.py" "${SPV_OUT}" "${HPP_OUT}" "${SYMBOL_NAME}"
        DEPENDS "${INPUT_SRC}" "${CMAKE_SOURCE_DIR}/scripts/bin_to_header.py"
        VERBATIM
    )
    add_custom_target("${TARGET_NAME}" DEPENDS "${HPP_OUT}")
endfunction()

krait_compile_glsl_header(krait_xg_detile_spv
    "${CMAKE_SOURCE_DIR}/dlls/xg_xs/shaders/xg_detile.comp"
    comp
    "xg_detile_spv"
    "kXgDetileSpv"
)

krait_compile_glsl_header(krait_present_vert_spv
    "${CMAKE_SOURCE_DIR}/dlls/d3d12_xs/shaders/present_quad.vert"
    vert
    "present_quad_vert_spv"
    "kPresentQuadVertSpv"
)

krait_compile_glsl_header(krait_present_frag_spv
    "${CMAKE_SOURCE_DIR}/dlls/d3d12_xs/shaders/present_quad.frag"
    frag
    "present_quad_frag_spv"
    "kPresentQuadFragSpv"
)

add_library(krait_xg_xs STATIC
    dlls/xg_xs/src/addrlib_gfx10.cpp
    dlls/xg_xs/src/xg_xs.cpp
)
add_dependencies(krait_xg_xs krait_xg_detile_spv)
target_include_directories(krait_xg_xs PUBLIC
    "${CMAKE_SOURCE_DIR}/dlls/xg_xs/include"
    "${KRAIT_GEN_SHADER_DIR}"
)
target_link_libraries(krait_xg_xs PUBLIC krait_abi Vulkan::Vulkan)

add_library(krait_d3d12_xs STATIC
    dlls/d3d12_xs/src/uma_manager.cpp
    dlls/d3d12_xs/src/d3d12_xs.cpp
)
add_dependencies(krait_d3d12_xs krait_present_vert_spv krait_present_frag_spv)
target_include_directories(krait_d3d12_xs PUBLIC
    "${CMAKE_SOURCE_DIR}/dlls/d3d12_xs/include"
    "${KRAIT_GEN_SHADER_DIR}"
)
target_link_libraries(krait_d3d12_xs PUBLIC
    krait_abi
    krait_xmem
    krait_kernelx
    krait_telemetry
    krait_xg_xs
    Vulkan::Vulkan
    Threads::Threads
)

add_library(krait_rdna2_shader STATIC
    shaders/rdna2-spirv/src/container.cpp
    shaders/rdna2-spirv/src/disk_cache.cpp
    shaders/rdna2-spirv/src/gfx10_isa.cpp
    shaders/rdna2-spirv/src/hlsl_lifter.cpp
    shaders/rdna2-spirv/src/ssa_ir.cpp
    shaders/rdna2-spirv/src/spirv_emit.cpp
    shaders/rdna2-spirv/src/pipeline.cpp
)
target_include_directories(krait_rdna2_shader PUBLIC
    "${CMAKE_SOURCE_DIR}/shaders/rdna2-spirv/include"
    "${CMAKE_SOURCE_DIR}/vkd3d-patches/include"
)
target_link_libraries(krait_rdna2_shader PUBLIC
    krait_abi
    krait_d3d12_xs
    OpenSSL::Crypto
    Threads::Threads
    ${CMAKE_DL_LIBS}
)

add_executable(krait-shader-bake
    shaders/rdna2-spirv/src/bake_main.cpp
)
set_target_properties(krait-shader-bake PROPERTIES RUNTIME_OUTPUT_DIRECTORY "${CMAKE_BINARY_DIR}/shaders/rdna2-spirv")
target_link_libraries(krait-shader-bake PRIVATE krait_rdna2_shader)

krait_compile_glsl_header(krait_bcpack_decode_spv
    "${CMAKE_SOURCE_DIR}/dlls/dstorage_xs/shaders/bcpack_decode.comp"
    comp
    "bcpack_decode_spv"
    "kBcpackDecodeSpv"
)

add_library(krait_dstorage_xs STATIC
    dlls/dstorage_xs/src/bcpack_codec.cpp
    dlls/dstorage_xs/src/io_uring_backend.cpp
    dlls/dstorage_xs/src/dstorage_xs.cpp
)
add_dependencies(krait_dstorage_xs krait_bcpack_decode_spv)
target_include_directories(krait_dstorage_xs PUBLIC
    "${CMAKE_SOURCE_DIR}/dlls/dstorage_xs/include"
    "${KRAIT_GEN_SHADER_DIR}"
)
target_link_libraries(krait_dstorage_xs PUBLIC
    krait_abi
    krait_xmem
    krait_xg_xs
    krait_d3d12_xs
    Vulkan::Vulkan
    ZLIB::ZLIB
    Threads::Threads
)

add_library(krait_xaudio2_x STATIC
    dlls/xaudio2_x/src/xma2_decoder.cpp
    dlls/xaudio2_x/src/opus_decoder.cpp
    dlls/xaudio2_x/src/xaudio2_x.cpp
)
target_include_directories(krait_xaudio2_x PUBLIC
    "${CMAKE_SOURCE_DIR}/dlls/xaudio2_x/include"
)
target_link_libraries(krait_xaudio2_x PUBLIC
    krait_abi
    PkgConfig::AVCODEC
    PkgConfig::AVUTIL
    PkgConfig::OPUS
    Threads::Threads
)

add_library(krait_pe_loader STATIC
    runtime/pe_loader/src/pe_loader.cpp
    runtime/pe_loader/src/crash_handler.cpp
)
target_include_directories(krait_pe_loader PUBLIC
    "${CMAKE_SOURCE_DIR}/runtime/pe_loader/include"
)
target_link_libraries(krait_pe_loader PUBLIC krait_abi krait_xmem krait_telemetry)

add_executable(krait-host
    runtime/pe_loader/src/main.cpp
)
set_target_properties(krait-host PROPERTIES RUNTIME_OUTPUT_DIRECTORY "${CMAKE_BINARY_DIR}/runtime/pe_loader")
target_link_libraries(krait-host PRIVATE
    krait_pe_loader
    krait_kernelx
    krait_xmem
    krait_telemetry
    krait_xgameruntime
    krait_xcurl
    krait_gameinput
    krait_xg_xs
    krait_d3d12_xs
    krait_dstorage_xs
    krait_xaudio2_x
)

pkg_get_variable(KRAIT_AVCODEC_LIBDIR libavcodec libdir)
pkg_get_variable(KRAIT_AVUTIL_LIBDIR libavutil libdir)

add_library(krait_gst_avdec SHARED
    runtime/gst_codec/krait_gst_avdec.c
)
set_target_properties(krait_gst_avdec PROPERTIES
    PREFIX "libgst"
    OUTPUT_NAME "kraitavdec"
    LIBRARY_OUTPUT_DIRECTORY "${CMAKE_BINARY_DIR}/gst_plugins"
    C_VISIBILITY_PRESET hidden
)
target_include_directories(krait_gst_avdec PRIVATE
    ${AVCODEC_INCLUDE_DIRS}
    ${AVUTIL_INCLUDE_DIRS}
)
target_compile_definitions(krait_gst_avdec PRIVATE
    KRAIT_HOST_AVCODEC_LIBDIR="${KRAIT_AVCODEC_LIBDIR}"
    KRAIT_HOST_AVUTIL_LIBDIR="${KRAIT_AVUTIL_LIBDIR}"
)
target_link_libraries(krait_gst_avdec PRIVATE
    Threads::Threads
    ${CMAKE_DL_LIBS}
)

add_executable(gst_codec_unit_test
    tests/gst_codec_unit/gst_codec_unit_test.cpp
)
target_link_libraries(gst_codec_unit_test PRIVATE ${CMAKE_DL_LIBS})
target_compile_definitions(gst_codec_unit_test PRIVATE
    KRAIT_GST_PLUGIN_PATH="$<TARGET_FILE:krait_gst_avdec>"
)
add_dependencies(gst_codec_unit_test krait_gst_avdec)
add_test(NAME gst_codec_unit_test COMMAND gst_codec_unit_test)
set_tests_properties(gst_codec_unit_test PROPERTIES
    ENVIRONMENT "LD_LIBRARY_PATH=/nonexistent/krait_gst_iso"
)

add_subdirectory(dlls/pe_shims)
add_subdirectory(tests/pe_subsystem)
add_subdirectory(tests/pe_loader_unit)
add_subdirectory(tests/kernelx_unit)
add_subdirectory(tests/gdk_unit)
add_subdirectory(tests/d3d12x_smoke)
add_subdirectory(tests/shader_corpus)
add_subdirectory(tests/dstorage_bench)
add_subdirectory(tests/audio_xma2_opus)
add_subdirectory(tests/scarlett_e2e)

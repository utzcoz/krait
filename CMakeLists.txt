# SPDX-License-Identifier: GPL-3.0-only
cmake_minimum_required(VERSION 3.22)
project(krait LANGUAGES C)

set(CMAKE_C_STANDARD 11)
set(CMAKE_C_STANDARD_REQUIRED ON)
set(CMAKE_EXPORT_COMPILE_COMMANDS ON)

add_compile_options(-Wall -Wextra -Wpedantic)

find_package(Threads REQUIRED)
find_package(PkgConfig REQUIRED)
find_package(Python3 COMPONENTS Interpreter REQUIRED)
pkg_check_modules(AVCODEC REQUIRED IMPORTED_TARGET libavcodec)
pkg_check_modules(AVUTIL REQUIRED IMPORTED_TARGET libavutil)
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

find_program(KRAIT_HOST_CXX NAMES c++ g++ clang++)
if(NOT KRAIT_HOST_CXX)
    message(FATAL_ERROR "C++ compiler (KRAIT_HOST_CXX) not found; install g++ or clang++")
endif()

set(KRAIT_INSPECT_BIN "${CMAKE_SOURCE_DIR}/target/debug/krait-inspect" CACHE FILEPATH "Path to krait-inspect binary")
set(KRAIT_RUN_BIN "${CMAKE_SOURCE_DIR}/target/debug/krait-run" CACHE FILEPATH "Path to krait-run binary")
set(KRAIT_HOST_BIN "${CMAKE_SOURCE_DIR}/target/debug/krait-host" CACHE FILEPATH "Path to krait-host binary")
set(KRAIT_BAKE_BIN "${CMAKE_SOURCE_DIR}/target/debug/krait-shader-bake" CACHE FILEPATH "Path to krait-shader-bake binary")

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
    tests/gst_codec_unit/gst_codec_unit_test.c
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

add_executable(dstorage_gdeflate_unit_test
    tests/dstorage_gdeflate_unit/dstorage_gdeflate_unit_test.c
)
target_compile_options(dstorage_gdeflate_unit_test PRIVATE -Wno-pedantic)
add_test(NAME dstorage_gdeflate_unit_test COMMAND dstorage_gdeflate_unit_test)

add_executable(appmodel_winrt_unit_test
    tests/appmodel_winrt_unit/appmodel_winrt_unit_test.c
)
target_compile_options(appmodel_winrt_unit_test PRIVATE -Wno-pedantic)
add_test(NAME appmodel_winrt_unit_test COMMAND appmodel_winrt_unit_test)

add_executable(xblstorage_winrt_unit_test
    tests/appmodel_winrt_unit/xblstorage_winrt_test.c
)
target_compile_options(xblstorage_winrt_unit_test PRIVATE -Wno-pedantic)
add_test(NAME xblstorage_winrt_unit_test COMMAND xblstorage_winrt_unit_test)

add_subdirectory(dlls/pe_shims)
add_subdirectory(tests/pe_subsystem)
add_subdirectory(tests/gdk_unit)
add_subdirectory(tests/d3d12x_smoke)
add_subdirectory(tests/dstorage_bench)
add_subdirectory(tests/scarlett_e2e)

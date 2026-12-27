# SPDX-License-Identifier: GPL-3.0-only
cmake_minimum_required(VERSION 3.22)
project(krait LANGUAGES C CXX)

set(CMAKE_C_STANDARD 11)
set(CMAKE_C_STANDARD_REQUIRED ON)
set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_EXPORT_COMPILE_COMMANDS ON)

add_compile_options(-Wall -Wextra -Wpedantic)

find_package(Vulkan REQUIRED)
find_package(Threads REQUIRED)
find_package(OpenSSL REQUIRED)
enable_testing()

find_program(KRAIT_CLANG_PE NAMES clang-22 clang PATHS /usr/bin NO_DEFAULT_PATH)
if(NOT KRAIT_CLANG_PE)
    find_program(KRAIT_CLANG_PE NAMES clang-22 clang)
endif()

find_program(KRAIT_DLLTOOL NAMES llvm-dlltool-22 llvm-dlltool PATHS /usr/bin NO_DEFAULT_PATH)
if(NOT KRAIT_DLLTOOL)
    find_program(KRAIT_DLLTOOL NAMES llvm-dlltool-22 llvm-dlltool)
endif()

find_program(KRAIT_LLD_LINK NAMES lld-link-22 lld-link PATHS /usr/bin NO_DEFAULT_PATH)
if(NOT KRAIT_LLD_LINK)
    find_program(KRAIT_LLD_LINK NAMES lld-link-22 lld-link)
endif()

set(KRAIT_INSPECT_BIN "${CMAKE_SOURCE_DIR}/target/debug/krait-inspect" CACHE FILEPATH "Path to krait-inspect binary")
set(KRAIT_RUN_BIN "${CMAKE_SOURCE_DIR}/target/debug/krait-run" CACHE FILEPATH "Path to krait-run binary")

add_library(krait_abi INTERFACE)
target_include_directories(krait_abi INTERFACE "${CMAKE_SOURCE_DIR}/include")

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
target_link_libraries(krait_gameinput PUBLIC krait_abi Threads::Threads)

add_library(krait_pe_loader STATIC
    runtime/pe_loader/src/pe_loader.cpp
)
target_include_directories(krait_pe_loader PUBLIC
    "${CMAKE_SOURCE_DIR}/runtime/pe_loader/include"
)
target_link_libraries(krait_pe_loader PUBLIC krait_abi)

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
)

add_subdirectory(tests/pe_subsystem)
add_subdirectory(tests/kernelx_unit)
add_subdirectory(tests/gdk_unit)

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

add_library(krait_abi INTERFACE)
target_include_directories(krait_abi INTERFACE "${CMAKE_SOURCE_DIR}/include")

add_subdirectory(tests/pe_subsystem)

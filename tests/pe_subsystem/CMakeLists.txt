# SPDX-License-Identifier: GPL-3.0-only

if(NOT KRAIT_CLANG_PE OR NOT KRAIT_DLLTOOL OR NOT KRAIT_LLD_LINK)
    message(FATAL_ERROR "PE cross-toolchain missing: clang=${KRAIT_CLANG_PE} dlltool=${KRAIT_DLLTOOL} lld-link=${KRAIT_LLD_LINK}")
endif()

set(KERNELX_DEF "${CMAKE_CURRENT_SOURCE_DIR}/kernelx_import.def")
set(KERNELX_LIB "${CMAKE_CURRENT_BINARY_DIR}/kernelx.lib")
set(TEST_SRC "${CMAKE_CURRENT_SOURCE_DIR}/subsystem_xbox_test.c")
set(TEST_OBJ "${CMAKE_CURRENT_BINARY_DIR}/subsystem_xbox_test.obj")
set(TEST_EXE "${CMAKE_CURRENT_BINARY_DIR}/subsystem_xbox_test.exe")
set(MANIFEST_SRC "${CMAKE_CURRENT_SOURCE_DIR}/MicrosoftGame.config")
set(MANIFEST_DST "${CMAKE_CURRENT_BINARY_DIR}/MicrosoftGame.config")

add_custom_command(
    OUTPUT "${KERNELX_LIB}"
    COMMAND "${KRAIT_DLLTOOL}" -m i386:x86-64 -d "${KERNELX_DEF}" -l "${KERNELX_LIB}"
    DEPENDS "${KERNELX_DEF}"
    COMMENT "Generating kernelx.lib import library"
    VERBATIM
)

add_custom_command(
    OUTPUT "${TEST_OBJ}"
    COMMAND "${KRAIT_CLANG_PE}" --target=x86_64-pc-windows-msvc -ffreestanding -fno-stack-protector -mno-stack-arg-probe -O2 -Wall -Wextra -Werror -c "${TEST_SRC}" -o "${TEST_OBJ}"
    DEPENDS "${TEST_SRC}"
    COMMENT "Compiling freestanding PE32+ object"
    VERBATIM
)

set(SUBSYSTEM_PATCHER "${CMAKE_SOURCE_DIR}/scripts/set_pe_subsystem.py")

add_custom_command(
    OUTPUT "${TEST_EXE}" "${MANIFEST_DST}"
    COMMAND "${KRAIT_LLD_LINK}" /subsystem:windows /entry:XboxEntry /nodefaultlib /machine:x64 "/out:${TEST_EXE}" "${TEST_OBJ}" "${KERNELX_LIB}"
    COMMAND "${Python3_EXECUTABLE}" "${SUBSYSTEM_PATCHER}" "${TEST_EXE}" 14
    COMMAND "${CMAKE_COMMAND}" -E copy_if_different "${MANIFEST_SRC}" "${MANIFEST_DST}"
    DEPENDS "${TEST_OBJ}" "${KERNELX_LIB}" "${MANIFEST_SRC}" "${SUBSYSTEM_PATCHER}"
    COMMENT "Linking IMAGE_SUBSYSTEM_XBOX test executable"
    VERBATIM
)

add_custom_target(subsystem_xbox_test ALL DEPENDS "${TEST_EXE}" "${MANIFEST_DST}")

add_test(
    NAME pe_subsystem_verify
    COMMAND bash "${CMAKE_CURRENT_SOURCE_DIR}/verify_pe_subsystem.sh"
        "${KRAIT_INSPECT_BIN}"
        "${TEST_EXE}"
        "${CMAKE_CURRENT_BINARY_DIR}"
        "${KRAIT_HOST_CXX}"
)

add_test(
    NAME pe_subsystem_execute
    COMMAND bash "${CMAKE_CURRENT_SOURCE_DIR}/verify_pe_execute.sh"
        "${KRAIT_RUN_BIN}"
        "${KRAIT_HOST_BIN}"
        "${TEST_EXE}"
        "${MANIFEST_DST}"
)

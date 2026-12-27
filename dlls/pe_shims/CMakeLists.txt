# SPDX-License-Identifier: GPL-3.0-only

if(NOT KRAIT_CLANG_PE OR NOT KRAIT_DLLTOOL OR NOT KRAIT_LLD_LINK)
    message(FATAL_ERROR "PE cross-toolchain missing: clang=${KRAIT_CLANG_PE} dlltool=${KRAIT_DLLTOOL} lld-link=${KRAIT_LLD_LINK}")
endif()

set(PE_OUT_DIR "${CMAKE_BINARY_DIR}/pe_dlls")
file(MAKE_DIRECTORY "${PE_OUT_DIR}")

set(K32_DEF "${CMAKE_CURRENT_SOURCE_DIR}/kernel32_import.def")
set(K32_LIB "${CMAKE_CURRENT_BINARY_DIR}/kernel32.lib")

add_custom_command(
    OUTPUT "${K32_LIB}"
    COMMAND "${KRAIT_DLLTOOL}" -m i386:x86-64 -d "${K32_DEF}" -l "${K32_LIB}"
    DEPENDS "${K32_DEF}"
    COMMENT "Generating kernel32.lib import library for PE shims"
    VERBATIM
)

function(krait_add_pe_shim SHIM_NAME SRC_FILE DEF_FILE)
    set(OBJ_FILE "${CMAKE_CURRENT_BINARY_DIR}/${SHIM_NAME}.obj")
    set(DLL_FILE "${PE_OUT_DIR}/${SHIM_NAME}.dll")
    set(EXP_LIB "${CMAKE_CURRENT_BINARY_DIR}/${SHIM_NAME}.lib")
    add_custom_command(
        OUTPUT "${OBJ_FILE}"
        COMMAND "${KRAIT_CLANG_PE}" --target=x86_64-pc-windows-msvc
            -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe
            -O2 -Wall -Wextra -Werror
            -c "${SRC_FILE}" -o "${OBJ_FILE}"
        DEPENDS "${SRC_FILE}"
        COMMENT "Compiling freestanding PE32+ shim ${SHIM_NAME}.dll"
        VERBATIM
    )
    add_custom_command(
        OUTPUT "${DLL_FILE}" "${EXP_LIB}"
        COMMAND "${KRAIT_LLD_LINK}" /dll /entry:DllMain /nodefaultlib /machine:x64
            "/def:${DEF_FILE}" "/implib:${EXP_LIB}" "/out:${DLL_FILE}"
            "${OBJ_FILE}" "${K32_LIB}"
        DEPENDS "${OBJ_FILE}" "${DEF_FILE}" "${K32_LIB}"
        COMMENT "Linking PE32+ shim ${SHIM_NAME}.dll"
        VERBATIM
    )
endfunction()

krait_add_pe_shim(xgameruntime
    "${CMAKE_CURRENT_SOURCE_DIR}/xgameruntime_pe.c"
    "${CMAKE_CURRENT_SOURCE_DIR}/xgameruntime.def"
)
krait_add_pe_shim(etwplus
    "${CMAKE_CURRENT_SOURCE_DIR}/etwplus_pe.c"
    "${CMAKE_CURRENT_SOURCE_DIR}/etwplus.def"
)
krait_add_pe_shim(pixevt
    "${CMAKE_CURRENT_SOURCE_DIR}/pixevt_pe.c"
    "${CMAKE_CURRENT_SOURCE_DIR}/pixevt.def"
)

add_custom_target(krait_pe_shims ALL DEPENDS
    "${PE_OUT_DIR}/xgameruntime.dll"
    "${PE_OUT_DIR}/etwplus.dll"
    "${PE_OUT_DIR}/pixevt.dll"
)

add_test(
    NAME pe_shims_verify
    COMMAND bash "${CMAKE_CURRENT_SOURCE_DIR}/verify_pe_shims.sh"
        "${KRAIT_INSPECT_BIN}"
        "${PE_OUT_DIR}"
)

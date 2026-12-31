# SPDX-License-Identifier: GPL-3.0-only

set(SCARLETT_E2E_DEFS
    kernelx
    pixevt
    xg_x
    d3d12_x
    dstorage_x
    xaudio2_x
    xgameruntime
)

set(SCARLETT_E2E_LIBS)
foreach(DEF_NAME IN LISTS SCARLETT_E2E_DEFS)
    set(DEF_FILE "${CMAKE_CURRENT_SOURCE_DIR}/${DEF_NAME}.def")
    set(LIB_FILE "${CMAKE_CURRENT_BINARY_DIR}/${DEF_NAME}.lib")
    add_custom_command(
        OUTPUT "${LIB_FILE}"
        COMMAND "${KRAIT_DLLTOOL}" -m i386:x86-64 -d "${DEF_FILE}" -l "${LIB_FILE}"
        DEPENDS "${DEF_FILE}"
        VERBATIM
    )
    list(APPEND SCARLETT_E2E_LIBS "${LIB_FILE}")
endforeach()

set(SCARLETT_E2E_SRC "${CMAKE_CURRENT_SOURCE_DIR}/scarlett_e2e_pe.c")
set(SCARLETT_E2E_OBJ "${CMAKE_CURRENT_BINARY_DIR}/scarlett_e2e_pe.obj")
set(SCARLETT_E2E_EXE "${CMAKE_CURRENT_BINARY_DIR}/SampleScarlett.exe")
set(SCARLETT_E2E_CFG_SRC "${CMAKE_CURRENT_SOURCE_DIR}/MicrosoftGame.config")
set(SCARLETT_E2E_CFG_DST "${CMAKE_CURRENT_BINARY_DIR}/MicrosoftGame.config")
set(SUBSYSTEM_PATCHER "${CMAKE_SOURCE_DIR}/scripts/set_pe_subsystem.py")

add_custom_command(
    OUTPUT "${SCARLETT_E2E_OBJ}"
    COMMAND "${KRAIT_CLANG_PE}" --target=x86_64-pc-windows-msvc -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe -O2 -Wall -Wextra -Werror -c "${SCARLETT_E2E_SRC}" -o "${SCARLETT_E2E_OBJ}"
    DEPENDS "${SCARLETT_E2E_SRC}"
    VERBATIM
)

add_custom_command(
    OUTPUT "${SCARLETT_E2E_EXE}" "${SCARLETT_E2E_CFG_DST}"
    COMMAND "${KRAIT_LLD_LINK}" /subsystem:windows /entry:ScarlettE2EEntry /nodefaultlib /machine:x64 "/out:${SCARLETT_E2E_EXE}" "${SCARLETT_E2E_OBJ}" ${SCARLETT_E2E_LIBS}
    COMMAND "${Python3_EXECUTABLE}" "${SUBSYSTEM_PATCHER}" "${SCARLETT_E2E_EXE}" 14
    COMMAND "${CMAKE_COMMAND}" -E copy_if_different "${SCARLETT_E2E_CFG_SRC}" "${SCARLETT_E2E_CFG_DST}"
    DEPENDS "${SCARLETT_E2E_OBJ}" ${SCARLETT_E2E_LIBS} "${SCARLETT_E2E_CFG_SRC}" "${SUBSYSTEM_PATCHER}"
    VERBATIM
)

add_custom_target(scarlett_e2e_pe ALL DEPENDS "${SCARLETT_E2E_EXE}" "${SCARLETT_E2E_CFG_DST}")

add_test(
    NAME scarlett_e2e_verify
    COMMAND "${Python3_EXECUTABLE}" -c
        "import json, subprocess, sys; d = json.loads(subprocess.check_output([sys.argv[1], sys.argv[2], '--json'], text=True)); assert d['machine'] == 'AMD64' and d['pe32_plus'] is True and d['subsystem'] == 14 and len(d['imports']) > 0, d"
        "${KRAIT_INSPECT_BIN}" "${SCARLETT_E2E_EXE}"
)

add_test(
    NAME scarlett_e2e_series_x
    COMMAND bash -c "rm -rf \"$1\" && shift && exec \"$@\"" _
        "${CMAKE_BINARY_DIR}/scarlett_e2e_data_x"
        "${KRAIT_RUN_BIN}" "${CMAKE_CURRENT_BINARY_DIR}"
        --runtime=native
        --profile=series-x
        --host-bin "${KRAIT_HOST_BIN}"
        --data-dir "${CMAKE_BINARY_DIR}/scarlett_e2e_data_x"
        --overlay=symlink
        --offline
)

add_test(
    NAME scarlett_e2e_series_s
    COMMAND bash -c "rm -rf \"$1\" && shift && exec \"$@\"" _
        "${CMAKE_BINARY_DIR}/scarlett_e2e_data_s"
        "${KRAIT_RUN_BIN}" "${CMAKE_CURRENT_BINARY_DIR}"
        --runtime=native
        --profile=series-s
        --host-bin "${KRAIT_HOST_BIN}"
        --data-dir "${CMAKE_BINARY_DIR}/scarlett_e2e_data_s"
        --overlay=symlink
        --offline
)

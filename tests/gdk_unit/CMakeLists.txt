# SPDX-License-Identifier: GPL-3.0-only

add_executable(gdk_unit_test gdk_unit_test.cpp)
target_link_libraries(gdk_unit_test PRIVATE
    krait_test_support
    krait_xgameruntime
    krait_xcurl
    krait_gameinput
    Threads::Threads
)
add_test(NAME gdk_unit_test COMMAND gdk_unit_test)

set(XGR_DEF "${CMAKE_CURRENT_SOURCE_DIR}/xgameruntime_import.def")
set(XGR_LIB "${CMAKE_CURRENT_BINARY_DIR}/xgameruntime.lib")
set(GI_DEF "${CMAKE_CURRENT_SOURCE_DIR}/gameinput_import.def")
set(GI_LIB "${CMAKE_CURRENT_BINARY_DIR}/gameinput.lib")
set(GDK_SRC "${CMAKE_CURRENT_SOURCE_DIR}/gdk_pe_test.c")
set(GDK_OBJ "${CMAKE_CURRENT_BINARY_DIR}/gdk_pe_test.obj")
set(GDK_EXE "${CMAKE_CURRENT_BINARY_DIR}/gdk_pe_test.exe")
set(GDK_CFG_SRC "${CMAKE_CURRENT_SOURCE_DIR}/MicrosoftGame.config")
set(GDK_CFG_DST "${CMAKE_CURRENT_BINARY_DIR}/MicrosoftGame.config")
set(SUBSYSTEM_PATCHER "${CMAKE_SOURCE_DIR}/scripts/set_pe_subsystem.py")

add_custom_command(
    OUTPUT "${XGR_LIB}"
    COMMAND "${KRAIT_DLLTOOL}" -m i386:x86-64 -d "${XGR_DEF}" -l "${XGR_LIB}"
    DEPENDS "${XGR_DEF}"
    VERBATIM
)

add_custom_command(
    OUTPUT "${GI_LIB}"
    COMMAND "${KRAIT_DLLTOOL}" -m i386:x86-64 -d "${GI_DEF}" -l "${GI_LIB}"
    DEPENDS "${GI_DEF}"
    VERBATIM
)

add_custom_command(
    OUTPUT "${GDK_OBJ}"
    COMMAND "${KRAIT_CLANG_PE}" --target=x86_64-pc-windows-msvc -ffreestanding -fno-stack-protector -mno-stack-arg-probe -O2 -Wall -Wextra -Werror -c "${GDK_SRC}" -o "${GDK_OBJ}"
    DEPENDS "${GDK_SRC}"
    VERBATIM
)

add_custom_command(
    OUTPUT "${GDK_EXE}" "${GDK_CFG_DST}"
    COMMAND "${KRAIT_LLD_LINK}" /subsystem:windows /entry:XboxGdkEntry /nodefaultlib /machine:x64 "/out:${GDK_EXE}" "${GDK_OBJ}" "${XGR_LIB}" "${GI_LIB}"
    COMMAND python3 "${SUBSYSTEM_PATCHER}" "${GDK_EXE}" 14
    COMMAND "${CMAKE_COMMAND}" -E copy_if_different "${GDK_CFG_SRC}" "${GDK_CFG_DST}"
    DEPENDS "${GDK_OBJ}" "${XGR_LIB}" "${GI_LIB}" "${GDK_CFG_SRC}" "${SUBSYSTEM_PATCHER}"
    VERBATIM
)

add_custom_target(gdk_pe_test ALL DEPENDS "${GDK_EXE}" "${GDK_CFG_DST}")

add_test(
    NAME gdk_pe_execute
    COMMAND "${KRAIT_RUN_BIN}" "${CMAKE_CURRENT_BINARY_DIR}"
        --runtime=native
        --host-bin "$<TARGET_FILE:krait-host>"
        --data-dir "${CMAKE_BINARY_DIR}/gdk_pe_test_data"
        --overlay=symlink
)

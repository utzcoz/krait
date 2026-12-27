# SPDX-License-Identifier: GPL-3.0-only

add_executable(dstorage_unit_test dstorage_unit_test.cpp)
target_link_libraries(dstorage_unit_test PRIVATE
    krait_test_support
    krait_dstorage_xs
    krait_d3d12_xs
    krait_xg_xs
    krait_xmem
    krait_kernelx
    krait_telemetry
    Vulkan::Vulkan
    ZLIB::ZLIB
    Threads::Threads
)
add_test(NAME dstorage_unit_test COMMAND dstorage_unit_test)

set(DS_DEF "${CMAKE_CURRENT_SOURCE_DIR}/dstorage_xs_import.def")
set(DS_LIB "${CMAKE_CURRENT_BINARY_DIR}/dstorage_xs.lib")
set(DS_PE_SRC "${CMAKE_CURRENT_SOURCE_DIR}/dstorage_pe_test.c")
set(DS_PE_OBJ "${CMAKE_CURRENT_BINARY_DIR}/dstorage_pe_test.obj")
set(DS_PE_EXE "${CMAKE_CURRENT_BINARY_DIR}/dstorage_pe_test.exe")
set(DS_CFG_SRC "${CMAKE_CURRENT_SOURCE_DIR}/MicrosoftGame.config")
set(DS_CFG_DST "${CMAKE_CURRENT_BINARY_DIR}/MicrosoftGame.config")
set(SUBSYSTEM_PATCHER "${CMAKE_SOURCE_DIR}/scripts/set_pe_subsystem.py")

add_custom_command(
    OUTPUT "${DS_LIB}"
    COMMAND "${KRAIT_DLLTOOL}" -m i386:x86-64 -d "${DS_DEF}" -l "${DS_LIB}"
    DEPENDS "${DS_DEF}"
    VERBATIM
)

add_custom_command(
    OUTPUT "${DS_PE_OBJ}"
    COMMAND "${KRAIT_CLANG_PE}" --target=x86_64-pc-windows-msvc -ffreestanding -fno-stack-protector -mno-stack-arg-probe -O2 -Wall -Wextra -Werror -c "${DS_PE_SRC}" -o "${DS_PE_OBJ}"
    DEPENDS "${DS_PE_SRC}"
    VERBATIM
)

add_custom_command(
    OUTPUT "${DS_PE_EXE}" "${DS_CFG_DST}"
    COMMAND "${KRAIT_LLD_LINK}" /subsystem:windows /entry:XboxDStorageEntry /nodefaultlib /machine:x64 "/out:${DS_PE_EXE}" "${DS_PE_OBJ}" "${DS_LIB}"
    COMMAND python3 "${SUBSYSTEM_PATCHER}" "${DS_PE_EXE}" 14
    COMMAND "${CMAKE_COMMAND}" -E copy_if_different "${DS_CFG_SRC}" "${DS_CFG_DST}"
    DEPENDS "${DS_PE_OBJ}" "${DS_LIB}" "${DS_CFG_SRC}" "${SUBSYSTEM_PATCHER}"
    VERBATIM
)

add_custom_target(dstorage_pe_test ALL DEPENDS "${DS_PE_EXE}" "${DS_CFG_DST}")

add_test(
    NAME dstorage_pe_execute
    COMMAND "${KRAIT_RUN_BIN}" "${CMAKE_CURRENT_BINARY_DIR}"
        --runtime=native
        --host-bin "$<TARGET_FILE:krait-host>"
        --data-dir "${CMAKE_BINARY_DIR}/dstorage_pe_test_data"
        --overlay=symlink
)

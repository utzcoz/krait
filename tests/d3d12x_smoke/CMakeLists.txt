# SPDX-License-Identifier: GPL-3.0-only

add_executable(d3d12x_unit_test d3d12x_unit_test.cpp)
target_link_libraries(d3d12x_unit_test PRIVATE
    krait_test_support
    krait_d3d12_xs
    krait_xg_xs
    krait_xmem
    krait_kernelx
    krait_telemetry
    Vulkan::Vulkan
    OpenSSL::Crypto
    Threads::Threads
)
add_test(NAME d3d12x_unit_test COMMAND d3d12x_unit_test)

set(D3D12X_DEF "${CMAKE_CURRENT_SOURCE_DIR}/d3d12_xs_import.def")
set(D3D12X_LIB "${CMAKE_CURRENT_BINARY_DIR}/d3d12_xs.lib")
set(XGXS_DEF "${CMAKE_CURRENT_SOURCE_DIR}/xg_xs_import.def")
set(XGXS_LIB "${CMAKE_CURRENT_BINARY_DIR}/xg_xs.lib")
set(D3D12X_PE_SRC "${CMAKE_CURRENT_SOURCE_DIR}/d3d12x_pe_test.c")
set(D3D12X_PE_OBJ "${CMAKE_CURRENT_BINARY_DIR}/d3d12x_pe_test.obj")
set(D3D12X_PE_EXE "${CMAKE_CURRENT_BINARY_DIR}/d3d12x_pe_test.exe")
set(D3D12X_CFG_SRC "${CMAKE_CURRENT_SOURCE_DIR}/MicrosoftGame.config")
set(D3D12X_CFG_DST "${CMAKE_CURRENT_BINARY_DIR}/MicrosoftGame.config")
set(SUBSYSTEM_PATCHER "${CMAKE_SOURCE_DIR}/scripts/set_pe_subsystem.py")

add_custom_command(
    OUTPUT "${D3D12X_LIB}"
    COMMAND "${KRAIT_DLLTOOL}" -m i386:x86-64 -d "${D3D12X_DEF}" -l "${D3D12X_LIB}"
    DEPENDS "${D3D12X_DEF}"
    VERBATIM
)

add_custom_command(
    OUTPUT "${XGXS_LIB}"
    COMMAND "${KRAIT_DLLTOOL}" -m i386:x86-64 -d "${XGXS_DEF}" -l "${XGXS_LIB}"
    DEPENDS "${XGXS_DEF}"
    VERBATIM
)

add_custom_command(
    OUTPUT "${D3D12X_PE_OBJ}"
    COMMAND "${KRAIT_CLANG_PE}" --target=x86_64-pc-windows-msvc -ffreestanding -fno-stack-protector -mno-stack-arg-probe -O2 -Wall -Wextra -Werror -c "${D3D12X_PE_SRC}" -o "${D3D12X_PE_OBJ}"
    DEPENDS "${D3D12X_PE_SRC}"
    VERBATIM
)

add_custom_command(
    OUTPUT "${D3D12X_PE_EXE}" "${D3D12X_CFG_DST}"
    COMMAND "${KRAIT_LLD_LINK}" /subsystem:windows /entry:XboxD3D12XEntry /nodefaultlib /machine:x64 "/out:${D3D12X_PE_EXE}" "${D3D12X_PE_OBJ}" "${D3D12X_LIB}" "${XGXS_LIB}"
    COMMAND python3 "${SUBSYSTEM_PATCHER}" "${D3D12X_PE_EXE}" 14
    COMMAND "${CMAKE_COMMAND}" -E copy_if_different "${D3D12X_CFG_SRC}" "${D3D12X_CFG_DST}"
    DEPENDS "${D3D12X_PE_OBJ}" "${D3D12X_LIB}" "${XGXS_LIB}" "${D3D12X_CFG_SRC}" "${SUBSYSTEM_PATCHER}"
    VERBATIM
)

add_custom_target(d3d12x_pe_test ALL DEPENDS "${D3D12X_PE_EXE}" "${D3D12X_CFG_DST}")

add_test(
    NAME d3d12x_pe_execute
    COMMAND "${KRAIT_RUN_BIN}" "${CMAKE_CURRENT_BINARY_DIR}"
        --runtime=native
        --host-bin "$<TARGET_FILE:krait-host>"
        --data-dir "${CMAKE_BINARY_DIR}/d3d12x_pe_test_data"
        --overlay=symlink
)

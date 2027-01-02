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

set(KRAIT_COMPILED_PE_OBJS "" CACHE INTERNAL "")
set(_KRAIT_SEEN_OBJS)

function(krait_add_pe_shim SHIM_NAME DEF_FILE)
    set(OBJ_FILES)
    foreach(SRC_FILE IN LISTS ARGN)
        get_filename_component(SRC_BASE "${SRC_FILE}" NAME_WE)
        set(OBJ_FILE "${CMAKE_CURRENT_BINARY_DIR}/${SRC_BASE}.obj")
        list(APPEND OBJ_FILES "${OBJ_FILE}")
        list(FIND _KRAIT_SEEN_OBJS "${OBJ_FILE}" _OBJ_IDX)
        if(_OBJ_IDX EQUAL -1)
            list(APPEND _KRAIT_SEEN_OBJS "${OBJ_FILE}")
            set(_KRAIT_SEEN_OBJS "${_KRAIT_SEEN_OBJS}" PARENT_SCOPE)
            add_custom_command(
                OUTPUT "${OBJ_FILE}"
                COMMAND "${KRAIT_CLANG_PE}" --target=x86_64-pc-windows-msvc
                    -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe
                    -O2 -Wall -Wextra -Werror
                    -c "${SRC_FILE}" -o "${OBJ_FILE}"
                DEPENDS "${SRC_FILE}" "${CMAKE_CURRENT_SOURCE_DIR}/krait_async_pe.h"
                    "${CMAKE_CURRENT_SOURCE_DIR}/krait_gdeflate_pe.h"
                    "${CMAKE_CURRENT_SOURCE_DIR}/krait_winhttp_decompress_pe.h"
                COMMENT "Compiling freestanding PE32+ shim object ${SRC_BASE}.obj"
                VERBATIM
            )
        endif()
    endforeach()
    set(DLL_FILE "${PE_OUT_DIR}/${SHIM_NAME}.dll")
    set(EXP_LIB "${CMAKE_CURRENT_BINARY_DIR}/${SHIM_NAME}.lib")
    add_custom_command(
        OUTPUT "${DLL_FILE}" "${EXP_LIB}"
        COMMAND "${KRAIT_LLD_LINK}" /dll /entry:DllMain /nodefaultlib /machine:x64
            "/def:${DEF_FILE}" "/implib:${EXP_LIB}" "/out:${DLL_FILE}"
            ${OBJ_FILES} "${K32_LIB}"
        DEPENDS ${OBJ_FILES} "${DEF_FILE}" "${K32_LIB}"
        COMMENT "Linking PE32+ shim ${SHIM_NAME}.dll"
        VERBATIM
    )
endfunction()

krait_add_pe_shim(xgameruntime
    "${CMAKE_CURRENT_SOURCE_DIR}/xgameruntime.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/xgameruntime_pe.c"
    "${CMAKE_CURRENT_SOURCE_DIR}/xgameruntime_ext_pe.c"
)
krait_add_pe_shim(etwplus
    "${CMAKE_CURRENT_SOURCE_DIR}/etwplus.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/etwplus_pe.c"
)
krait_add_pe_shim(pixevt
    "${CMAKE_CURRENT_SOURCE_DIR}/pixevt.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/pixevt_pe.c"
)
krait_add_pe_shim(WinPixEventRuntime
    "${CMAKE_CURRENT_SOURCE_DIR}/WinPixEventRuntime.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/pixevt_pe.c"
)
krait_add_pe_shim(GameInput
    "${CMAKE_CURRENT_SOURCE_DIR}/GameInput.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/gameinput_pe.c"
)
krait_add_pe_shim(GameInputRedist
    "${CMAKE_CURRENT_SOURCE_DIR}/GameInputRedist.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/gameinput_pe.c"
)
krait_add_pe_shim(GamingServicesProxy
    "${CMAKE_CURRENT_SOURCE_DIR}/GamingServicesProxy.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/gamingservices_pe.c"
)
krait_add_pe_shim(GamingServices
    "${CMAKE_CURRENT_SOURCE_DIR}/GamingServices.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/gamingservices_pe.c"
)
krait_add_pe_shim(GamingServicesNet
    "${CMAKE_CURRENT_SOURCE_DIR}/GamingServicesNet.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/gamingservices_pe.c"
)
krait_add_pe_shim(GamingTcuiHelpers
    "${CMAKE_CURRENT_SOURCE_DIR}/GamingTcuiHelpers.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/gamingservices_pe.c"
)
krait_add_pe_shim(XStore
    "${CMAKE_CURRENT_SOURCE_DIR}/XStore.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/gamingservices_pe.c"
)
krait_add_pe_shim(XGamePlatform
    "${CMAKE_CURRENT_SOURCE_DIR}/XGamePlatform.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/gamingservices_pe.c"
)
set(XBL_STORAGE_OBJ "${CMAKE_CURRENT_BINARY_DIR}/gamingservices_xblstorage_pe.obj")
add_custom_command(
    OUTPUT "${XBL_STORAGE_OBJ}"
    COMMAND "${KRAIT_CLANG_PE}" --target=x86_64-pc-windows-msvc
        -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe
        -O2 -Wall -Wextra -Werror -DKRAIT_XBL_STORAGE_WINRT
        -c "${CMAKE_CURRENT_SOURCE_DIR}/gamingservices_pe.c" -o "${XBL_STORAGE_OBJ}"
    DEPENDS "${CMAKE_CURRENT_SOURCE_DIR}/gamingservices_pe.c"
        "${CMAKE_CURRENT_SOURCE_DIR}/krait_async_pe.h"
    COMMENT "Compiling freestanding PE32+ shim object gamingservices_xblstorage_pe.obj"
    VERBATIM
)
set(XBL_STORAGE_DEF "${CMAKE_CURRENT_SOURCE_DIR}/Windows.Gaming.XboxLive.Storage.def")
set(XBL_STORAGE_DLL "${PE_OUT_DIR}/Windows.Gaming.XboxLive.Storage.dll")
set(XBL_STORAGE_LIB "${CMAKE_CURRENT_BINARY_DIR}/Windows.Gaming.XboxLive.Storage.lib")
add_custom_command(
    OUTPUT "${XBL_STORAGE_DLL}" "${XBL_STORAGE_LIB}"
    COMMAND "${KRAIT_LLD_LINK}" /dll /entry:DllMain /nodefaultlib /machine:x64
        "/def:${XBL_STORAGE_DEF}" "/implib:${XBL_STORAGE_LIB}" "/out:${XBL_STORAGE_DLL}"
        "${XBL_STORAGE_OBJ}" "${K32_LIB}"
    DEPENDS "${XBL_STORAGE_OBJ}" "${XBL_STORAGE_DEF}" "${K32_LIB}"
    COMMENT "Linking PE32+ shim Windows.Gaming.XboxLive.Storage.dll"
    VERBATIM
)
krait_add_pe_shim(XboxLiveInProc
    "${CMAKE_CURRENT_SOURCE_DIR}/XboxLiveInProc.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/gamingservices_pe.c"
)
krait_add_pe_shim(EraAdapter
    "${CMAKE_CURRENT_SOURCE_DIR}/EraAdapter.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/gamingservices_pe.c"
)
krait_add_pe_shim(Microsoft.Gaming.XboxGameBar
    "${CMAKE_CURRENT_SOURCE_DIR}/Microsoft.Gaming.XboxGameBar.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/gamingservices_pe.c"
)
krait_add_pe_shim(DirectML
    "${CMAKE_CURRENT_SOURCE_DIR}/DirectML.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/directml_pe.c"
)
krait_add_pe_shim(dml_xs
    "${CMAKE_CURRENT_SOURCE_DIR}/dml_xs.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/directml_pe.c"
)
krait_add_pe_shim(Windows.AI.MachineLearning
    "${CMAKE_CURRENT_SOURCE_DIR}/Windows.AI.MachineLearning.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/directml_pe.c"
)
krait_add_pe_shim(Microsoft.AI.MachineLearning
    "${CMAKE_CURRENT_SOURCE_DIR}/Microsoft.AI.MachineLearning.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/directml_pe.c"
)
krait_add_pe_shim(acp
    "${CMAKE_CURRENT_SOURCE_DIR}/acp.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/console_os_pe.c"
)
krait_add_pe_shim(combase_x
    "${CMAKE_CURRENT_SOURCE_DIR}/combase_x.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/console_os_pe.c"
)
krait_add_pe_shim(ws2_32_x
    "${CMAKE_CURRENT_SOURCE_DIR}/ws2_32_x.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/ws2_32_x_pe.c"
)
krait_add_pe_shim(toolhelpx
    "${CMAKE_CURRENT_SOURCE_DIR}/toolhelpx.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/console_os_pe.c"
)
krait_add_pe_shim(dbghelpx
    "${CMAKE_CURRENT_SOURCE_DIR}/dbghelpx.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/console_os_pe.c"
)
krait_add_pe_shim(dxcompiler_xs
    "${CMAKE_CURRENT_SOURCE_DIR}/dxcompiler_xs.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/console_os_pe.c"
)
krait_add_pe_shim(dxc_xs
    "${CMAKE_CURRENT_SOURCE_DIR}/dxc_xs.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/console_os_pe.c"
)
krait_add_pe_shim(d3d11_x
    "${CMAKE_CURRENT_SOURCE_DIR}/d3d11_x.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/console_os_pe.c"
)
krait_add_pe_shim(XCurl
    "${CMAKE_CURRENT_SOURCE_DIR}/XCurl.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/xcurl_http_pe.c"
)
krait_add_pe_shim(libHttpClient.GDK
    "${CMAKE_CURRENT_SOURCE_DIR}/libHttpClient.GDK.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/xcurl_http_pe.c"
)
krait_add_pe_shim(Microsoft.Xbox.Services.GDK.C.Thunks
    "${CMAKE_CURRENT_SOURCE_DIR}/Microsoft.Xbox.Services.GDK.C.Thunks.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/xsapi_xal_pe.c"
)
krait_add_pe_shim(Xal
    "${CMAKE_CURRENT_SOURCE_DIR}/Xal.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/xsapi_xal_pe.c"
)
krait_add_pe_shim(PlayFabCore
    "${CMAKE_CURRENT_SOURCE_DIR}/PlayFabCore.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/playfab_pe.c"
)
krait_add_pe_shim(PlayFabServices
    "${CMAKE_CURRENT_SOURCE_DIR}/PlayFabServices.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/playfab_pe.c"
)
krait_add_pe_shim(PlayFabGameSave
    "${CMAKE_CURRENT_SOURCE_DIR}/PlayFabGameSave.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/playfab_pe.c"
)
krait_add_pe_shim(PlayFabMultiplayerGDK
    "${CMAKE_CURRENT_SOURCE_DIR}/PlayFabMultiplayerGDK.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/playfab_pe.c"
)
krait_add_pe_shim(PartyWin
    "${CMAKE_CURRENT_SOURCE_DIR}/PartyWin.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/playfab_pe.c"
)
krait_add_pe_shim(PartyXboxLiveWin
    "${CMAKE_CURRENT_SOURCE_DIR}/PartyXboxLiveWin.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/playfab_pe.c"
)
krait_add_pe_shim(GameChat2
    "${CMAKE_CURRENT_SOURCE_DIR}/GameChat2.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/playfab_pe.c"
)
krait_add_pe_shim(dstorage
    "${CMAKE_CURRENT_SOURCE_DIR}/dstorage.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/dstorage_pe.c"
)
krait_add_pe_shim(dstoragecore
    "${CMAKE_CURRENT_SOURCE_DIR}/dstoragecore.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/dstorage_pe.c"
)
krait_add_pe_shim(dstorage_xs
    "${CMAKE_CURRENT_SOURCE_DIR}/dstorage_xs.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/dstorage_pe.c"
)
krait_add_pe_shim(dstorage_x
    "${CMAKE_CURRENT_SOURCE_DIR}/dstorage_x.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/dstorage_pe.c"
)
krait_add_pe_shim(kernelx
    "${CMAKE_CURRENT_SOURCE_DIR}/kernelx.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/console_core_pe.c"
)
krait_add_pe_shim(xmem
    "${CMAKE_CURRENT_SOURCE_DIR}/xmem.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/console_core_pe.c"
)
krait_add_pe_shim(d3d12_xs
    "${CMAKE_CURRENT_SOURCE_DIR}/d3d12_xs.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/console_core_pe.c"
)
krait_add_pe_shim(d3d12_x
    "${CMAKE_CURRENT_SOURCE_DIR}/d3d12_x.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/console_core_pe.c"
)
krait_add_pe_shim(xg_xs
    "${CMAKE_CURRENT_SOURCE_DIR}/xg_xs.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/console_core_pe.c"
)
krait_add_pe_shim(xg_x
    "${CMAKE_CURRENT_SOURCE_DIR}/xg_x.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/console_core_pe.c"
)
krait_add_pe_shim(xaudio2_x
    "${CMAKE_CURRENT_SOURCE_DIR}/xaudio2_x.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/console_core_pe.c"
)
krait_add_pe_shim(pix_x
    "${CMAKE_CURRENT_SOURCE_DIR}/pix_x.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/pixevt_pe.c"
)
krait_add_pe_shim(xruntime
    "${CMAKE_CURRENT_SOURCE_DIR}/xruntime.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/xgameruntime_pe.c"
    "${CMAKE_CURRENT_SOURCE_DIR}/xgameruntime_ext_pe.c"
)
krait_add_pe_shim(xgameruntime.thunks
    "${CMAKE_CURRENT_SOURCE_DIR}/xgameruntime.thunks.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/xgameruntime_pe.c"
    "${CMAKE_CURRENT_SOURCE_DIR}/xgameruntime_ext_pe.c"
)
krait_add_pe_shim(XGamingRuntimeThunks
    "${CMAKE_CURRENT_SOURCE_DIR}/XGamingRuntimeThunks.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/xgameruntime_pe.c"
    "${CMAKE_CURRENT_SOURCE_DIR}/xgameruntime_ext_pe.c"
)
krait_add_pe_shim(libHttpClient
    "${CMAKE_CURRENT_SOURCE_DIR}/libHttpClient.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/xcurl_http_pe.c"
)
krait_add_pe_shim(Xal.GDK
    "${CMAKE_CURRENT_SOURCE_DIR}/Xal.GDK.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/xsapi_xal_pe.c"
)
krait_add_pe_shim(Xal.Win32
    "${CMAKE_CURRENT_SOURCE_DIR}/Xal.Win32.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/xsapi_xal_pe.c"
)
krait_add_pe_shim(PlayFabCore.GDK
    "${CMAKE_CURRENT_SOURCE_DIR}/PlayFabCore.GDK.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/playfab_pe.c"
)
krait_add_pe_shim(PlayFabServices.GDK
    "${CMAKE_CURRENT_SOURCE_DIR}/PlayFabServices.GDK.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/playfab_pe.c"
)
krait_add_pe_shim(PlayFabGameSaveGDK
    "${CMAKE_CURRENT_SOURCE_DIR}/PlayFabGameSaveGDK.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/playfab_pe.c"
)
krait_add_pe_shim(Party
    "${CMAKE_CURRENT_SOURCE_DIR}/Party.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/playfab_pe.c"
)
krait_add_pe_shim(PartyGDK
    "${CMAKE_CURRENT_SOURCE_DIR}/PartyGDK.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/playfab_pe.c"
)
krait_add_pe_shim(PartyXboxLiveGDK
    "${CMAKE_CURRENT_SOURCE_DIR}/PartyXboxLiveGDK.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/playfab_pe.c"
)
krait_add_pe_shim(Microsoft.WindowsAppRuntime.Bootstrap
    "${CMAKE_CURRENT_SOURCE_DIR}/Microsoft.WindowsAppRuntime.Bootstrap.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/appmodel_winrt_pe.c"
)
krait_add_pe_shim(gamingtcui
    "${CMAKE_CURRENT_SOURCE_DIR}/gamingtcui.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/appmodel_winrt_pe.c"
)
krait_add_pe_shim(api-ms-win-gaming-tcui-l1-1-0
    "${CMAKE_CURRENT_SOURCE_DIR}/api-ms-win-gaming-tcui-l1-1-0.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/appmodel_winrt_pe.c"
)
krait_add_pe_shim(api-ms-win-gaming-tcui-l1-1-1
    "${CMAKE_CURRENT_SOURCE_DIR}/api-ms-win-gaming-tcui-l1-1-1.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/appmodel_winrt_pe.c"
)
krait_add_pe_shim(api-ms-win-gaming-tcui-l1-1-2
    "${CMAKE_CURRENT_SOURCE_DIR}/api-ms-win-gaming-tcui-l1-1-2.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/appmodel_winrt_pe.c"
)
krait_add_pe_shim(api-ms-win-gaming-tcui-l1-1-3
    "${CMAKE_CURRENT_SOURCE_DIR}/api-ms-win-gaming-tcui-l1-1-3.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/appmodel_winrt_pe.c"
)
krait_add_pe_shim(api-ms-win-gaming-tcui-l1-1-4
    "${CMAKE_CURRENT_SOURCE_DIR}/api-ms-win-gaming-tcui-l1-1-4.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/appmodel_winrt_pe.c"
)
krait_add_pe_shim(api-ms-win-gaming-deviceinformation-l1-1-0
    "${CMAKE_CURRENT_SOURCE_DIR}/api-ms-win-gaming-deviceinformation-l1-1-0.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/appmodel_winrt_pe.c"
)
krait_add_pe_shim(api-ms-win-gaming-expandedresources-l1-1-0
    "${CMAKE_CURRENT_SOURCE_DIR}/api-ms-win-gaming-expandedresources-l1-1-0.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/appmodel_winrt_pe.c"
)
krait_add_pe_shim(gamemode
    "${CMAKE_CURRENT_SOURCE_DIR}/gamemode.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/appmodel_winrt_pe.c"
)
krait_add_pe_shim(XAudio2_9Redist
    "${CMAKE_CURRENT_SOURCE_DIR}/XAudio2_9Redist.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/appmodel_winrt_pe.c"
)
krait_add_pe_shim(Windows.Services.Store
    "${CMAKE_CURRENT_SOURCE_DIR}/Windows.Services.Store.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/appmodel_winrt_pe.c"
)
krait_add_pe_shim(Windows.ApplicationModel.Store
    "${CMAKE_CURRENT_SOURCE_DIR}/Windows.ApplicationModel.Store.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/appmodel_winrt_pe.c"
)
krait_add_pe_shim(Windows.Gaming.UI
    "${CMAKE_CURRENT_SOURCE_DIR}/Windows.Gaming.UI.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/appmodel_winrt_pe.c"
)
krait_add_pe_shim(Windows.Gaming.Preview.GamesEnumeration
    "${CMAKE_CURRENT_SOURCE_DIR}/Windows.Gaming.Preview.GamesEnumeration.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/appmodel_winrt_pe.c"
)
krait_add_pe_shim(Microsoft.Xbox.Services
    "${CMAKE_CURRENT_SOURCE_DIR}/Microsoft.Xbox.Services.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/xsapi_xal_pe.c"
)
krait_add_pe_shim(Microsoft.Xbox.Services.141.GDK.C.Thunks
    "${CMAKE_CURRENT_SOURCE_DIR}/Microsoft.Xbox.Services.141.GDK.C.Thunks.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/xsapi_xal_pe.c"
)
krait_add_pe_shim(Microsoft.Xbox.Services.142.GDK.C.Thunks
    "${CMAKE_CURRENT_SOURCE_DIR}/Microsoft.Xbox.Services.142.GDK.C.Thunks.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/xsapi_xal_pe.c"
)
krait_add_pe_shim(Microsoft.Xbox.Services.143.GDK.C.Thunks
    "${CMAKE_CURRENT_SOURCE_DIR}/Microsoft.Xbox.Services.143.GDK.C.Thunks.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/xsapi_xal_pe.c"
)
krait_add_pe_shim(Microsoft.Xbox.Services.C.Thunks
    "${CMAKE_CURRENT_SOURCE_DIR}/Microsoft.Xbox.Services.C.Thunks.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/xsapi_xal_pe.c"
)
krait_add_pe_shim(Microsoft.Xbox.Services.API.C
    "${CMAKE_CURRENT_SOURCE_DIR}/Microsoft.Xbox.Services.API.C.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/xsapi_xal_pe.c"
)
krait_add_pe_shim(xsapi
    "${CMAKE_CURRENT_SOURCE_DIR}/xsapi.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/xsapi_xal_pe.c"
)
krait_add_pe_shim(libHttpClient.141.GDK.C
    "${CMAKE_CURRENT_SOURCE_DIR}/libHttpClient.141.GDK.C.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/xcurl_http_pe.c"
)
krait_add_pe_shim(libHttpClient.142.GDK.C
    "${CMAKE_CURRENT_SOURCE_DIR}/libHttpClient.142.GDK.C.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/xcurl_http_pe.c"
)
krait_add_pe_shim(libHttpClient.143.GDK.C
    "${CMAKE_CURRENT_SOURCE_DIR}/libHttpClient.143.GDK.C.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/xcurl_http_pe.c"
)
krait_add_pe_shim(libHttpClient.141.Win32.C
    "${CMAKE_CURRENT_SOURCE_DIR}/libHttpClient.141.Win32.C.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/xcurl_http_pe.c"
)
krait_add_pe_shim(libHttpClient.142.Win32.C
    "${CMAKE_CURRENT_SOURCE_DIR}/libHttpClient.142.Win32.C.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/xcurl_http_pe.c"
)
krait_add_pe_shim(libHttpClient.143.Win32.C
    "${CMAKE_CURRENT_SOURCE_DIR}/libHttpClient.143.Win32.C.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/xcurl_http_pe.c"
)
krait_add_pe_shim(Xal.141.Win32
    "${CMAKE_CURRENT_SOURCE_DIR}/Xal.141.Win32.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/xsapi_xal_pe.c"
)
krait_add_pe_shim(Xal.142.Win32
    "${CMAKE_CURRENT_SOURCE_DIR}/Xal.142.Win32.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/xsapi_xal_pe.c"
)
krait_add_pe_shim(Xal.143.Win32
    "${CMAKE_CURRENT_SOURCE_DIR}/Xal.143.Win32.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/xsapi_xal_pe.c"
)
krait_add_pe_shim(PlayFabCore.Win32
    "${CMAKE_CURRENT_SOURCE_DIR}/PlayFabCore.Win32.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/playfab_pe.c"
)
krait_add_pe_shim(libPlayFabCore
    "${CMAKE_CURRENT_SOURCE_DIR}/libPlayFabCore.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/playfab_pe.c"
)
krait_add_pe_shim(PlayFabServices.Win32
    "${CMAKE_CURRENT_SOURCE_DIR}/PlayFabServices.Win32.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/playfab_pe.c"
)
krait_add_pe_shim(PlayFabGameSaveWin
    "${CMAKE_CURRENT_SOURCE_DIR}/PlayFabGameSaveWin.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/playfab_pe.c"
)
krait_add_pe_shim(PlayFabMultiplayer
    "${CMAKE_CURRENT_SOURCE_DIR}/PlayFabMultiplayer.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/playfab_pe.c"
)
krait_add_pe_shim(PlayFabMultiplayerWin
    "${CMAKE_CURRENT_SOURCE_DIR}/PlayFabMultiplayerWin.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/playfab_pe.c"
)
krait_add_pe_shim(PartyWin7
    "${CMAKE_CURRENT_SOURCE_DIR}/PartyWin7.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/playfab_pe.c"
)
krait_add_pe_shim(PartyXboxLive
    "${CMAKE_CURRENT_SOURCE_DIR}/PartyXboxLive.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/playfab_pe.c"
)
krait_add_pe_shim(Microsoft.Xbox.GameChat
    "${CMAKE_CURRENT_SOURCE_DIR}/Microsoft.Xbox.GameChat.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/playfab_pe.c"
)
krait_add_pe_shim(dxgi_xs
    "${CMAKE_CURRENT_SOURCE_DIR}/dxgi_xs.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/console_era_pe.c"
)
krait_add_pe_shim(dxgi_x
    "${CMAKE_CURRENT_SOURCE_DIR}/dxgi_x.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/console_era_pe.c"
)
krait_add_pe_shim(mmdevapi_x
    "${CMAKE_CURRENT_SOURCE_DIR}/mmdevapi_x.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/console_era_pe.c"
)
krait_add_pe_shim(mfplat_x
    "${CMAKE_CURRENT_SOURCE_DIR}/mfplat_x.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/console_era_pe.c"
)
krait_add_pe_shim(mfreadwrite_x
    "${CMAKE_CURRENT_SOURCE_DIR}/mfreadwrite_x.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/console_era_pe.c"
)
krait_add_pe_shim(mf_x
    "${CMAKE_CURRENT_SOURCE_DIR}/mf_x.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/console_era_pe.c"
)
krait_add_pe_shim(bcrypt_x
    "${CMAKE_CURRENT_SOURCE_DIR}/bcrypt_x.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/console_era_pe.c"
)
krait_add_pe_shim(crypt32_x
    "${CMAKE_CURRENT_SOURCE_DIR}/crypt32_x.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/console_era_pe.c"
)
krait_add_pe_shim(winhttp_x
    "${CMAKE_CURRENT_SOURCE_DIR}/winhttp_x.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/console_era_pe.c"
)
krait_add_pe_shim(sechost_x
    "${CMAKE_CURRENT_SOURCE_DIR}/sechost_x.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/console_era_pe.c"
)
krait_add_pe_shim(xinputuap
    "${CMAKE_CURRENT_SOURCE_DIR}/xinputuap.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/console_era_pe.c"
)
krait_add_pe_shim(acphal
    "${CMAKE_CURRENT_SOURCE_DIR}/acphal.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/console_os_pe.c"
)
krait_add_pe_shim(dxcompiler_x
    "${CMAKE_CURRENT_SOURCE_DIR}/dxcompiler_x.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/console_os_pe.c"
)
krait_add_pe_shim(dml_x
    "${CMAKE_CURRENT_SOURCE_DIR}/dml_x.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/directml_pe.c"
)
krait_add_pe_shim(vccorlib140_app
    "${CMAKE_CURRENT_SOURCE_DIR}/vccorlib140_app.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/console_era_pe.c"
)
krait_add_pe_shim(vcruntime140_app
    "${CMAKE_CURRENT_SOURCE_DIR}/vcruntime140_app.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/console_era_pe.c"
)
krait_add_pe_shim(msvcp140_app
    "${CMAKE_CURRENT_SOURCE_DIR}/msvcp140_app.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/console_era_pe.c"
)
krait_add_pe_shim(concrt140_app
    "${CMAKE_CURRENT_SOURCE_DIR}/concrt140_app.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/console_era_pe.c"
)
krait_add_pe_shim(ucrtbase_app
    "${CMAKE_CURRENT_SOURCE_DIR}/ucrtbase_app.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/console_era_pe.c"
)
krait_add_pe_shim(api-ms-win-appmodel-runtime-l1-1-0
    "${CMAKE_CURRENT_SOURCE_DIR}/api-ms-win-appmodel-runtime-l1-1-0.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/appmodel_winrt_pe.c"
)
krait_add_pe_shim(api-ms-win-appmodel-runtime-l1-1-1
    "${CMAKE_CURRENT_SOURCE_DIR}/api-ms-win-appmodel-runtime-l1-1-1.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/appmodel_winrt_pe.c"
)
krait_add_pe_shim(api-ms-win-appmodel-runtime-l1-1-2
    "${CMAKE_CURRENT_SOURCE_DIR}/api-ms-win-appmodel-runtime-l1-1-2.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/appmodel_winrt_pe.c"
)
krait_add_pe_shim(Windows.ApplicationModel
    "${CMAKE_CURRENT_SOURCE_DIR}/Windows.ApplicationModel.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/appmodel_winrt_pe.c"
)
krait_add_pe_shim(Windows.Storage
    "${CMAKE_CURRENT_SOURCE_DIR}/Windows.Storage.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/appmodel_winrt_pe.c"
)
krait_add_pe_shim(Windows.System.UserProfile
    "${CMAKE_CURRENT_SOURCE_DIR}/Windows.System.UserProfile.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/appmodel_winrt_pe.c"
)
krait_add_pe_shim(Windows.Security.Authentication.Web.Core
    "${CMAKE_CURRENT_SOURCE_DIR}/Windows.Security.Authentication.Web.Core.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/appmodel_winrt_pe.c"
)
krait_add_pe_shim(Windows.UI.ViewManagement
    "${CMAKE_CURRENT_SOURCE_DIR}/Windows.UI.ViewManagement.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/appmodel_winrt_pe.c"
)
krait_add_pe_shim(Windows.Networking.Connectivity
    "${CMAKE_CURRENT_SOURCE_DIR}/Windows.Networking.Connectivity.def"
    "${CMAKE_CURRENT_SOURCE_DIR}/appmodel_winrt_pe.c"
)

add_custom_target(krait_pe_shims ALL DEPENDS
    "${PE_OUT_DIR}/xgameruntime.dll"
    "${PE_OUT_DIR}/etwplus.dll"
    "${PE_OUT_DIR}/pixevt.dll"
    "${PE_OUT_DIR}/WinPixEventRuntime.dll"
    "${PE_OUT_DIR}/GameInput.dll"
    "${PE_OUT_DIR}/GameInputRedist.dll"
    "${PE_OUT_DIR}/GamingServicesProxy.dll"
    "${PE_OUT_DIR}/GamingServices.dll"
    "${PE_OUT_DIR}/GamingServicesNet.dll"
    "${PE_OUT_DIR}/GamingTcuiHelpers.dll"
    "${PE_OUT_DIR}/XStore.dll"
    "${PE_OUT_DIR}/XGamePlatform.dll"
    "${PE_OUT_DIR}/Windows.Gaming.XboxLive.Storage.dll"
    "${PE_OUT_DIR}/XboxLiveInProc.dll"
    "${PE_OUT_DIR}/EraAdapter.dll"
    "${PE_OUT_DIR}/Microsoft.Gaming.XboxGameBar.dll"
    "${PE_OUT_DIR}/DirectML.dll"
    "${PE_OUT_DIR}/dml_xs.dll"
    "${PE_OUT_DIR}/Windows.AI.MachineLearning.dll"
    "${PE_OUT_DIR}/Microsoft.AI.MachineLearning.dll"
    "${PE_OUT_DIR}/acp.dll"
    "${PE_OUT_DIR}/combase_x.dll"
    "${PE_OUT_DIR}/ws2_32_x.dll"
    "${PE_OUT_DIR}/toolhelpx.dll"
    "${PE_OUT_DIR}/dbghelpx.dll"
    "${PE_OUT_DIR}/dxcompiler_xs.dll"
    "${PE_OUT_DIR}/dxc_xs.dll"
    "${PE_OUT_DIR}/d3d11_x.dll"
    "${PE_OUT_DIR}/XCurl.dll"
    "${PE_OUT_DIR}/libHttpClient.GDK.dll"
    "${PE_OUT_DIR}/Microsoft.Xbox.Services.GDK.C.Thunks.dll"
    "${PE_OUT_DIR}/Xal.dll"
    "${PE_OUT_DIR}/PlayFabCore.dll"
    "${PE_OUT_DIR}/PlayFabServices.dll"
    "${PE_OUT_DIR}/PlayFabGameSave.dll"
    "${PE_OUT_DIR}/PlayFabMultiplayerGDK.dll"
    "${PE_OUT_DIR}/PartyWin.dll"
    "${PE_OUT_DIR}/PartyXboxLiveWin.dll"
    "${PE_OUT_DIR}/GameChat2.dll"
    "${PE_OUT_DIR}/dstorage.dll"
    "${PE_OUT_DIR}/dstoragecore.dll"
    "${PE_OUT_DIR}/dstorage_xs.dll"
    "${PE_OUT_DIR}/dstorage_x.dll"
    "${PE_OUT_DIR}/kernelx.dll"
    "${PE_OUT_DIR}/xmem.dll"
    "${PE_OUT_DIR}/d3d12_xs.dll"
    "${PE_OUT_DIR}/d3d12_x.dll"
    "${PE_OUT_DIR}/xg_xs.dll"
    "${PE_OUT_DIR}/xg_x.dll"
    "${PE_OUT_DIR}/xaudio2_x.dll"
    "${PE_OUT_DIR}/pix_x.dll"
    "${PE_OUT_DIR}/xruntime.dll"
    "${PE_OUT_DIR}/xgameruntime.thunks.dll"
    "${PE_OUT_DIR}/XGamingRuntimeThunks.dll"
    "${PE_OUT_DIR}/libHttpClient.dll"
    "${PE_OUT_DIR}/Xal.GDK.dll"
    "${PE_OUT_DIR}/Xal.Win32.dll"
    "${PE_OUT_DIR}/PlayFabCore.GDK.dll"
    "${PE_OUT_DIR}/PlayFabServices.GDK.dll"
    "${PE_OUT_DIR}/PlayFabGameSaveGDK.dll"
    "${PE_OUT_DIR}/Party.dll"
    "${PE_OUT_DIR}/PartyGDK.dll"
    "${PE_OUT_DIR}/PartyXboxLiveGDK.dll"
    "${PE_OUT_DIR}/Microsoft.WindowsAppRuntime.Bootstrap.dll"
    "${PE_OUT_DIR}/gamingtcui.dll"
    "${PE_OUT_DIR}/api-ms-win-gaming-tcui-l1-1-0.dll"
    "${PE_OUT_DIR}/api-ms-win-gaming-tcui-l1-1-1.dll"
    "${PE_OUT_DIR}/api-ms-win-gaming-tcui-l1-1-2.dll"
    "${PE_OUT_DIR}/api-ms-win-gaming-tcui-l1-1-3.dll"
    "${PE_OUT_DIR}/api-ms-win-gaming-tcui-l1-1-4.dll"
    "${PE_OUT_DIR}/api-ms-win-gaming-deviceinformation-l1-1-0.dll"
    "${PE_OUT_DIR}/api-ms-win-gaming-expandedresources-l1-1-0.dll"
    "${PE_OUT_DIR}/gamemode.dll"
    "${PE_OUT_DIR}/XAudio2_9Redist.dll"
    "${PE_OUT_DIR}/Windows.Services.Store.dll"
    "${PE_OUT_DIR}/Windows.ApplicationModel.Store.dll"
    "${PE_OUT_DIR}/Windows.Gaming.UI.dll"
    "${PE_OUT_DIR}/Windows.Gaming.Preview.GamesEnumeration.dll"
    "${PE_OUT_DIR}/Microsoft.Xbox.Services.dll"
    "${PE_OUT_DIR}/Microsoft.Xbox.Services.141.GDK.C.Thunks.dll"
    "${PE_OUT_DIR}/Microsoft.Xbox.Services.142.GDK.C.Thunks.dll"
    "${PE_OUT_DIR}/Microsoft.Xbox.Services.143.GDK.C.Thunks.dll"
    "${PE_OUT_DIR}/Microsoft.Xbox.Services.C.Thunks.dll"
    "${PE_OUT_DIR}/Microsoft.Xbox.Services.API.C.dll"
    "${PE_OUT_DIR}/xsapi.dll"
    "${PE_OUT_DIR}/libHttpClient.141.GDK.C.dll"
    "${PE_OUT_DIR}/libHttpClient.142.GDK.C.dll"
    "${PE_OUT_DIR}/libHttpClient.143.GDK.C.dll"
    "${PE_OUT_DIR}/libHttpClient.141.Win32.C.dll"
    "${PE_OUT_DIR}/libHttpClient.142.Win32.C.dll"
    "${PE_OUT_DIR}/libHttpClient.143.Win32.C.dll"
    "${PE_OUT_DIR}/Xal.141.Win32.dll"
    "${PE_OUT_DIR}/Xal.142.Win32.dll"
    "${PE_OUT_DIR}/Xal.143.Win32.dll"
    "${PE_OUT_DIR}/PlayFabCore.Win32.dll"
    "${PE_OUT_DIR}/libPlayFabCore.dll"
    "${PE_OUT_DIR}/PlayFabServices.Win32.dll"
    "${PE_OUT_DIR}/PlayFabGameSaveWin.dll"
    "${PE_OUT_DIR}/PlayFabMultiplayer.dll"
    "${PE_OUT_DIR}/PlayFabMultiplayerWin.dll"
    "${PE_OUT_DIR}/PartyWin7.dll"
    "${PE_OUT_DIR}/PartyXboxLive.dll"
    "${PE_OUT_DIR}/Microsoft.Xbox.GameChat.dll"
    "${PE_OUT_DIR}/dxgi_xs.dll"
    "${PE_OUT_DIR}/dxgi_x.dll"
    "${PE_OUT_DIR}/mmdevapi_x.dll"
    "${PE_OUT_DIR}/mfplat_x.dll"
    "${PE_OUT_DIR}/mfreadwrite_x.dll"
    "${PE_OUT_DIR}/mf_x.dll"
    "${PE_OUT_DIR}/bcrypt_x.dll"
    "${PE_OUT_DIR}/crypt32_x.dll"
    "${PE_OUT_DIR}/winhttp_x.dll"
    "${PE_OUT_DIR}/sechost_x.dll"
    "${PE_OUT_DIR}/xinputuap.dll"
    "${PE_OUT_DIR}/acphal.dll"
    "${PE_OUT_DIR}/dxcompiler_x.dll"
    "${PE_OUT_DIR}/dml_x.dll"
    "${PE_OUT_DIR}/vccorlib140_app.dll"
    "${PE_OUT_DIR}/vcruntime140_app.dll"
    "${PE_OUT_DIR}/msvcp140_app.dll"
    "${PE_OUT_DIR}/concrt140_app.dll"
    "${PE_OUT_DIR}/ucrtbase_app.dll"
    "${PE_OUT_DIR}/api-ms-win-appmodel-runtime-l1-1-0.dll"
    "${PE_OUT_DIR}/api-ms-win-appmodel-runtime-l1-1-1.dll"
    "${PE_OUT_DIR}/api-ms-win-appmodel-runtime-l1-1-2.dll"
    "${PE_OUT_DIR}/Windows.ApplicationModel.dll"
    "${PE_OUT_DIR}/Windows.Storage.dll"
    "${PE_OUT_DIR}/Windows.System.UserProfile.dll"
    "${PE_OUT_DIR}/Windows.Security.Authentication.Web.Core.dll"
    "${PE_OUT_DIR}/Windows.UI.ViewManagement.dll"
    "${PE_OUT_DIR}/Windows.Networking.Connectivity.dll"
)

add_test(
    NAME pe_shims_verify
    COMMAND bash "${CMAKE_CURRENT_SOURCE_DIR}/verify_pe_shims.sh"
        "${KRAIT_INSPECT_BIN}"
        "${PE_OUT_DIR}"
)

# Opt-in playtesting PE shims & Win32 input bridge (separate output dir).
set(PE_PLAY_OUT_DIR "${CMAKE_BINARY_DIR}/pe_play_dlls")
file(MAKE_DIRECTORY "${PE_PLAY_OUT_DIR}")

set(U32_DEF "${CMAKE_CURRENT_SOURCE_DIR}/user32_import.def")
set(U32_LIB "${CMAKE_CURRENT_BINARY_DIR}/user32.lib")

add_custom_command(
    OUTPUT "${U32_LIB}"
    COMMAND "${KRAIT_DLLTOOL}" -m i386:x86-64 -d "${U32_DEF}" -l "${U32_LIB}"
    DEPENDS "${U32_DEF}"
    COMMENT "Generating user32.lib import library for input bridge"
    VERBATIM
)

set(XINPUT_VIRT_OBJ "${CMAKE_CURRENT_BINARY_DIR}/xinput_virtual_pe.obj")
add_custom_command(
    OUTPUT "${XINPUT_VIRT_OBJ}"
    COMMAND "${KRAIT_CLANG_PE}" --target=x86_64-pc-windows-msvc
        -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe
        -O2 -Wall -Wextra -Werror
        -c "${CMAKE_CURRENT_SOURCE_DIR}/xinput_virtual_pe.c" -o "${XINPUT_VIRT_OBJ}"
    DEPENDS "${CMAKE_CURRENT_SOURCE_DIR}/xinput_virtual_pe.c"
    COMMENT "Compiling freestanding PE32+ object xinput_virtual_pe.obj"
    VERBATIM
)

foreach(XI_NAME xinput1_4 xinput1_3 xinput9_1_0)
    set(XI_DEF "${CMAKE_CURRENT_SOURCE_DIR}/${XI_NAME}.def")
    set(XI_DLL "${PE_PLAY_OUT_DIR}/${XI_NAME}.dll")
    set(XI_LIB "${CMAKE_CURRENT_BINARY_DIR}/${XI_NAME}.lib")
    add_custom_command(
        OUTPUT "${XI_DLL}" "${XI_LIB}"
        COMMAND "${KRAIT_LLD_LINK}" /dll /entry:DllMain /nodefaultlib /machine:x64
            "/def:${XI_DEF}" "/implib:${XI_LIB}" "/out:${XI_DLL}"
            "${XINPUT_VIRT_OBJ}" "${K32_LIB}"
        DEPENDS "${XINPUT_VIRT_OBJ}" "${XI_DEF}" "${K32_LIB}"
        COMMENT "Linking playtest PE32+ shim ${XI_NAME}.dll"
        VERBATIM
    )
endforeach()

set(COMBASE_DEF "${CMAKE_CURRENT_SOURCE_DIR}/combase_import.def")
set(COMBASE_LIB "${CMAKE_CURRENT_BINARY_DIR}/combase_import.lib")
add_custom_command(
    OUTPUT "${COMBASE_LIB}"
    COMMAND "${KRAIT_DLLTOOL}" -m i386:x86-64 -d "${COMBASE_DEF}" -l "${COMBASE_LIB}"
    DEPENDS "${COMBASE_DEF}"
    COMMENT "Generating combase_import.lib import library for WGI playtest shim"
    VERBATIM
)

set(WGI_VIRT_OBJ "${CMAKE_CURRENT_BINARY_DIR}/wgi_virtual_pe.obj")
set(WGI_DEF "${CMAKE_CURRENT_SOURCE_DIR}/windows.gaming.input.def")
set(WGI_DLL "${PE_PLAY_OUT_DIR}/windows.gaming.input.dll")
set(WGI_LIB "${CMAKE_CURRENT_BINARY_DIR}/windows.gaming.input.lib")
add_custom_command(
    OUTPUT "${WGI_VIRT_OBJ}"
    COMMAND "${KRAIT_CLANG_PE}" --target=x86_64-pc-windows-msvc
        -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe
        -O2 -Wall -Wextra -Werror
        -c "${CMAKE_CURRENT_SOURCE_DIR}/wgi_virtual_pe.c" -o "${WGI_VIRT_OBJ}"
    DEPENDS "${CMAKE_CURRENT_SOURCE_DIR}/wgi_virtual_pe.c"
    COMMENT "Compiling freestanding PE32+ object wgi_virtual_pe.obj"
    VERBATIM
)
add_custom_command(
    OUTPUT "${WGI_DLL}" "${WGI_LIB}"
    COMMAND "${KRAIT_LLD_LINK}" /dll /entry:DllMain /nodefaultlib /machine:x64
        "/def:${WGI_DEF}" "/implib:${WGI_LIB}" "/out:${WGI_DLL}"
        "${WGI_VIRT_OBJ}" "${K32_LIB}" "${COMBASE_LIB}"
    DEPENDS "${WGI_VIRT_OBJ}" "${WGI_DEF}" "${K32_LIB}" "${COMBASE_LIB}"
    COMMENT "Linking playtest PE32+ shim windows.gaming.input.dll"
    VERBATIM
)

set(BRIDGE_OBJ "${CMAKE_CURRENT_BINARY_DIR}/krait_input_bridge_pe.obj")
set(BRIDGE_EXE "${PE_PLAY_OUT_DIR}/krait-input-bridge.exe")
add_custom_command(
    OUTPUT "${BRIDGE_OBJ}"
    COMMAND "${KRAIT_CLANG_PE}" --target=x86_64-pc-windows-msvc
        -ffreestanding -fno-builtin -fno-stack-protector -mno-stack-arg-probe
        -O2 -Wall -Wextra -Werror
        -c "${CMAKE_CURRENT_SOURCE_DIR}/krait_input_bridge_pe.c" -o "${BRIDGE_OBJ}"
    DEPENDS "${CMAKE_CURRENT_SOURCE_DIR}/krait_input_bridge_pe.c"
    COMMENT "Compiling freestanding PE32+ input bridge object"
    VERBATIM
)
add_custom_command(
    OUTPUT "${BRIDGE_EXE}"
    COMMAND "${KRAIT_LLD_LINK}" /subsystem:windows /entry:KraitBridgeEntry /nodefaultlib /machine:x64
        "/out:${BRIDGE_EXE}" "${BRIDGE_OBJ}" "${K32_LIB}" "${U32_LIB}"
    DEPENDS "${BRIDGE_OBJ}" "${K32_LIB}" "${U32_LIB}"
    COMMENT "Linking playtest PE32+ helper krait-input-bridge.exe"
    VERBATIM
)

add_custom_target(krait_pe_play_shims ALL DEPENDS
    "${PE_PLAY_OUT_DIR}/xinput1_4.dll"
    "${PE_PLAY_OUT_DIR}/xinput1_3.dll"
    "${PE_PLAY_OUT_DIR}/xinput9_1_0.dll"
    "${WGI_DLL}"
    "${BRIDGE_EXE}"
)

add_test(
    NAME pe_play_shims_verify
    COMMAND bash "${CMAKE_CURRENT_SOURCE_DIR}/verify_pe_play_shims.sh"
        "${KRAIT_INSPECT_BIN}"
        "${PE_PLAY_OUT_DIR}"
)

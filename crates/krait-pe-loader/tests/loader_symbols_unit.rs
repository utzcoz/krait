// SPDX-License-Identifier: GPL-3.0-only

use krait_pe_loader::{register_core_symbols, SymbolTable};

#[test]
fn core_symbols_resolve_full_console_gdk_playfab_and_ml_surface() {
    let mut table = SymbolTable::new();
    register_core_symbols(&mut table);

    for (dll, sym) in [
        ("kernelx.dll", "XSystemGetDeviceType"),
        ("acp.dll", "AcpHalCreate"),
        ("acphal.dll", "AcpHalCreate"),
        ("combase_x.dll", "CoInitializeEx"),
        ("ws2_32_x.dll", "WSAStartup"),
        ("dxcompiler_xs.dll", "DxcCreateInstance"),
        ("dxcompiler_x.dll", "DxcCreateInstance"),
        ("d3d11_x.dll", "D3D11XCreateDeviceX"),
        ("dxgi_xs.dll", "CreateDXGIFactory2"),
        ("dxgi_x.dll", "CreateDXGIFactory2"),
        ("mmdevapi_x.dll", "ActivateAudioInterfaceAsync"),
        ("mfplat_x.dll", "MFStartup"),
        ("mfreadwrite_x.dll", "MFCreateSourceReaderFromURL"),
        ("mf_x.dll", "MFCreateMediaSession"),
        ("bcrypt_x.dll", "BCryptCreateHash"),
        ("crypt32_x.dll", "CertOpenStore"),
        ("winhttp_x.dll", "WinHttpOpen"),
        ("sechost_x.dll", "OpenSCManagerA"),
        ("xinputuap.dll", "XInputGetState"),
        ("directml.dll", "DMLCreateDevice"),
        ("dml_xs.dll", "DMLCreateDevice"),
        ("dml_x.dll", "DMLCreateDevice"),
        ("xcurl.dll", "curl_easy_perform"),
        ("libhttpclient.gdk.dll", "HCInitialize"),
        ("libhttpclient.dll", "HCInitialize"),
        ("microsoft.xbox.services.gdk.c.thunks.dll", "XblInitialize"),
        ("xsapi.dll", "XblAchievementsManagerDoWork"),
        ("xal.dll", "XalInitialize"),
        ("xal.gdk.dll", "XalInitialize"),
        ("playfabcore.dll", "PFInitialize"),
        ("playfabservices.dll", "PFServicesInitialize"),
        ("playfabgamesave.dll", "PFGameSaveFilesInitialize"),
        ("playfabmultiplayergdk.dll", "PFMultiplayerInitialize"),
        ("partywin.dll", "PartyInitialize"),
        ("partyxboxlivewin.dll", "PartyXblInitialize"),
        ("gamechat2.dll", "GameChat2Initialize"),
        ("gamingservicesproxy.dll", "GSProxyInitialize"),
        ("gamingservices.dll", "GamingServicesInitialize"),
        ("xgameplatform.dll", "XGamePlatformInitialize"),
        ("xruntime.dll", "XGameRuntimeInitialize"),
        ("xgameruntime.thunks.dll", "XGameRuntimeInitialize"),
        ("xgamingruntimethunks.dll", "XGameRuntimeInitialize"),
    ] {
        assert!(
            !table.lookup_named(dll, sym).is_null(),
            "missing registered symbol {dll}!{sym}"
        );
    }
}

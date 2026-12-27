# Wine Loader Patchset (`LGPL-2.1-or-later`)

All files in this directory are licensed under **LGPL-2.1-or-later** so they remain upstreamable to Wine and Valve Proton without mixing copyleft terms with Krait's GPL-3.0-only core modules.

## Patches

| Patch | Target Modules | Purpose |
| :--- | :--- | :--- |
| `0001-ntdll-accept-IMAGE_SUBSYSTEM_XBOX-pe-images.patch` | `server/mapping.c`, `dlls/ntdll/unix/virtual.c`, `dlls/ntdll/loader.c` | Accept `IMAGE_SUBSYSTEM_XBOX` (`14` / `0x0E`) during PE32+ mapping and tag `PROCESS_IS_XBOX_GAMECORE` |
| `0002-apisetschema-add-gamecore-redirects.patch` | `dlls/apisetschema/`, `loader/wine.inf.in` | Add GameCore API-set contract redirections and builtin module defaults (`kernelx`, `xmem`, `d3d12_xs`, `xg_xs`, `dstorage_xs`, `xgameruntime`, `gameinput`, `etwplus`, `pixevt`) |
| `0003-ntdll-add-gamecore-unix-call-and-pre-io-hooks.patch` | `dlls/ntdll/loader.c`, `dlls/ntdll/unix/file.c`, `dlls/ntdll/unix/loader.c` | Initialize GameCore `G:\` PEB root, route `__wine_unix_call` for `kernelx`, and invoke pre-kernel-I/O UMA unprotect before `NtReadFile` writes |

## Applying to a Wine / Proton Source Tree

```bash
cd /path/to/wine
git am /path/to/krait/wine-patches/*.patch
```

Rebuild Wine/Proton normally after applying.

# vkd3d-proton Patchset (`LGPL-2.1-or-later`)

All files in this directory are licensed under **LGPL-2.1-or-later** so they remain upstreamable to `vkd3d-proton` without mixing copyleft terms with Krait's GPL-3.0-only core modules.

## Headers & Patches

| File | Target | Purpose |
| :--- | :--- | :--- |
| `include/vkd3d_proton_xs.h` | Public ABI header | Defines `vkd3d_xs_spirv_stage`, `IVkd3dProtonXsDevice`, direct SPIR-V PSO creation, UMA host-memory import, and `PresentX` swapchain configuration |
| `0001-vkd3d-add-direct-spirv-pipeline-injection-interface.patch` | `libs/vkd3d/device.c`, `libs/vkd3d/state.c` | Adds `CreateGraphicsPipelineStateSpirv` and `CreateComputePipelineStateSpirv` bypassing `dxil-spirv` |
| `0002-vkd3d-add-uma-host-memory-and-presentx-hooks.patch` | `libs/vkd3d/resource.c`, `libs/vkd3d/swapchain.c` | Adds `ImportUmaHostMemory` (`VK_EXT_external_memory_host`) and `ConfigurePresentXSwapchain` (VRR + HDR10) |

## Applying to a `vkd3d-proton` Source Tree

```bash
cd /path/to/vkd3d-proton
git am /path/to/krait/vkd3d-patches/*.patch
```

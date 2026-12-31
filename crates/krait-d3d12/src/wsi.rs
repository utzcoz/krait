// SPDX-License-Identifier: GPL-3.0-only
//! Optional Vulkan WSI swapchain presentation and `VK_EXT_hdr_metadata` integration.

use crate::objects::KraitHdr10Metadata;
use ash::vk;

/// Convert D3D12X/DXGI HDR10 metadata (1/50000 chromaticity primaries, 1/10000 min luminance)
/// into a Vulkan `VkHdrMetadataEXT` structure.
pub fn build_vk_hdr_metadata(hdr: &KraitHdr10Metadata) -> vk::HdrMetadataEXT<'static> {
    const CHROMA_SCALE: f32 = 1.0 / 50_000.0;
    const MIN_LUM_SCALE: f32 = 1.0 / 10_000.0;
    vk::HdrMetadataEXT::default()
        .display_primary_red(vk::XYColorEXT {
            x: f32::from(hdr.red_primary[0]) * CHROMA_SCALE,
            y: f32::from(hdr.red_primary[1]) * CHROMA_SCALE,
        })
        .display_primary_green(vk::XYColorEXT {
            x: f32::from(hdr.green_primary[0]) * CHROMA_SCALE,
            y: f32::from(hdr.green_primary[1]) * CHROMA_SCALE,
        })
        .display_primary_blue(vk::XYColorEXT {
            x: f32::from(hdr.blue_primary[0]) * CHROMA_SCALE,
            y: f32::from(hdr.blue_primary[1]) * CHROMA_SCALE,
        })
        .white_point(vk::XYColorEXT {
            x: f32::from(hdr.white_point[0]) * CHROMA_SCALE,
            y: f32::from(hdr.white_point[1]) * CHROMA_SCALE,
        })
        .max_luminance(hdr.max_mastering_luminance as f32)
        .min_luminance(hdr.min_mastering_luminance as f32 * MIN_LUM_SCALE)
        .max_content_light_level(f32::from(hdr.max_content_light_level))
        .max_frame_average_light_level(f32::from(hdr.max_frame_average_light_level))
}

pub struct WsiSwapchain {
    swapchain_loader: ash::khr::swapchain::Device,
    swapchain: vk::SwapchainKHR,
    hdr_loader: Option<ash::ext::hdr_metadata::Device>,
    present_count: u64,
    last_hdr: Option<vk::HdrMetadataEXT<'static>>,
}

unsafe impl Send for WsiSwapchain {}

impl WsiSwapchain {
    /// Attach to an already-created `VkSwapchainKHR` handle owned externally or by caller.
    pub fn from_existing(
        instance: &ash::Instance,
        device: &ash::Device,
        swapchain: vk::SwapchainKHR,
        enable_hdr_metadata: bool,
    ) -> Option<Self> {
        if swapchain == vk::SwapchainKHR::null() {
            return None;
        }
        let swapchain_loader = ash::khr::swapchain::Device::new(instance, device);
        let hdr_loader = if enable_hdr_metadata {
            Some(ash::ext::hdr_metadata::Device::new(instance, device))
        } else {
            None
        };
        Some(Self {
            swapchain_loader,
            swapchain,
            hdr_loader,
            present_count: 0,
            last_hdr: None,
        })
    }

    pub fn apply_hdr_metadata(&mut self, hdr: &KraitHdr10Metadata) -> bool {
        let meta = build_vk_hdr_metadata(hdr);
        self.last_hdr = Some(meta);
        if let Some(ref loader) = self.hdr_loader {
            let swapchains = [self.swapchain];
            let metadatas = [meta];
            unsafe {
                loader.set_hdr_metadata(&swapchains, &metadatas);
            }
            return true;
        }
        false
    }

    pub fn present_image(&mut self, queue: vk::Queue, image_index: u32) -> bool {
        let swapchains = [self.swapchain];
        let indices = [image_index];
        let info = vk::PresentInfoKHR::default()
            .swapchains(&swapchains)
            .image_indices(&indices);
        let ok = unsafe { self.swapchain_loader.queue_present(queue, &info) }.is_ok();
        if ok {
            self.present_count = self.present_count.saturating_add(1);
        }
        ok
    }

    pub fn present_count(&self) -> u64 {
        self.present_count
    }

    pub fn last_hdr(&self) -> Option<vk::HdrMetadataEXT<'static>> {
        self.last_hdr
    }
}

// SPDX-License-Identifier: GPL-3.0-only
#include "krait/xg_xs.hpp"

#include <algorithm>
#include <climits>
#include <cstring>

namespace krait {

namespace {

uint32_t Log2Floor(uint32_t v) {
    uint32_t r = 0;
    while (v > 1u) {
        v >>= 1u;
        ++r;
    }
    return r;
}

bool CheckedAddU64(uint64_t a, uint64_t b, uint64_t& out) {
    if (b > UINT64_MAX - a) {
        return false;
    }
    out = a + b;
    return true;
}

bool CheckedMulU64(uint64_t a, uint64_t b, uint64_t& out) {
    if (a != 0u && b > UINT64_MAX / a) {
        return false;
    }
    out = a * b;
    return true;
}

bool CheckedAlignUpU64(uint64_t v, uint64_t a, uint64_t& out) {
    if (a == 0u) {
        out = v;
        return true;
    }
    const uint64_t rem = v % a;
    if (rem == 0u) {
        out = v;
        return true;
    }
    return CheckedAddU64(v, a - rem, out);
}

bool CheckedAlignUpU32(uint64_t v, uint32_t a, uint32_t& out) {
    uint64_t aligned = 0u;
    if (!CheckedAlignUpU64(v, a, aligned) || aligned > UINT32_MAX) {
        return false;
    }
    out = static_cast<uint32_t>(aligned);
    return true;
}

bool IsValidSwizzleMode(uint32_t mode) {
    switch (mode) {
    case KRAIT_XG_SWIZZLE_LINEAR:
    case KRAIT_XG_SWIZZLE_4KB_S:
    case KRAIT_XG_SWIZZLE_4KB_D:
    case KRAIT_XG_SWIZZLE_64KB_S:
    case KRAIT_XG_SWIZZLE_64KB_D:
    case KRAIT_XG_SWIZZLE_64KB_S_T:
    case KRAIT_XG_SWIZZLE_64KB_D_T:
    case KRAIT_XG_SWIZZLE_4KB_S_X:
    case KRAIT_XG_SWIZZLE_64KB_S_X:
    case KRAIT_XG_SWIZZLE_64KB_D_X:
    case KRAIT_XG_SWIZZLE_64KB_R_X:
        return true;
    default:
        return false;
    }
}

uint32_t ComputeMicroIndex(uint32_t lx, uint32_t ly, uint32_t w_bits, uint32_t h_bits, uint32_t variant) {
    uint32_t idx = 0u;
    uint32_t out_bit = 0u;
    uint32_t x_bit = 0u;
    uint32_t y_bit = 0u;

    if (variant == 1u) {
        while (x_bit < w_bits || y_bit < h_bits) {
            if (x_bit < w_bits) {
                idx |= ((lx >> x_bit) & 1u) << out_bit++;
                ++x_bit;
            }
            if (y_bit < h_bits) {
                idx |= ((ly >> y_bit) & 1u) << out_bit++;
                ++y_bit;
            }
        }
    } else if (variant == 2u) {
        while (x_bit < w_bits || y_bit < h_bits) {
            if (y_bit < h_bits) {
                idx |= ((ly >> y_bit) & 1u) << out_bit++;
                ++y_bit;
            }
            if (x_bit < w_bits) {
                idx |= ((lx >> x_bit) & 1u) << out_bit++;
                ++x_bit;
            }
            if (x_bit < w_bits && (out_bit & 2u) != 0u) {
                idx |= ((lx >> x_bit) & 1u) << out_bit++;
                ++x_bit;
            }
        }
    } else {
        while (x_bit < w_bits || y_bit < h_bits) {
            if (y_bit < h_bits) {
                idx |= ((ly >> y_bit) & 1u) << out_bit++;
                ++y_bit;
            }
            if (x_bit < w_bits) {
                idx |= ((lx >> x_bit) & 1u) << out_bit++;
                ++x_bit;
            }
        }
    }
    return idx;
}

} // namespace

bool AddrLibGfx10::QueryFormatInfo(uint32_t format, KraitXgFormatInfo& out) {
    out = {};
    out.format = format;
    out.block_width = 1;
    out.block_height = 1;
    out.is_block_compressed = 0;

    switch (format) {
    case KRAIT_XG_FMT_R8_UNORM:
        out.bytes_per_element = 1;
        return true;
    case KRAIT_XG_FMT_R8G8_UNORM:
        out.bytes_per_element = 2;
        return true;
    case KRAIT_XG_FMT_R8G8B8A8_UNORM:
    case KRAIT_XG_FMT_B8G8R8A8_UNORM:
    case KRAIT_XG_FMT_R32_UINT:
    case KRAIT_XG_FMT_D32_FLOAT:
    case KRAIT_XG_FMT_D24_UNORM_S8_UINT:
    case KRAIT_XG_FMT_R10G10B10A2_UNORM:
    case KRAIT_XG_FMT_R11G11B10_FLOAT:
        out.bytes_per_element = 4;
        return true;
    case KRAIT_XG_FMT_R16G16B16A16_FLOAT:
        out.bytes_per_element = 8;
        return true;
    case KRAIT_XG_FMT_R32G32B32A32_FLOAT:
        out.bytes_per_element = 16;
        return true;
    case KRAIT_XG_FMT_BC1_UNORM:
    case KRAIT_XG_FMT_BC4_UNORM:
        out.bytes_per_element = 8;
        out.block_width = 4;
        out.block_height = 4;
        out.is_block_compressed = 1;
        return true;
    case KRAIT_XG_FMT_BC2_UNORM:
    case KRAIT_XG_FMT_BC3_UNORM:
    case KRAIT_XG_FMT_BC5_UNORM:
    case KRAIT_XG_FMT_BC6H_UF16:
    case KRAIT_XG_FMT_BC7_UNORM:
        out.bytes_per_element = 16;
        out.block_width = 4;
        out.block_height = 4;
        out.is_block_compressed = 1;
        return true;
    default:
        return false;
    }
}

bool AddrLibGfx10::ComputeTileParams(uint32_t swizzle_mode, uint32_t bytes_per_element, uint32_t device_type,
                                     Gfx10TileParams& out) {
    if (!IsValidSwizzleMode(swizzle_mode) || bytes_per_element == 0u ||
        (bytes_per_element & (bytes_per_element - 1u)) != 0u) {
        return false;
    }

    out = {};
    out.swizzle_mode = swizzle_mode;
    out.bytes_per_element = bytes_per_element;

    if (swizzle_mode == KRAIT_XG_SWIZZLE_LINEAR) {
        out.tile_bytes = bytes_per_element;
        out.tile_width_elements = 1;
        out.tile_height_elements = 1;
        return true;
    }

    const bool is_64k = swizzle_mode == KRAIT_XG_SWIZZLE_64KB_S || swizzle_mode == KRAIT_XG_SWIZZLE_64KB_D ||
                        swizzle_mode == KRAIT_XG_SWIZZLE_64KB_S_T || swizzle_mode == KRAIT_XG_SWIZZLE_64KB_D_T ||
                        swizzle_mode == KRAIT_XG_SWIZZLE_64KB_S_X || swizzle_mode == KRAIT_XG_SWIZZLE_64KB_D_X ||
                        swizzle_mode == KRAIT_XG_SWIZZLE_64KB_R_X;
    out.tile_bytes = is_64k ? 65536u : 4096u;

    const bool has_pipe_xor = swizzle_mode == KRAIT_XG_SWIZZLE_64KB_S_T || swizzle_mode == KRAIT_XG_SWIZZLE_64KB_D_T ||
                              swizzle_mode == KRAIT_XG_SWIZZLE_4KB_S_X || swizzle_mode == KRAIT_XG_SWIZZLE_64KB_S_X ||
                              swizzle_mode == KRAIT_XG_SWIZZLE_64KB_D_X || swizzle_mode == KRAIT_XG_SWIZZLE_64KB_R_X;

    if (swizzle_mode == KRAIT_XG_SWIZZLE_4KB_D || swizzle_mode == KRAIT_XG_SWIZZLE_64KB_D ||
        swizzle_mode == KRAIT_XG_SWIZZLE_64KB_D_T || swizzle_mode == KRAIT_XG_SWIZZLE_64KB_D_X) {
        out.variant = 1u;
    } else if (swizzle_mode == KRAIT_XG_SWIZZLE_64KB_R_X) {
        out.variant = 2u;
    } else {
        out.variant = 0u;
    }

    const uint32_t tile_elems = out.tile_bytes / bytes_per_element;
    out.elem_bits = Log2Floor(tile_elems);
    out.w_bits = (out.elem_bits + 1u) / 2u;
    out.h_bits = out.elem_bits - out.w_bits;
    out.tile_width_elements = 1u << out.w_bits;
    out.tile_height_elements = 1u << out.h_bits;

    if (has_pipe_xor) {
        const uint32_t hw_pipe_bits = (device_type == KRAIT_CONSOLE_DEVICE_SERIES_S) ? 3u : 4u;
        const uint32_t max_pipe_bits = is_64k ? hw_pipe_bits : std::min(hw_pipe_bits, 2u);
        out.pipe_bits = std::min(max_pipe_bits, out.elem_bits);
        out.pipe_mask = (1u << out.pipe_bits) - 1u;
        out.pipe_shift = (out.elem_bits >= out.pipe_bits) ? (out.elem_bits - out.pipe_bits) : 0u;
    }
    return true;
}

Gfx10SwizzleLut AddrLibGfx10::BuildSwizzleLut(const Gfx10TileParams& p) {
    Gfx10SwizzleLut lut{};
    lut.ox.resize(p.tile_width_elements, 0u);
    lut.oy.resize(p.tile_height_elements, 0u);
    for (uint32_t x = 0; x < p.tile_width_elements; ++x) {
        lut.ox[x] = ComputeMicroIndex(x, 0u, p.w_bits, p.h_bits, p.variant);
    }
    for (uint32_t y = 0; y < p.tile_height_elements; ++y) {
        lut.oy[y] = ComputeMicroIndex(0u, y, p.w_bits, p.h_bits, p.variant);
    }
    return lut;
}

uint32_t AddrLibGfx10::ComputeSwizzledElemIndex(const Gfx10TileParams& p, uint32_t lx, uint32_t ly, uint32_t tile_x,
                                                uint32_t tile_y, uint32_t base_pipe_xor) {
    uint32_t idx = ComputeMicroIndex(lx, ly, p.w_bits, p.h_bits, p.variant);
    if (p.pipe_mask != 0u) {
        const uint32_t tile_hash = (tile_x * 5u) ^ (tile_y * 3u) ^ base_pipe_xor;
        idx ^= (tile_hash & p.pipe_mask) << p.pipe_shift;
    }
    return idx;
}

uint32_t AddrLibGfx10::ComputePipeXorForMip(uint32_t swizzle_mode, uint32_t device_type, uint32_t mip_level,
                                            uint32_t array_slice) {
    const bool has_pipe_xor = swizzle_mode == KRAIT_XG_SWIZZLE_64KB_S_T || swizzle_mode == KRAIT_XG_SWIZZLE_64KB_D_T ||
                              swizzle_mode == KRAIT_XG_SWIZZLE_4KB_S_X || swizzle_mode == KRAIT_XG_SWIZZLE_64KB_S_X ||
                              swizzle_mode == KRAIT_XG_SWIZZLE_64KB_D_X || swizzle_mode == KRAIT_XG_SWIZZLE_64KB_R_X;
    if (!has_pipe_xor) {
        return 0u;
    }
    const uint32_t mask = (device_type == KRAIT_CONSOLE_DEVICE_SERIES_S) ? 0x7u : 0xFu;
    return ((mip_level * 3u) ^ (array_slice * 7u)) & mask;
}

bool AddrLibGfx10::ComputeSurfaceLayout(const KraitXgTexture2DDesc& desc, uint32_t device_type,
                                        KraitXgTextureLayout& out) {
    if (desc.width == 0u || desc.height == 0u || desc.array_size == 0u) {
        return false;
    }
    if (desc.mip_levels == 0u || desc.mip_levels > KRAIT_XG_MAX_MIP_LEVELS) {
        return false;
    }

    KraitXgFormatInfo fmt{};
    if (!QueryFormatInfo(desc.format, fmt)) {
        return false;
    }
    Gfx10TileParams tp{};
    if (!ComputeTileParams(desc.swizzle_mode, fmt.bytes_per_element, device_type, tp)) {
        return false;
    }

    out = {};
    out.swizzle_mode = desc.swizzle_mode;
    out.device_type =
        device_type == KRAIT_CONSOLE_DEVICE_SERIES_S ? KRAIT_CONSOLE_DEVICE_SERIES_S : KRAIT_CONSOLE_DEVICE_SERIES_X;
    out.mip_levels = desc.mip_levels;
    out.array_size = desc.array_size;

    uint64_t alignment = 256u;
    if (desc.swizzle_mode != KRAIT_XG_SWIZZLE_LINEAR) {
        alignment = tp.tile_bytes;
    }
    out.alignment_bytes = alignment;

    uint64_t cursor = 0u;
    for (uint32_t mip = 0; mip < desc.mip_levels; ++mip) {
        const uint32_t mip_w = std::max(1u, desc.width >> mip);
        const uint32_t mip_h = std::max(1u, desc.height >> mip);
        const uint64_t w_elems64 = (static_cast<uint64_t>(mip_w) + fmt.block_width - 1u) / fmt.block_width;
        const uint64_t h_elems64 = (static_cast<uint64_t>(mip_h) + fmt.block_height - 1u) / fmt.block_height;
        if (w_elems64 > UINT32_MAX || h_elems64 > UINT32_MAX) {
            return false;
        }
        const uint32_t w_elems = static_cast<uint32_t>(w_elems64);
        const uint32_t h_elems = static_cast<uint32_t>(h_elems64);

        KraitXgMipLayout& m = out.mips[mip];
        m.width_pixels = mip_w;
        m.height_pixels = mip_h;
        m.width_elements = w_elems;
        m.height_elements = h_elems;
        m.tile_width_elements = tp.tile_width_elements;
        m.tile_height_elements = tp.tile_height_elements;
        m.tile_bytes = tp.tile_bytes;
        m.pipe_xor_bits = ComputePipeXorForMip(desc.swizzle_mode, out.device_type, mip, 0u);
        m.reserved = 0u;

        if (desc.swizzle_mode == KRAIT_XG_SWIZZLE_LINEAR) {
            m.padded_width_elements = w_elems;
            m.padded_height_elements = h_elems;
            uint64_t raw_row = 0u;
            if (!CheckedMulU64(w_elems64, fmt.bytes_per_element, raw_row) ||
                !CheckedAlignUpU32(raw_row, 256u, m.row_pitch_bytes) ||
                !CheckedMulU64(m.row_pitch_bytes, h_elems, m.slice_pitch_bytes) ||
                !CheckedAlignUpU64(cursor, 256u, cursor)) {
                return false;
            }
        } else {
            uint64_t row_bytes64 = 0u;
            if (!CheckedAlignUpU32(w_elems64, tp.tile_width_elements, m.padded_width_elements) ||
                !CheckedAlignUpU32(h_elems64, tp.tile_height_elements, m.padded_height_elements) ||
                !CheckedMulU64(m.padded_width_elements, fmt.bytes_per_element, row_bytes64) ||
                row_bytes64 > UINT32_MAX ||
                !CheckedMulU64(row_bytes64, m.padded_height_elements, m.slice_pitch_bytes) ||
                !CheckedAlignUpU64(cursor, tp.tile_bytes, cursor)) {
                return false;
            }
            m.row_pitch_bytes = static_cast<uint32_t>(row_bytes64);
        }
        m.offset_bytes = cursor;
        uint64_t mip_bytes = 0u;
        if (!CheckedMulU64(m.slice_pitch_bytes, desc.array_size, mip_bytes) ||
            !CheckedAddU64(cursor, mip_bytes, cursor)) {
            return false;
        }
    }

    if (!CheckedAlignUpU64(cursor, alignment, out.total_size_bytes)) {
        return false;
    }
    return true;
}

bool AddrLibGfx10::ComputeSurfaceLayout3D(const KraitXgTexture3DDesc& desc, uint32_t device_type,
                                          KraitXgTextureLayout& out) {
    if (desc.width == 0u || desc.height == 0u || desc.depth == 0u) {
        return false;
    }
    if (desc.mip_levels == 0u || desc.mip_levels > KRAIT_XG_MAX_MIP_LEVELS) {
        return false;
    }
    KraitXgFormatInfo fmt{};
    Gfx10TileParams tp{};
    if (!QueryFormatInfo(desc.format, fmt) ||
        !ComputeTileParams(desc.swizzle_mode, fmt.bytes_per_element, device_type, tp)) {
        return false;
    }
    out = {};
    out.swizzle_mode = desc.swizzle_mode;
    out.device_type =
        device_type == KRAIT_CONSOLE_DEVICE_SERIES_S ? KRAIT_CONSOLE_DEVICE_SERIES_S : KRAIT_CONSOLE_DEVICE_SERIES_X;
    out.mip_levels = desc.mip_levels;
    out.array_size = desc.depth;
    const uint64_t alignment = (desc.swizzle_mode == KRAIT_XG_SWIZZLE_LINEAR) ? 256u : tp.tile_bytes;
    out.alignment_bytes = alignment;

    uint64_t cursor = 0u;
    for (uint32_t mip = 0; mip < desc.mip_levels; ++mip) {
        const uint32_t mip_w = std::max(1u, desc.width >> mip);
        const uint32_t mip_h = std::max(1u, desc.height >> mip);
        const uint32_t mip_d = std::max(1u, desc.depth >> mip);
        const uint64_t w_elems64 = (static_cast<uint64_t>(mip_w) + fmt.block_width - 1u) / fmt.block_width;
        const uint64_t h_elems64 = (static_cast<uint64_t>(mip_h) + fmt.block_height - 1u) / fmt.block_height;
        if (w_elems64 > UINT32_MAX || h_elems64 > UINT32_MAX) {
            return false;
        }
        const uint32_t w_elems = static_cast<uint32_t>(w_elems64);
        const uint32_t h_elems = static_cast<uint32_t>(h_elems64);

        KraitXgMipLayout& m = out.mips[mip];
        m.width_pixels = mip_w;
        m.height_pixels = mip_h;
        m.width_elements = w_elems;
        m.height_elements = h_elems;
        m.tile_width_elements = tp.tile_width_elements;
        m.tile_height_elements = tp.tile_height_elements;
        m.tile_bytes = tp.tile_bytes;
        m.pipe_xor_bits = ComputePipeXorForMip(desc.swizzle_mode, out.device_type, mip, 0u);
        m.reserved = mip_d;
        if (desc.swizzle_mode == KRAIT_XG_SWIZZLE_LINEAR) {
            m.padded_width_elements = w_elems;
            m.padded_height_elements = h_elems;
            uint64_t raw_row = 0u;
            if (!CheckedMulU64(w_elems64, fmt.bytes_per_element, raw_row) ||
                !CheckedAlignUpU32(raw_row, 256u, m.row_pitch_bytes) ||
                !CheckedMulU64(m.row_pitch_bytes, h_elems, m.slice_pitch_bytes) ||
                !CheckedAlignUpU64(cursor, 256u, cursor)) {
                return false;
            }
        } else {
            uint64_t row_bytes64 = 0u;
            if (!CheckedAlignUpU32(w_elems64, tp.tile_width_elements, m.padded_width_elements) ||
                !CheckedAlignUpU32(h_elems64, tp.tile_height_elements, m.padded_height_elements) ||
                !CheckedMulU64(m.padded_width_elements, fmt.bytes_per_element, row_bytes64) ||
                row_bytes64 > UINT32_MAX ||
                !CheckedMulU64(row_bytes64, m.padded_height_elements, m.slice_pitch_bytes) ||
                !CheckedAlignUpU64(cursor, tp.tile_bytes, cursor)) {
                return false;
            }
            m.row_pitch_bytes = static_cast<uint32_t>(row_bytes64);
        }
        m.offset_bytes = cursor;
        uint64_t mip_bytes = 0u;
        if (!CheckedMulU64(m.slice_pitch_bytes, mip_d, mip_bytes) || !CheckedAddU64(cursor, mip_bytes, cursor)) {
            return false;
        }
    }
    if (!CheckedAlignUpU64(cursor, alignment, out.total_size_bytes)) {
        return false;
    }
    return true;
}

bool AddrLibGfx10::CopyLinearToTiledCpu(const KraitXgTexture2DDesc& desc, const KraitXgTextureLayout& layout,
                                        uint32_t mip_level, uint32_t array_slice, const void* linear_src,
                                        uint32_t linear_row_pitch, void* tiled_dst, uint64_t tiled_dst_size) {
    if (!linear_src || !tiled_dst || mip_level >= layout.mip_levels || array_slice >= layout.array_size) {
        return false;
    }
    KraitXgFormatInfo fmt{};
    Gfx10TileParams tp{};
    if (!QueryFormatInfo(desc.format, fmt) ||
        !ComputeTileParams(layout.swizzle_mode, fmt.bytes_per_element, layout.device_type, tp)) {
        return false;
    }

    const KraitXgMipLayout& m = layout.mips[mip_level];
    if (m.reserved != 0u && array_slice >= m.reserved) {
        return false;
    }
    if (m.slice_pitch_bytes == 0u || m.offset_bytes > tiled_dst_size ||
        array_slice >= (tiled_dst_size - m.offset_bytes) / m.slice_pitch_bytes) {
        return false;
    }
    uint64_t min_row_bytes = 0u;
    if (!CheckedMulU64(m.width_elements, fmt.bytes_per_element, min_row_bytes) || linear_row_pitch < min_row_bytes) {
        return false;
    }
    if (m.padded_width_elements < m.width_elements || m.padded_height_elements < m.height_elements) {
        return false;
    }
    const uint64_t slice_offset = m.offset_bytes + m.slice_pitch_bytes * array_slice;

    const auto* src_bytes = static_cast<const uint8_t*>(linear_src);
    auto* dst_bytes = static_cast<uint8_t*>(tiled_dst) + slice_offset;

    if (layout.swizzle_mode == KRAIT_XG_SWIZZLE_LINEAR) {
        uint64_t req_slice = 0u;
        if (m.row_pitch_bytes < min_row_bytes || !CheckedMulU64(m.row_pitch_bytes, m.height_elements, req_slice) ||
            m.slice_pitch_bytes < req_slice) {
            return false;
        }
        const size_t copy_row = static_cast<size_t>(min_row_bytes);
        for (uint32_t y = 0; y < m.height_elements; ++y) {
            std::memcpy(dst_bytes + static_cast<size_t>(y) * m.row_pitch_bytes,
                        src_bytes + static_cast<size_t>(y) * linear_row_pitch, copy_row);
        }
        return true;
    }

    if ((m.padded_width_elements % tp.tile_width_elements) != 0u ||
        (m.padded_height_elements % tp.tile_height_elements) != 0u) {
        return false;
    }
    const uint32_t row_tiles = m.padded_width_elements / tp.tile_width_elements;
    const uint32_t col_tiles = m.padded_height_elements / tp.tile_height_elements;
    uint64_t total_tiles = 0u;
    uint64_t req_slice = 0u;
    if (!CheckedMulU64(row_tiles, col_tiles, total_tiles) || !CheckedMulU64(total_tiles, tp.tile_bytes, req_slice) ||
        m.slice_pitch_bytes < req_slice) {
        return false;
    }

    std::memset(dst_bytes, 0, static_cast<size_t>(m.slice_pitch_bytes));
    const Gfx10SwizzleLut lut = BuildSwizzleLut(tp);
    const uint32_t base_xor = ComputePipeXorForMip(layout.swizzle_mode, layout.device_type, mip_level, array_slice);

    for (uint32_t y = 0; y < m.height_elements; ++y) {
        const uint32_t tile_y = y / tp.tile_height_elements;
        const uint32_t ly = y % tp.tile_height_elements;
        const uint32_t oy = lut.oy[ly];
        const uint8_t* src_row = src_bytes + static_cast<size_t>(y) * linear_row_pitch;
        for (uint32_t x = 0; x < m.width_elements; ++x) {
            const uint32_t tile_x = x / tp.tile_width_elements;
            const uint32_t lx = x % tp.tile_width_elements;
            const uint32_t pipe_xor =
                tp.pipe_mask != 0u ? ((((tile_x * 5u) ^ (tile_y * 3u) ^ base_xor) & tp.pipe_mask) << tp.pipe_shift)
                                   : 0u;
            const uint32_t elem_idx = lut.ox[lx] ^ oy ^ pipe_xor;
            const uint64_t tile_index = static_cast<uint64_t>(tile_y) * row_tiles + tile_x;
            const uint64_t dst_off =
                tile_index * tp.tile_bytes + static_cast<uint64_t>(elem_idx) * fmt.bytes_per_element;
            std::memcpy(dst_bytes + dst_off, src_row + static_cast<size_t>(x) * fmt.bytes_per_element,
                        fmt.bytes_per_element);
        }
    }
    return true;
}

bool AddrLibGfx10::CopyTiledToLinearCpu(const KraitXgTexture2DDesc& desc, const KraitXgTextureLayout& layout,
                                        uint32_t mip_level, uint32_t array_slice, const void* tiled_src,
                                        uint64_t tiled_src_size, void* linear_dst, uint32_t linear_row_pitch) {
    if (!tiled_src || !linear_dst || mip_level >= layout.mip_levels || array_slice >= layout.array_size) {
        return false;
    }
    KraitXgFormatInfo fmt{};
    Gfx10TileParams tp{};
    if (!QueryFormatInfo(desc.format, fmt) ||
        !ComputeTileParams(layout.swizzle_mode, fmt.bytes_per_element, layout.device_type, tp)) {
        return false;
    }

    const KraitXgMipLayout& m = layout.mips[mip_level];
    if (m.reserved != 0u && array_slice >= m.reserved) {
        return false;
    }
    if (m.slice_pitch_bytes == 0u || m.offset_bytes > tiled_src_size ||
        array_slice >= (tiled_src_size - m.offset_bytes) / m.slice_pitch_bytes) {
        return false;
    }
    uint64_t min_row_bytes = 0u;
    if (!CheckedMulU64(m.width_elements, fmt.bytes_per_element, min_row_bytes) || linear_row_pitch < min_row_bytes) {
        return false;
    }
    if (m.padded_width_elements < m.width_elements || m.padded_height_elements < m.height_elements) {
        return false;
    }
    const uint64_t slice_offset = m.offset_bytes + m.slice_pitch_bytes * array_slice;

    const auto* src_bytes = static_cast<const uint8_t*>(tiled_src) + slice_offset;
    auto* dst_bytes = static_cast<uint8_t*>(linear_dst);

    if (layout.swizzle_mode == KRAIT_XG_SWIZZLE_LINEAR) {
        uint64_t req_slice = 0u;
        if (m.row_pitch_bytes < min_row_bytes || !CheckedMulU64(m.row_pitch_bytes, m.height_elements, req_slice) ||
            m.slice_pitch_bytes < req_slice) {
            return false;
        }
        const size_t copy_row = static_cast<size_t>(min_row_bytes);
        for (uint32_t y = 0; y < m.height_elements; ++y) {
            std::memcpy(dst_bytes + static_cast<size_t>(y) * linear_row_pitch,
                        src_bytes + static_cast<size_t>(y) * m.row_pitch_bytes, copy_row);
        }
        return true;
    }

    if ((m.padded_width_elements % tp.tile_width_elements) != 0u ||
        (m.padded_height_elements % tp.tile_height_elements) != 0u) {
        return false;
    }
    const uint32_t row_tiles = m.padded_width_elements / tp.tile_width_elements;
    const uint32_t col_tiles = m.padded_height_elements / tp.tile_height_elements;
    uint64_t total_tiles = 0u;
    uint64_t req_slice = 0u;
    if (!CheckedMulU64(row_tiles, col_tiles, total_tiles) || !CheckedMulU64(total_tiles, tp.tile_bytes, req_slice) ||
        m.slice_pitch_bytes < req_slice) {
        return false;
    }

    const Gfx10SwizzleLut lut = BuildSwizzleLut(tp);
    const uint32_t base_xor = ComputePipeXorForMip(layout.swizzle_mode, layout.device_type, mip_level, array_slice);

    for (uint32_t y = 0; y < m.height_elements; ++y) {
        const uint32_t tile_y = y / tp.tile_height_elements;
        const uint32_t ly = y % tp.tile_height_elements;
        const uint32_t oy = lut.oy[ly];
        uint8_t* dst_row = dst_bytes + static_cast<size_t>(y) * linear_row_pitch;
        for (uint32_t x = 0; x < m.width_elements; ++x) {
            const uint32_t tile_x = x / tp.tile_width_elements;
            const uint32_t lx = x % tp.tile_width_elements;
            const uint32_t pipe_xor =
                tp.pipe_mask != 0u ? ((((tile_x * 5u) ^ (tile_y * 3u) ^ base_xor) & tp.pipe_mask) << tp.pipe_shift)
                                   : 0u;
            const uint32_t elem_idx = lut.ox[lx] ^ oy ^ pipe_xor;
            const uint64_t tile_index = static_cast<uint64_t>(tile_y) * row_tiles + tile_x;
            const uint64_t src_off =
                tile_index * tp.tile_bytes + static_cast<uint64_t>(elem_idx) * fmt.bytes_per_element;
            std::memcpy(dst_row + static_cast<size_t>(x) * fmt.bytes_per_element, src_bytes + src_off,
                        fmt.bytes_per_element);
        }
    }
    return true;
}

} // namespace krait

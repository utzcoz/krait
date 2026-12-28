// SPDX-License-Identifier: GPL-3.0-only

use crate::types::*;

pub fn data_type_byte_size(data_type: u32) -> usize {
    match data_type {
        DML_TENSOR_DATA_TYPE_FLOAT32 | DML_TENSOR_DATA_TYPE_UINT32 | DML_TENSOR_DATA_TYPE_INT32 => {
            4
        }
        DML_TENSOR_DATA_TYPE_FLOAT16 | DML_TENSOR_DATA_TYPE_UINT16 | DML_TENSOR_DATA_TYPE_INT16 => {
            2
        }
        DML_TENSOR_DATA_TYPE_UINT8 | DML_TENSOR_DATA_TYPE_INT8 => 1,
        DML_TENSOR_DATA_TYPE_FLOAT64 | DML_TENSOR_DATA_TYPE_UINT64 | DML_TENSOR_DATA_TYPE_INT64 => {
            8
        }
        _ => 0,
    }
}

pub fn tensor_element_count(desc: &DmlBufferTensorDesc) -> usize {
    let dims = (desc.dimension_count as usize).clamp(1, 4);
    let mut n = 1usize;
    for &sz in desc.sizes.iter().take(dims) {
        n = n.saturating_mul(sz.max(1) as usize);
    }
    n
}

pub fn compute_tensor_byte_size(desc: &DmlBufferTensorDesc) -> u64 {
    let elem = data_type_byte_size(desc.data_type) as u64;
    let raw = elem.saturating_mul(tensor_element_count(desc) as u64);
    (raw + 3) & !3
}

pub fn execute_operator_cpu(desc: &DmlOperatorDesc, inputs: &[&[u8]], output: &mut [u8]) -> bool {
    let n_out = tensor_element_count(&desc.output_desc);
    match desc.op_type {
        DML_OPERATOR_IDENTITY => {
            if inputs.is_empty() {
                return false;
            }
            let n = inputs[0].len().min(output.len());
            output[..n].copy_from_slice(&inputs[0][..n]);
            true
        }
        DML_OPERATOR_ELEMENT_WISE_ADD
        | DML_OPERATOR_ELEMENT_WISE_SUBTRACT
        | DML_OPERATOR_ELEMENT_WISE_MULTIPLY
        | DML_OPERATOR_ELEMENT_WISE_DIVIDE => {
            if inputs.len() < 2 {
                return false;
            }
            let a = read_f32_slice(inputs[0], n_out);
            let b = read_f32_slice(inputs[1], n_out);
            let mut res = vec![0.0f32; n_out];
            for i in 0..n_out {
                res[i] = match desc.op_type {
                    DML_OPERATOR_ELEMENT_WISE_ADD => a[i] + b[i],
                    DML_OPERATOR_ELEMENT_WISE_SUBTRACT => a[i] - b[i],
                    DML_OPERATOR_ELEMENT_WISE_MULTIPLY => a[i] * b[i],
                    _ => {
                        if b[i] == 0.0 {
                            0.0
                        } else {
                            a[i] / b[i]
                        }
                    }
                };
            }
            write_f32_slice(&res, output)
        }
        DML_OPERATOR_ELEMENT_WISE_RELU | DML_OPERATOR_ACTIVATION_RELU => {
            if inputs.is_empty() {
                return false;
            }
            let a = read_f32_slice(inputs[0], n_out);
            let res: Vec<f32> = a.into_iter().map(|v| v.max(0.0)).collect();
            write_f32_slice(&res, output)
        }
        DML_OPERATOR_ACTIVATION_LEAKY_RELU => {
            if inputs.is_empty() {
                return false;
            }
            let a = read_f32_slice(inputs[0], n_out);
            let res: Vec<f32> = a
                .into_iter()
                .map(|v| if v >= 0.0 { v } else { v * desc.alpha })
                .collect();
            write_f32_slice(&res, output)
        }
        DML_OPERATOR_ELEMENT_WISE_SIGMOID | DML_OPERATOR_ACTIVATION_SIGMOID => {
            if inputs.is_empty() {
                return false;
            }
            let a = read_f32_slice(inputs[0], n_out);
            let res: Vec<f32> = a.into_iter().map(|v| 1.0 / (1.0 + (-v).exp())).collect();
            write_f32_slice(&res, output)
        }
        DML_OPERATOR_ELEMENT_WISE_TANH => {
            if inputs.is_empty() {
                return false;
            }
            let a = read_f32_slice(inputs[0], n_out);
            let res: Vec<f32> = a.into_iter().map(f32::tanh).collect();
            write_f32_slice(&res, output)
        }
        DML_OPERATOR_ELEMENT_WISE_CLIP => {
            if inputs.is_empty() {
                return false;
            }
            let a = read_f32_slice(inputs[0], n_out);
            let res: Vec<f32> = a
                .into_iter()
                .map(|v| v.clamp(desc.clip_min, desc.clip_max))
                .collect();
            write_f32_slice(&res, output)
        }
        DML_OPERATOR_ACTIVATION_SOFTMAX => {
            if inputs.is_empty() || n_out == 0 {
                return false;
            }
            let a = read_f32_slice(inputs[0], n_out);
            let max_v = a.iter().copied().fold(f32::NEG_INFINITY, f32::max);
            let exps: Vec<f32> = a.into_iter().map(|v| (v - max_v).exp()).collect();
            let sum: f32 = exps.iter().sum();
            let denom = if sum > 0.0 { sum } else { 1.0 };
            let res: Vec<f32> = exps.into_iter().map(|e| e / denom).collect();
            write_f32_slice(&res, output)
        }
        DML_OPERATOR_GEMM => execute_gemm(desc, inputs, output),
        DML_OPERATOR_CONVOLUTION => execute_conv2d(desc, inputs, output),
        DML_OPERATOR_REDUCE => execute_reduce(desc, inputs, output),
        DML_OPERATOR_CAST => execute_cast(desc, inputs, output),
        DML_OPERATOR_RESAMPLE => execute_resample(desc, inputs, output),
        DML_OPERATOR_ACTIVATION_GELU => {
            if inputs.is_empty() {
                return false;
            }
            const SQRT_2_OVER_PI: f32 = 0.797_884_6;
            let a = read_f32_slice(inputs[0], n_out);
            let res: Vec<f32> = a
                .into_iter()
                .map(|x| {
                    let inner = SQRT_2_OVER_PI * (x + 0.044_715 * x * x * x);
                    0.5 * x * (1.0 + inner.tanh())
                })
                .collect();
            write_f32_slice(&res, output)
        }
        DML_OPERATOR_MAX_POOLING => execute_pool2d(desc, inputs, output, false),
        DML_OPERATOR_AVERAGE_POOLING => execute_pool2d(desc, inputs, output, true),
        DML_OPERATOR_BATCH_NORMALIZATION => execute_batch_norm(desc, inputs, output),
        DML_OPERATOR_LAYER_NORMALIZATION => execute_layer_norm(desc, inputs, output),
        DML_OPERATOR_JOIN => execute_join(inputs, output, n_out),
        DML_OPERATOR_SLICE => execute_slice(desc, inputs, output, n_out),
        DML_OPERATOR_TRANSPOSE => execute_transpose(desc, inputs, output),
        _ => false,
    }
}

fn read_f32_slice(bytes: &[u8], count: usize) -> Vec<f32> {
    let mut out = vec![0.0f32; count];
    let avail = (bytes.len() / 4).min(count);
    for (i, slot) in out.iter_mut().take(avail).enumerate() {
        let mut b = [0u8; 4];
        b.copy_from_slice(&bytes[i * 4..i * 4 + 4]);
        *slot = f32::from_le_bytes(b);
    }
    out
}

fn write_f32_slice(vals: &[f32], out: &mut [u8]) -> bool {
    let needed = vals.len() * 4;
    if out.len() < needed {
        return false;
    }
    for (i, &v) in vals.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
    }
    true
}

fn execute_gemm(desc: &DmlOperatorDesc, inputs: &[&[u8]], output: &mut [u8]) -> bool {
    if inputs.len() < 2 {
        return false;
    }
    let m = desc.input_descs[0].sizes[0].max(1) as usize;
    let k = desc.input_descs[0].sizes[1].max(1) as usize;
    let n = desc.input_descs[1].sizes[1].max(1) as usize;
    let a = read_f32_slice(inputs[0], m * k);
    let b = read_f32_slice(inputs[1], k * n);
    let c = if inputs.len() >= 3 {
        Some(read_f32_slice(inputs[2], m * n))
    } else {
        None
    };
    let mut out = vec![0.0f32; m * n];
    for row in 0..m {
        for col in 0..n {
            let mut acc = 0.0f32;
            for p in 0..k {
                acc += a[row * k + p] * b[p * n + col];
            }
            acc *= desc.alpha;
            if let Some(ref cv) = c {
                acc += desc.beta * cv[row * n + col];
            }
            out[row * n + col] = acc;
        }
    }
    write_f32_slice(&out, output)
}

fn execute_conv2d(desc: &DmlOperatorDesc, inputs: &[&[u8]], output: &mut [u8]) -> bool {
    if inputs.len() < 2 {
        return false;
    }
    // NCHW layout: sizes = [N, C, H, W]
    let in_c = desc.input_descs[0].sizes[1].max(1) as usize;
    let in_h = desc.input_descs[0].sizes[2].max(1) as usize;
    let in_w = desc.input_descs[0].sizes[3].max(1) as usize;
    let out_c = desc.input_descs[1].sizes[0].max(1) as usize;
    let kh = desc.input_descs[1].sizes[2].max(1) as usize;
    let kw = desc.input_descs[1].sizes[3].max(1) as usize;
    if kh > in_h || kw > in_w {
        return false;
    }
    let out_h = in_h - kh + 1;
    let out_w = in_w - kw + 1;
    let x = read_f32_slice(inputs[0], in_c * in_h * in_w);
    let w = read_f32_slice(inputs[1], out_c * in_c * kh * kw);
    let bias = if inputs.len() >= 3 {
        Some(read_f32_slice(inputs[2], out_c))
    } else {
        None
    };
    let mut out = vec![0.0f32; out_c * out_h * out_w];
    for oc in 0..out_c {
        for oy in 0..out_h {
            for ox in 0..out_w {
                let mut acc = bias.as_ref().map_or(0.0, |b| b[oc]);
                for ic in 0..in_c {
                    for ky in 0..kh {
                        for kx in 0..kw {
                            let xv = x[ic * in_h * in_w + (oy + ky) * in_w + (ox + kx)];
                            let wv = w[oc * in_c * kh * kw + ic * kh * kw + ky * kw + kx];
                            acc += xv * wv;
                        }
                    }
                }
                out[oc * out_h * out_w + oy * out_w + ox] = acc;
            }
        }
    }
    write_f32_slice(&out, output)
}

fn execute_reduce(desc: &DmlOperatorDesc, inputs: &[&[u8]], output: &mut [u8]) -> bool {
    if inputs.is_empty() {
        return false;
    }
    let count = tensor_element_count(&desc.input_descs[0]);
    if count == 0 {
        return false;
    }
    let a = read_f32_slice(inputs[0], count);
    let val = match desc.reduce_function {
        DML_REDUCE_FUNCTION_SUM => a.iter().sum(),
        DML_REDUCE_FUNCTION_AVERAGE => a.iter().sum::<f32>() / (count as f32),
        DML_REDUCE_FUNCTION_MIN => a.iter().copied().fold(f32::INFINITY, f32::min),
        DML_REDUCE_FUNCTION_MAX => a.iter().copied().fold(f32::NEG_INFINITY, f32::max),
        _ => return false,
    };
    write_f32_slice(&[val], output)
}

fn execute_cast(desc: &DmlOperatorDesc, inputs: &[&[u8]], output: &mut [u8]) -> bool {
    if inputs.is_empty() {
        return false;
    }
    let n = tensor_element_count(&desc.output_desc);
    match (desc.src_data_type, desc.dst_data_type) {
        (DML_TENSOR_DATA_TYPE_FLOAT32, DML_TENSOR_DATA_TYPE_INT32) => {
            if output.len() < n * 4 {
                return false;
            }
            let src = read_f32_slice(inputs[0], n);
            for (i, &v) in src.iter().enumerate() {
                output[i * 4..i * 4 + 4].copy_from_slice(&(v as i32).to_le_bytes());
            }
            true
        }
        (DML_TENSOR_DATA_TYPE_INT32, DML_TENSOR_DATA_TYPE_FLOAT32) => {
            if inputs[0].len() < n * 4 || output.len() < n * 4 {
                return false;
            }
            let mut vals = vec![0.0f32; n];
            for (i, slot) in vals.iter_mut().enumerate() {
                let mut b = [0u8; 4];
                b.copy_from_slice(&inputs[0][i * 4..i * 4 + 4]);
                *slot = i32::from_le_bytes(b) as f32;
            }
            write_f32_slice(&vals, output)
        }
        (a, b) if a == b => {
            let len = inputs[0].len().min(output.len());
            output[..len].copy_from_slice(&inputs[0][..len]);
            true
        }
        _ => false,
    }
}

fn execute_resample(desc: &DmlOperatorDesc, inputs: &[&[u8]], output: &mut [u8]) -> bool {
    if inputs.is_empty() {
        return false;
    }
    let in_w = desc.input_descs[0].sizes[0].max(1) as usize;
    let out_w = desc.output_desc.sizes[0].max(1) as usize;
    let src = read_f32_slice(inputs[0], in_w);
    let mut dst = vec![0.0f32; out_w];
    if desc.interpolation_mode == DML_INTERPOLATION_LINEAR && in_w > 1 && out_w > 1 {
        let scale = (in_w - 1) as f32 / (out_w - 1) as f32;
        for (i, slot) in dst.iter_mut().enumerate() {
            let pos = (i as f32) * scale;
            let lo = (pos.floor() as usize).min(in_w - 1);
            let hi = (lo + 1).min(in_w - 1);
            let frac = pos - (lo as f32);
            *slot = src[lo] * (1.0 - frac) + src[hi] * frac;
        }
    } else {
        for (i, slot) in dst.iter_mut().enumerate() {
            let idx = (i * in_w / out_w).min(in_w - 1);
            *slot = src[idx];
        }
    }
    write_f32_slice(&dst, output)
}

fn execute_pool2d(
    desc: &DmlOperatorDesc,
    inputs: &[&[u8]],
    output: &mut [u8],
    is_avg: bool,
) -> bool {
    if inputs.is_empty() {
        return false;
    }
    let n = desc.input_descs[0].sizes[0].max(1) as usize;
    let c = desc.input_descs[0].sizes[1].max(1) as usize;
    let in_h = desc.input_descs[0].sizes[2].max(1) as usize;
    let in_w = desc.input_descs[0].sizes[3].max(1) as usize;
    let out_h = desc.output_desc.sizes[2].max(1) as usize;
    let out_w = desc.output_desc.sizes[3].max(1) as usize;
    let kh = (in_h / out_h).max(1);
    let kw = (in_w / out_w).max(1);
    let x = read_f32_slice(inputs[0], n * c * in_h * in_w);
    let mut out = vec![0.0f32; n * c * out_h * out_w];
    for bi in 0..n {
        for ci in 0..c {
            let in_base = (bi * c + ci) * in_h * in_w;
            let out_base = (bi * c + ci) * out_h * out_w;
            for oh in 0..out_h {
                for ow in 0..out_w {
                    let h0 = oh * kh;
                    let w0 = ow * kw;
                    let h1 = (h0 + kh).min(in_h);
                    let w1 = (w0 + kw).min(in_w);
                    let mut acc = if is_avg { 0.0f32 } else { f32::NEG_INFINITY };
                    let mut cnt = 0usize;
                    for ih in h0..h1 {
                        for iw in w0..w1 {
                            let v = x[in_base + ih * in_w + iw];
                            if is_avg {
                                acc += v;
                            } else if v > acc {
                                acc = v;
                            }
                            cnt += 1;
                        }
                    }
                    out[out_base + oh * out_w + ow] = if is_avg && cnt > 0 {
                        acc / (cnt as f32)
                    } else if cnt > 0 {
                        acc
                    } else {
                        0.0
                    };
                }
            }
        }
    }
    write_f32_slice(&out, output)
}

fn execute_batch_norm(desc: &DmlOperatorDesc, inputs: &[&[u8]], output: &mut [u8]) -> bool {
    if inputs.is_empty() {
        return false;
    }
    let n = desc.input_descs[0].sizes[0].max(1) as usize;
    let c = desc.input_descs[0].sizes[1].max(1) as usize;
    let h = desc.input_descs[0].sizes[2].max(1) as usize;
    let w = desc.input_descs[0].sizes[3].max(1) as usize;
    let spatial = h * w;
    let total = n * c * spatial;
    let eps = if desc.alpha > 0.0 { desc.alpha } else { 1e-5 };
    let x = read_f32_slice(inputs[0], total);
    let (mean, var) = if inputs.len() >= 3 {
        (read_f32_slice(inputs[1], c), read_f32_slice(inputs[2], c))
    } else {
        let mut m = vec![0.0f32; c];
        let mut v = vec![0.0f32; c];
        let denom = (n * spatial).max(1) as f32;
        for bi in 0..n {
            for (ci, m_slot) in m.iter_mut().enumerate().take(c) {
                let base = (bi * c + ci) * spatial;
                for s in 0..spatial {
                    *m_slot += x[base + s];
                }
            }
        }
        for mv in &mut m {
            *mv /= denom;
        }
        for bi in 0..n {
            for (ci, v_slot) in v.iter_mut().enumerate().take(c) {
                let base = (bi * c + ci) * spatial;
                for s in 0..spatial {
                    let d = x[base + s] - m[ci];
                    *v_slot += d * d;
                }
            }
        }
        for vv in &mut v {
            *vv /= denom;
        }
        (m, v)
    };
    let scale = if inputs.len() >= 4 {
        read_f32_slice(inputs[3], c)
    } else {
        vec![1.0f32; c]
    };
    let bias = if inputs.len() >= 5 {
        read_f32_slice(inputs[4], c)
    } else {
        vec![0.0f32; c]
    };
    let mut out = vec![0.0f32; total];
    for bi in 0..n {
        for ci in 0..c {
            let inv_std = 1.0 / (var[ci] + eps).sqrt();
            let base = (bi * c + ci) * spatial;
            for s in 0..spatial {
                out[base + s] = scale[ci] * (x[base + s] - mean[ci]) * inv_std + bias[ci];
            }
        }
    }
    write_f32_slice(&out, output)
}

fn execute_layer_norm(desc: &DmlOperatorDesc, inputs: &[&[u8]], output: &mut [u8]) -> bool {
    if inputs.is_empty() {
        return false;
    }
    let total = tensor_element_count(&desc.input_descs[0]);
    if total == 0 {
        return false;
    }
    let dims = (desc.input_descs[0].dimension_count as usize).clamp(1, 4);
    let inner = desc.input_descs[0].sizes[dims - 1].max(1) as usize;
    let outer = total / inner;
    let eps = if desc.alpha > 0.0 { desc.alpha } else { 1e-5 };
    let x = read_f32_slice(inputs[0], total);
    let scale = if inputs.len() >= 2 {
        read_f32_slice(inputs[1], inner)
    } else {
        vec![1.0f32; inner]
    };
    let bias = if inputs.len() >= 3 {
        read_f32_slice(inputs[2], inner)
    } else {
        vec![0.0f32; inner]
    };
    let mut out = vec![0.0f32; total];
    for row in 0..outer {
        let base = row * inner;
        let mean: f32 = x[base..base + inner].iter().sum::<f32>() / (inner as f32);
        let var: f32 = x[base..base + inner]
            .iter()
            .map(|&v| {
                let d = v - mean;
                d * d
            })
            .sum::<f32>()
            / (inner as f32);
        let inv_std = 1.0 / (var + eps).sqrt();
        for i in 0..inner {
            out[base + i] = scale[i] * (x[base + i] - mean) * inv_std + bias[i];
        }
    }
    write_f32_slice(&out, output)
}

fn execute_join(inputs: &[&[u8]], output: &mut [u8], n_out: usize) -> bool {
    if inputs.is_empty() {
        return false;
    }
    let needed_bytes = n_out.saturating_mul(4);
    if output.len() < needed_bytes {
        return false;
    }
    let mut cursor = 0usize;
    for &inp in inputs {
        let avail = inp.len().min(needed_bytes.saturating_sub(cursor));
        if avail == 0 {
            break;
        }
        output[cursor..cursor + avail].copy_from_slice(&inp[..avail]);
        cursor += avail;
    }
    if cursor < needed_bytes {
        output[cursor..needed_bytes].fill(0);
    }
    true
}

fn execute_slice(
    desc: &DmlOperatorDesc,
    inputs: &[&[u8]],
    output: &mut [u8],
    n_out: usize,
) -> bool {
    if inputs.is_empty() {
        return false;
    }
    let start_elems = desc.reduce_function as usize;
    let start_bytes = start_elems.saturating_mul(4);
    let len_bytes = n_out.saturating_mul(4);
    if output.len() < len_bytes || start_bytes >= inputs[0].len() {
        return false;
    }
    let avail = (inputs[0].len() - start_bytes).min(len_bytes);
    output[..avail].copy_from_slice(&inputs[0][start_bytes..start_bytes + avail]);
    if avail < len_bytes {
        output[avail..len_bytes].fill(0);
    }
    true
}

fn execute_transpose(desc: &DmlOperatorDesc, inputs: &[&[u8]], output: &mut [u8]) -> bool {
    if inputs.is_empty() {
        return false;
    }
    let dims = desc.input_descs[0].dimension_count.clamp(1, 4);
    if dims >= 3 {
        let n = desc.input_descs[0].sizes[0].max(1) as usize;
        let c = desc.input_descs[0].sizes[1].max(1) as usize;
        let h = desc.input_descs[0].sizes[2].max(1) as usize;
        let w = desc.input_descs[0].sizes[3].max(1) as usize;
        let x = read_f32_slice(inputs[0], n * c * h * w);
        let mut out = vec![0.0f32; n * c * h * w];
        for bi in 0..n {
            for ci in 0..c {
                let base = (bi * c + ci) * h * w;
                for y in 0..h {
                    for xi in 0..w {
                        out[base + xi * h + y] = x[base + y * w + xi];
                    }
                }
            }
        }
        write_f32_slice(&out, output)
    } else {
        let rows = desc.input_descs[0].sizes[0].max(1) as usize;
        let cols = desc.input_descs[0].sizes[1].max(1) as usize;
        let x = read_f32_slice(inputs[0], rows * cols);
        let mut out = vec![0.0f32; rows * cols];
        for r in 0..rows {
            for c in 0..cols {
                out[c * rows + r] = x[r * cols + c];
            }
        }
        write_f32_slice(&out, output)
    }
}

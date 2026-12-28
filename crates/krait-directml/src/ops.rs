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

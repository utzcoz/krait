// SPDX-License-Identifier: GPL-3.0-only
#![allow(non_camel_case_types, non_snake_case, dead_code)]

use std::ffi::c_void;

pub const S_OK: i32 = 0;
pub const E_NOTIMPL: i32 = 0x8000_4001u32 as i32;
pub const E_NOINTERFACE: i32 = 0x8000_4002u32 as i32;
pub const E_POINTER: i32 = 0x8000_4003u32 as i32;
pub const E_INVALIDARG: i32 = 0x8007_0057u32 as i32;
pub const E_OUTOFMEMORY: i32 = 0x8007_000Eu32 as i32;
pub const E_FAIL: i32 = 0x8000_4005u32 as i32;
pub const DXGI_ERROR_NOT_FOUND: i32 = 0x887A_0002u32 as i32;
pub const DXGI_ERROR_MORE_DATA: i32 = 0x887A_0003u32 as i32;

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Guid {
    pub data1: u32,
    pub data2: u16,
    pub data3: u16,
    pub data4: [u8; 8],
}

impl Guid {
    pub const fn new(data1: u32, data2: u16, data3: u16, data4: [u8; 8]) -> Self {
        Self {
            data1,
            data2,
            data3,
            data4,
        }
    }
}

pub const IID_IUNKNOWN: Guid = Guid::new(
    0x0000_0000,
    0x0000,
    0x0000,
    [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
);
pub const IID_IDML_OBJECT: Guid = Guid::new(
    0xD000_0001,
    0x4B52,
    0x4149,
    [0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01],
);
pub const IID_IDML_DEVICE_CHILD: Guid = Guid::new(
    0xD000_0002,
    0x4B52,
    0x4149,
    [0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x02],
);
pub const IID_IDML_PAGEABLE: Guid = Guid::new(
    0xD000_0003,
    0x4B52,
    0x4149,
    [0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x03],
);
pub const IID_IDML_DEVICE: Guid = Guid::new(
    0xD000_0004,
    0x4B52,
    0x4149,
    [0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x04],
);
pub const IID_IDML_DEVICE1: Guid = Guid::new(
    0xD000_0005,
    0x4B52,
    0x4149,
    [0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x05],
);
pub const IID_IDML_OPERATOR: Guid = Guid::new(
    0xD000_0006,
    0x4B52,
    0x4149,
    [0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x06],
);
pub const IID_IDML_COMPILED_OPERATOR: Guid = Guid::new(
    0xD000_0007,
    0x4B52,
    0x4149,
    [0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x07],
);
pub const IID_IDML_OPERATOR_INITIALIZER: Guid = Guid::new(
    0xD000_0008,
    0x4B52,
    0x4149,
    [0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x08],
);
pub const IID_IDML_BINDING_TABLE: Guid = Guid::new(
    0xD000_0009,
    0x4B52,
    0x4149,
    [0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x09],
);
pub const IID_IDML_COMMAND_RECORDER: Guid = Guid::new(
    0xD000_000A,
    0x4B52,
    0x4149,
    [0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x0A],
);
pub const IID_IDML_DEBUG_DEVICE: Guid = Guid::new(
    0xD000_000B,
    0x4B52,
    0x4149,
    [0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x0B],
);

pub const DML_FEATURE_LEVEL_1_0: u32 = 0x1000;
pub const DML_FEATURE_LEVEL_2_0: u32 = 0x2000;
pub const DML_FEATURE_LEVEL_3_0: u32 = 0x3000;
pub const DML_FEATURE_LEVEL_4_0: u32 = 0x4000;
pub const DML_FEATURE_LEVEL_5_0: u32 = 0x5000;
pub const DML_FEATURE_LEVEL_6_0: u32 = 0x6000;
pub const DML_FEATURE_LEVEL_6_2: u32 = 0x6200;

pub const DML_FEATURE_TENSOR_DATA_TYPE_SUPPORT: u32 = 0;
pub const DML_FEATURE_FEATURE_LEVELS: u32 = 1;

pub const DML_TENSOR_DATA_TYPE_UNKNOWN: u32 = 0;
pub const DML_TENSOR_DATA_TYPE_FLOAT32: u32 = 1;
pub const DML_TENSOR_DATA_TYPE_FLOAT16: u32 = 2;
pub const DML_TENSOR_DATA_TYPE_UINT32: u32 = 3;
pub const DML_TENSOR_DATA_TYPE_UINT16: u32 = 4;
pub const DML_TENSOR_DATA_TYPE_UINT8: u32 = 5;
pub const DML_TENSOR_DATA_TYPE_INT32: u32 = 6;
pub const DML_TENSOR_DATA_TYPE_INT16: u32 = 7;
pub const DML_TENSOR_DATA_TYPE_INT8: u32 = 8;
pub const DML_TENSOR_DATA_TYPE_FLOAT64: u32 = 9;
pub const DML_TENSOR_DATA_TYPE_UINT64: u32 = 10;
pub const DML_TENSOR_DATA_TYPE_INT64: u32 = 11;

pub const DML_OPERATOR_IDENTITY: u32 = 1;
pub const DML_OPERATOR_ELEMENT_WISE_ADD: u32 = 2;
pub const DML_OPERATOR_ELEMENT_WISE_SUBTRACT: u32 = 3;
pub const DML_OPERATOR_ELEMENT_WISE_MULTIPLY: u32 = 4;
pub const DML_OPERATOR_ELEMENT_WISE_DIVIDE: u32 = 5;
pub const DML_OPERATOR_ELEMENT_WISE_RELU: u32 = 6;
pub const DML_OPERATOR_ELEMENT_WISE_SIGMOID: u32 = 7;
pub const DML_OPERATOR_ELEMENT_WISE_TANH: u32 = 8;
pub const DML_OPERATOR_ELEMENT_WISE_CLIP: u32 = 9;
pub const DML_OPERATOR_ACTIVATION_RELU: u32 = 10;
pub const DML_OPERATOR_ACTIVATION_LEAKY_RELU: u32 = 11;
pub const DML_OPERATOR_ACTIVATION_SIGMOID: u32 = 12;
pub const DML_OPERATOR_ACTIVATION_SOFTMAX: u32 = 13;
pub const DML_OPERATOR_GEMM: u32 = 14;
pub const DML_OPERATOR_CONVOLUTION: u32 = 15;
pub const DML_OPERATOR_REDUCE: u32 = 16;
pub const DML_OPERATOR_CAST: u32 = 17;
pub const DML_OPERATOR_RESAMPLE: u32 = 18;
pub const DML_OPERATOR_ACTIVATION_GELU: u32 = 19;
pub const DML_OPERATOR_MAX_POOLING: u32 = 20;
pub const DML_OPERATOR_AVERAGE_POOLING: u32 = 21;
pub const DML_OPERATOR_BATCH_NORMALIZATION: u32 = 22;
pub const DML_OPERATOR_LAYER_NORMALIZATION: u32 = 23;
pub const DML_OPERATOR_JOIN: u32 = 24;
pub const DML_OPERATOR_SLICE: u32 = 25;
pub const DML_OPERATOR_TRANSPOSE: u32 = 26;

pub const DML_REDUCE_FUNCTION_SUM: u32 = 0;
pub const DML_REDUCE_FUNCTION_AVERAGE: u32 = 1;
pub const DML_REDUCE_FUNCTION_MIN: u32 = 2;
pub const DML_REDUCE_FUNCTION_MAX: u32 = 3;

pub const DML_INTERPOLATION_NEAREST_NEIGHBOR: u32 = 0;
pub const DML_INTERPOLATION_LINEAR: u32 = 1;

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct DmlBufferTensorDesc {
    pub data_type: u32,
    pub flags: u32,
    pub dimension_count: u32,
    pub sizes: [u32; 4],
    pub strides: [u32; 4],
    pub total_tensor_size_in_bytes: u64,
    pub guaranteed_base_offset_alignment: u32,
}

impl Default for DmlBufferTensorDesc {
    fn default() -> Self {
        Self {
            data_type: DML_TENSOR_DATA_TYPE_FLOAT32,
            flags: 0,
            dimension_count: 1,
            sizes: [1, 1, 1, 1],
            strides: [0, 0, 0, 0],
            total_tensor_size_in_bytes: 4,
            guaranteed_base_offset_alignment: 0,
        }
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct DmlOperatorDesc {
    pub op_type: u32,
    pub reduce_function: u32,
    pub interpolation_mode: u32,
    pub alpha: f32,
    pub beta: f32,
    pub clip_min: f32,
    pub clip_max: f32,
    pub src_data_type: u32,
    pub dst_data_type: u32,
    pub input_count: u32,
    pub input_descs: [DmlBufferTensorDesc; 3],
    pub output_desc: DmlBufferTensorDesc,
}

impl Default for DmlOperatorDesc {
    fn default() -> Self {
        Self {
            op_type: DML_OPERATOR_IDENTITY,
            reduce_function: DML_REDUCE_FUNCTION_SUM,
            interpolation_mode: DML_INTERPOLATION_NEAREST_NEIGHBOR,
            alpha: 1.0,
            beta: 0.0,
            clip_min: 0.0,
            clip_max: 1.0,
            src_data_type: DML_TENSOR_DATA_TYPE_FLOAT32,
            dst_data_type: DML_TENSOR_DATA_TYPE_FLOAT32,
            input_count: 1,
            input_descs: [DmlBufferTensorDesc::default(); 3],
            output_desc: DmlBufferTensorDesc::default(),
        }
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DmlBindingProperties {
    pub required_descriptor_count: u32,
    pub temporary_resource_size: u64,
    pub persistent_resource_size: u64,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct DmlBufferBinding {
    pub buffer: *mut c_void,
    pub offset: u64,
    pub size_in_bytes: u64,
}

impl Default for DmlBufferBinding {
    fn default() -> Self {
        Self {
            buffer: std::ptr::null_mut(),
            offset: 0,
            size_in_bytes: 0,
        }
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct DmlBindingDesc {
    pub binding_type: u32,
    pub desc: *const c_void,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct DmlFeatureDataFeatureLevels {
    pub max_supported_feature_level: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct DmlFeatureDataTensorDataTypeSupport {
    pub is_supported: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct DmlFeatureQueryTensorDataTypeSupport {
    pub data_type: u32,
}

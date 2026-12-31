// SPDX-License-Identifier: GPL-3.0-only
use std::ffi::{c_void, CString};
use std::ptr;

use krait_directml::*;

fn utf16_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn to_bytes(v: &[f32]) -> Vec<u8> {
    let mut b = Vec::with_capacity(v.len() * 4);
    for &x in v {
        b.extend_from_slice(&x.to_le_bytes());
    }
    b
}

fn from_bytes(b: &[u8]) -> Vec<f32> {
    b.as_chunks::<4>()
        .0
        .iter()
        .map(|&c| f32::from_le_bytes(c))
        .collect()
}

unsafe fn run_op(dev: *mut DmlComObj, desc: &DmlOperatorDesc, inputs: &[Vec<u8>], out: &mut [u8]) {
    let dvt = &*(dev.cast::<DmlComObj>().as_ref().unwrap().vtbl as *const IDmlDeviceVtbl);
    let mut op_raw: *mut c_void = ptr::null_mut();
    assert_eq!(
        (dvt.CreateOperator)(dev, desc, &IID_IDML_OPERATOR, &mut op_raw),
        S_OK
    );
    let op = op_raw as *mut DmlComObj;
    let mut comp_raw: *mut c_void = ptr::null_mut();
    assert_eq!(
        (dvt.CompileOperator)(dev, op, 0, &IID_IDML_COMPILED_OPERATOR, &mut comp_raw),
        S_OK
    );
    let comp = comp_raw as *mut DmlComObj;
    let mut tbl_raw: *mut c_void = ptr::null_mut();
    assert_eq!(
        (dvt.CreateBindingTable)(dev, &IID_IDML_BINDING_TABLE, &mut tbl_raw),
        S_OK
    );
    let tbl = tbl_raw as *mut DmlComObj;
    let tvt = &*((*tbl).vtbl as *const IDmlBindingTableVtbl);
    let mut rec_raw: *mut c_void = ptr::null_mut();
    assert_eq!(
        (dvt.CreateCommandRecorder)(dev, &IID_IDML_COMMAND_RECORDER, &mut rec_raw),
        S_OK
    );
    let rec = rec_raw as *mut DmlComObj;
    let rvt = &*((*rec).vtbl as *const IDmlCommandRecorderVtbl);

    let in_bindings: Vec<DmlBufferBinding> = inputs
        .iter()
        .map(|v| DmlBufferBinding {
            buffer: v.as_ptr() as *mut c_void,
            offset: 0,
            size_in_bytes: v.len() as u64,
        })
        .collect();
    let out_binding = DmlBufferBinding {
        buffer: out.as_mut_ptr() as *mut c_void,
        offset: 0,
        size_in_bytes: out.len() as u64,
    };
    assert_eq!(
        (tvt.BindInputs)(tbl, in_bindings.len() as u32, in_bindings.as_ptr()),
        S_OK
    );
    assert_eq!((tvt.BindOutputs)(tbl, 1, &out_binding), S_OK);
    assert_eq!((rvt.RecordDispatch)(rec, ptr::null_mut(), comp, tbl), S_OK);

    (rvt.base.base.Release)(rec);
    (tvt.base.base.Release)(tbl);
    let cvt = &*((*comp).vtbl as *const IDmlDispatchableVtbl);
    (cvt.base.base.Release)(comp);
    let ovt = &*((*op).vtbl as *const IDmlDeviceChildVtbl);
    (ovt.base.Release)(op);
}

#[test]
fn test_dml_device_lifecycle_metadata_and_features() {
    unsafe {
        let mut dev_raw: *mut c_void = ptr::null_mut();
        assert_eq!(
            DMLCreateDevice(ptr::null_mut(), 0, &IID_IDML_DEVICE, &mut dev_raw),
            S_OK
        );
        assert!(!dev_raw.is_null());
        let dev = dev_raw as *mut DmlComObj;
        let vt = &*((*dev).vtbl as *const IDmlDeviceVtbl);

        let name = utf16_null("KraitDmlDevice");
        assert_eq!((vt.base.SetName)(dev, name.as_ptr()), S_OK);
        assert_eq!(dml_object_name(dev), "KraitDmlDevice");

        let tag = [1u8, 2, 3, 4];
        let pguid = Guid::new(1, 2, 3, [4; 8]);
        assert_eq!(
            (vt.base.SetPrivateData)(dev, &pguid, 4, tag.as_ptr().cast()),
            S_OK
        );
        let mut read_buf = [0u8; 4];
        let mut sz = 4u32;
        assert_eq!(
            (vt.base.GetPrivateData)(dev, &pguid, &mut sz, read_buf.as_mut_ptr().cast()),
            S_OK
        );
        assert_eq!(read_buf, tag);

        let mut fl = DmlFeatureDataFeatureLevels::default();
        assert_eq!(
            (vt.CheckFeatureSupport)(
                dev,
                DML_FEATURE_FEATURE_LEVELS,
                0,
                ptr::null(),
                core::mem::size_of::<DmlFeatureDataFeatureLevels>() as u32,
                &mut fl as *mut _ as *mut c_void
            ),
            S_OK
        );
        assert!(fl.max_supported_feature_level >= DML_FEATURE_LEVEL_6_0);

        let q = DmlFeatureQueryTensorDataTypeSupport {
            data_type: DML_TENSOR_DATA_TYPE_FLOAT16,
        };
        let mut sup = DmlFeatureDataTensorDataTypeSupport::default();
        assert_eq!(
            (vt.CheckFeatureSupport)(
                dev,
                DML_FEATURE_TENSOR_DATA_TYPE_SUPPORT,
                core::mem::size_of::<DmlFeatureQueryTensorDataTypeSupport>() as u32,
                &q as *const _ as *const c_void,
                core::mem::size_of::<DmlFeatureDataTensorDataTypeSupport>() as u32,
                &mut sup as *mut _ as *mut c_void
            ),
            S_OK
        );
        assert_eq!(sup.is_supported, 1);

        assert_eq!((vt.GetDeviceRemovedReason)(dev), S_OK);
        assert_eq!((vt.base.Release)(dev), 0);
    }
}

#[test]
fn test_dml_cpu_operators_gemm_conv_activations_reduce_cast_resample() {
    unsafe {
        let mut dev_raw: *mut c_void = ptr::null_mut();
        assert_eq!(
            DMLCreateDeviceX(ptr::null_mut(), 0, &IID_IDML_DEVICE1, &mut dev_raw),
            S_OK
        );
        let dev = dev_raw as *mut DmlComObj;

        // Element-wise Add
        let mut desc = DmlOperatorDesc {
            op_type: DML_OPERATOR_ELEMENT_WISE_ADD,
            input_count: 2,
            output_desc: DmlBufferTensorDesc {
                dimension_count: 1,
                sizes: [4, 1, 1, 1],
                ..Default::default()
            },
            ..Default::default()
        };
        let mut out = vec![0u8; 16];
        run_op(
            dev,
            &desc,
            &[
                to_bytes(&[1.0, 2.0, 3.0, 4.0]),
                to_bytes(&[10.0, 20.0, 30.0, 40.0]),
            ],
            &mut out,
        );
        assert_eq!(from_bytes(&out), vec![11.0, 22.0, 33.0, 44.0]);

        // ReLU
        desc.op_type = DML_OPERATOR_ACTIVATION_RELU;
        desc.input_count = 1;
        run_op(dev, &desc, &[to_bytes(&[-3.0, 0.0, 2.5, -0.1])], &mut out);
        assert_eq!(from_bytes(&out), vec![0.0, 0.0, 2.5, 0.0]);

        // Softmax
        desc.op_type = DML_OPERATOR_ACTIVATION_SOFTMAX;
        run_op(dev, &desc, &[to_bytes(&[0.0, 0.0, 0.0, 0.0])], &mut out);
        for v in from_bytes(&out) {
            assert!((v - 0.25).abs() < 1e-5);
        }

        // GEMM (2x2 * 2x2)
        let mut gdesc = DmlOperatorDesc {
            op_type: DML_OPERATOR_GEMM,
            alpha: 1.0,
            beta: 1.0,
            input_count: 2,
            ..Default::default()
        };
        gdesc.input_descs[0].dimension_count = 2;
        gdesc.input_descs[0].sizes = [2, 2, 1, 1];
        gdesc.input_descs[1].dimension_count = 2;
        gdesc.input_descs[1].sizes = [2, 2, 1, 1];
        gdesc.output_desc.dimension_count = 2;
        gdesc.output_desc.sizes = [2, 2, 1, 1];
        run_op(
            dev,
            &gdesc,
            &[
                to_bytes(&[1.0, 2.0, 3.0, 4.0]),
                to_bytes(&[5.0, 6.0, 7.0, 8.0]),
            ],
            &mut out,
        );
        assert_eq!(from_bytes(&out), vec![19.0, 22.0, 43.0, 50.0]);

        // Conv2D (1x1x3x3 conv 1x1x2x2)
        let mut cdesc = DmlOperatorDesc {
            op_type: DML_OPERATOR_CONVOLUTION,
            input_count: 2,
            ..Default::default()
        };
        cdesc.input_descs[0].dimension_count = 4;
        cdesc.input_descs[0].sizes = [1, 1, 3, 3];
        cdesc.input_descs[1].dimension_count = 4;
        cdesc.input_descs[1].sizes = [1, 1, 2, 2];
        cdesc.output_desc.dimension_count = 4;
        cdesc.output_desc.sizes = [1, 1, 2, 2];
        run_op(
            dev,
            &cdesc,
            &[
                to_bytes(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0]),
                to_bytes(&[1.0, 0.0, 0.0, 1.0]),
            ],
            &mut out,
        );
        assert_eq!(from_bytes(&out), vec![6.0, 8.0, 12.0, 14.0]);

        // Reduce SUM
        let mut rdesc = DmlOperatorDesc {
            op_type: DML_OPERATOR_REDUCE,
            reduce_function: DML_REDUCE_FUNCTION_SUM,
            input_count: 1,
            ..Default::default()
        };
        rdesc.input_descs[0].sizes = [4, 1, 1, 1];
        let mut rout = vec![0u8; 4];
        run_op(dev, &rdesc, &[to_bytes(&[1.0, 2.0, 3.0, 4.0])], &mut rout);
        assert_eq!(from_bytes(&rout), vec![10.0]);

        // Cast f32 -> i32
        let cast_desc = DmlOperatorDesc {
            op_type: DML_OPERATOR_CAST,
            src_data_type: DML_TENSOR_DATA_TYPE_FLOAT32,
            dst_data_type: DML_TENSOR_DATA_TYPE_INT32,
            input_count: 1,
            output_desc: DmlBufferTensorDesc {
                dimension_count: 1,
                sizes: [2, 1, 1, 1],
                ..Default::default()
            },
            ..Default::default()
        };
        let mut cout = vec![0u8; 8];
        run_op(dev, &cast_desc, &[to_bytes(&[3.9, -2.1])], &mut cout);
        assert_eq!(i32::from_le_bytes([cout[0], cout[1], cout[2], cout[3]]), 3);
        assert_eq!(i32::from_le_bytes([cout[4], cout[5], cout[6], cout[7]]), -2);

        // Linear Resample 2 -> 3
        let mut rsdesc = DmlOperatorDesc {
            op_type: DML_OPERATOR_RESAMPLE,
            interpolation_mode: DML_INTERPOLATION_LINEAR,
            input_count: 1,
            ..Default::default()
        };
        rsdesc.input_descs[0].sizes = [2, 1, 1, 1];
        rsdesc.output_desc.sizes = [3, 1, 1, 1];
        let mut rsout = vec![0u8; 12];
        run_op(dev, &rsdesc, &[to_bytes(&[0.0, 10.0])], &mut rsout);
        assert_eq!(from_bytes(&rsout), vec![0.0, 5.0, 10.0]);

        let vt = &*((*dev).vtbl as *const IDmlDeviceVtbl);
        assert_eq!((vt.base.Release)(dev), 0);
    }
}

#[test]
fn test_winml_model_session_binding_tensor_evaluate() {
    unsafe {
        let mut reg = ptr::null_mut();
        assert_eq!(MLCreateOperatorRegistry(&mut reg), S_OK);
        assert!(!reg.is_null());
        let reg_obj = reg as *mut WinMlComObj;
        let reg_vt = &*((*reg_obj).vtbl as *const IWinMlUnknownVtbl);
        assert_eq!((reg_vt.Release)(reg_obj), 0);

        let (mut model, mut dev, mut sess, mut bind, mut tensor, mut res, mut out_t) =
            (0u64, 0u64, 0u64, 0u64, 0u64, 0u64, 0u64);
        assert_eq!(
            LearningModelCreateFromBuffer(b"onnx".as_ptr(), 4, &mut model),
            S_OK
        );
        assert_eq!(LearningModelDeviceCreate(0, &mut dev), S_OK);
        assert_eq!(LearningModelSessionCreate(model, dev, &mut sess), S_OK);
        assert_eq!(LearningModelBindingCreate(sess, &mut bind), S_OK);

        let dims = [2u32, 2u32];
        let vals = [1.0f32, 2.0, 3.0, 4.0];
        assert_eq!(
            TensorFloatCreate(dims.as_ptr(), 2, vals.as_ptr(), 4, &mut tensor),
            S_OK
        );
        let name = CString::new("input").unwrap();
        assert_eq!(LearningModelBindingBind(bind, name.as_ptr(), tensor), S_OK);
        assert_eq!(LearningModelSessionEvaluate(sess, bind, &mut res), S_OK);
        assert_eq!(
            LearningModelEvaluationResultGetOutput(res, name.as_ptr(), &mut out_t),
            S_OK
        );
        let mut got = [0.0f32; 4];
        let mut count = 0u32;
        assert_eq!(
            TensorFloatGetData(out_t, got.as_mut_ptr(), 4, &mut count),
            S_OK
        );
        assert_eq!(count, 4);
        assert_eq!(got, vals);

        assert_eq!(TensorFloatClose(out_t), S_OK);
        assert_eq!(LearningModelEvaluationResultClose(res), S_OK);
        assert_eq!(TensorFloatClose(tensor), S_OK);
        assert_eq!(LearningModelBindingClear(bind), S_OK);
        assert_eq!(LearningModelBindingClose(bind), S_OK);
        assert_eq!(LearningModelSessionClose(sess), S_OK);
        assert_eq!(LearningModelDeviceClose(dev), S_OK);
        assert_eq!(LearningModelClose(model), S_OK);
    }
}

#[test]
fn test_dml_expanded_operators_and_vulkan_compute_parity() {
    unsafe {
        let mut dev_raw: *mut c_void = ptr::null_mut();
        assert_eq!(
            DMLCreateDeviceX(ptr::null_mut(), 0, &IID_IDML_DEVICE1, &mut dev_raw),
            S_OK
        );
        let dev = dev_raw as *mut DmlComObj;

        // GELU
        let mut gelu = DmlOperatorDesc {
            op_type: DML_OPERATOR_ACTIVATION_GELU,
            input_count: 1,
            output_desc: DmlBufferTensorDesc {
                dimension_count: 1,
                sizes: [4, 1, 1, 1],
                ..Default::default()
            },
            ..Default::default()
        };
        let mut out = vec![0u8; 16];
        run_op(dev, &gelu, &[to_bytes(&[-2.0, -1.0, 0.0, 2.0])], &mut out);
        let gv = from_bytes(&out);
        assert!((gv[0] - (-0.045_402)).abs() < 1e-3);
        assert!((gv[1] - (-0.158_808)).abs() < 1e-3);
        assert!((gv[2] - 0.0).abs() < 1e-5);
        assert!((gv[3] - 1.954_598).abs() < 1e-3);
        assert!(matches!(
            DMLGetLastDispatchBackend(),
            DML_DISPATCH_BACKEND_CPU | DML_DISPATCH_BACKEND_VULKAN_COMPUTE
        ));

        // MaxPool 2x2 and AvgPool 2x2 on 1x1x4x4 -> 1x1x2x2
        let pool_in = to_bytes(&[
            1.0, 2.0, 5.0, 6.0, 3.0, 4.0, 7.0, 8.0, 9.0, 10.0, 13.0, 14.0, 11.0, 12.0, 15.0, 16.0,
        ]);
        gelu.op_type = DML_OPERATOR_MAX_POOLING;
        gelu.input_descs[0].dimension_count = 4;
        gelu.input_descs[0].sizes = [1, 1, 4, 4];
        gelu.output_desc.dimension_count = 4;
        gelu.output_desc.sizes = [1, 1, 2, 2];
        run_op(dev, &gelu, std::slice::from_ref(&pool_in), &mut out);
        assert_eq!(from_bytes(&out), vec![4.0, 8.0, 12.0, 16.0]);

        gelu.op_type = DML_OPERATOR_AVERAGE_POOLING;
        run_op(dev, &gelu, &[pool_in], &mut out);
        assert_eq!(from_bytes(&out), vec![2.5, 6.5, 10.5, 14.5]);

        // BatchNorm (1x2x1x2) computed mean/var
        let bn = DmlOperatorDesc {
            op_type: DML_OPERATOR_BATCH_NORMALIZATION,
            alpha: 1e-5,
            input_count: 1,
            input_descs: [
                DmlBufferTensorDesc {
                    dimension_count: 4,
                    sizes: [1, 2, 1, 2],
                    ..Default::default()
                },
                DmlBufferTensorDesc::default(),
                DmlBufferTensorDesc::default(),
            ],
            output_desc: DmlBufferTensorDesc {
                dimension_count: 4,
                sizes: [1, 2, 1, 2],
                ..Default::default()
            },
            ..Default::default()
        };
        run_op(dev, &bn, &[to_bytes(&[1.0, 3.0, 10.0, 14.0])], &mut out);
        let bnv = from_bytes(&out);
        assert!((bnv[0] + 1.0).abs() < 1e-3);
        assert!((bnv[1] - 1.0).abs() < 1e-3);
        assert!((bnv[2] + 1.0).abs() < 1e-3);
        assert!((bnv[3] - 1.0).abs() < 1e-3);

        // LayerNorm (2x2)
        let mut ln = DmlOperatorDesc {
            op_type: DML_OPERATOR_LAYER_NORMALIZATION,
            alpha: 1e-5,
            input_count: 1,
            ..Default::default()
        };
        ln.input_descs[0].dimension_count = 2;
        ln.input_descs[0].sizes = [2, 2, 1, 1];
        ln.output_desc.dimension_count = 2;
        ln.output_desc.sizes = [2, 2, 1, 1];
        run_op(dev, &ln, &[to_bytes(&[2.0, 4.0, 5.0, 9.0])], &mut out);
        let lnv = from_bytes(&out);
        assert!((lnv[0] + 1.0).abs() < 1e-3);
        assert!((lnv[1] - 1.0).abs() < 1e-3);
        assert!((lnv[2] + 1.0).abs() < 1e-3);
        assert!((lnv[3] - 1.0).abs() < 1e-3);

        // Join
        let join = DmlOperatorDesc {
            op_type: DML_OPERATOR_JOIN,
            input_count: 2,
            output_desc: DmlBufferTensorDesc {
                dimension_count: 1,
                sizes: [4, 1, 1, 1],
                ..Default::default()
            },
            ..Default::default()
        };
        run_op(
            dev,
            &join,
            &[to_bytes(&[1.0, 2.0]), to_bytes(&[3.0, 4.0])],
            &mut out,
        );
        assert_eq!(from_bytes(&out), vec![1.0, 2.0, 3.0, 4.0]);

        // Slice (start element = 1, length = 2)
        let slice = DmlOperatorDesc {
            op_type: DML_OPERATOR_SLICE,
            reduce_function: 1,
            input_count: 1,
            output_desc: DmlBufferTensorDesc {
                dimension_count: 1,
                sizes: [2, 1, 1, 1],
                ..Default::default()
            },
            ..Default::default()
        };
        let mut sout = vec![0u8; 8];
        run_op(
            dev,
            &slice,
            &[to_bytes(&[10.0, 20.0, 30.0, 40.0])],
            &mut sout,
        );
        assert_eq!(from_bytes(&sout), vec![20.0, 30.0]);

        // Transpose 2x3 -> 3x2
        let mut tr = DmlOperatorDesc {
            op_type: DML_OPERATOR_TRANSPOSE,
            input_count: 1,
            ..Default::default()
        };
        tr.input_descs[0].dimension_count = 2;
        tr.input_descs[0].sizes = [2, 3, 1, 1];
        tr.output_desc.dimension_count = 2;
        tr.output_desc.sizes = [3, 2, 1, 1];
        let mut tout = vec![0u8; 24];
        run_op(
            dev,
            &tr,
            &[to_bytes(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0])],
            &mut tout,
        );
        assert_eq!(from_bytes(&tout), vec![1.0, 4.0, 2.0, 5.0, 3.0, 6.0]);

        // Vulkan compute dispatch parity across ReLU, LeakyReLU, Add, Mul, Clip on 128 elements
        let n = 128usize;
        let a_vals: Vec<f32> = (0..n).map(|i| (i as f32) - 64.0).collect();
        let b_vals: Vec<f32> = (0..n).map(|i| (i as f32) * 0.5).collect();
        let a_bytes = to_bytes(&a_vals);
        let b_bytes = to_bytes(&b_vals);
        let mut vout = vec![0u8; n * 4];
        let mut cpu_out = vec![0u8; n * 4];

        let cases = [
            (DML_OPERATOR_ACTIVATION_RELU, 1, 0.0f32, 0.0f32, 1.0f32),
            (
                DML_OPERATOR_ACTIVATION_LEAKY_RELU,
                1,
                0.2f32,
                0.0f32,
                1.0f32,
            ),
            (DML_OPERATOR_ELEMENT_WISE_ADD, 2, 0.0f32, 0.0f32, 1.0f32),
            (
                DML_OPERATOR_ELEMENT_WISE_MULTIPLY,
                2,
                0.0f32,
                0.0f32,
                1.0f32,
            ),
            (DML_OPERATOR_ELEMENT_WISE_CLIP, 1, 0.0f32, -10.0f32, 15.0f32),
        ];

        let mut saw_vulkan = false;
        for (op_type, in_count, alpha, cmin, cmax) in cases {
            let mut op_desc = DmlOperatorDesc {
                op_type,
                alpha,
                clip_min: cmin,
                clip_max: cmax,
                input_count: in_count,
                output_desc: DmlBufferTensorDesc {
                    dimension_count: 1,
                    sizes: [n as u32, 1, 1, 1],
                    ..Default::default()
                },
                ..Default::default()
            };
            op_desc.input_descs[0].sizes = [n as u32, 1, 1, 1];
            op_desc.input_descs[1].sizes = [n as u32, 1, 1, 1];

            let inputs = if in_count == 2 {
                vec![a_bytes.clone(), b_bytes.clone()]
            } else {
                vec![a_bytes.clone()]
            };
            run_op(dev, &op_desc, &inputs, &mut vout);
            let backend = DMLGetLastDispatchBackend();
            if backend == DML_DISPATCH_BACKEND_VULKAN_COMPUTE {
                saw_vulkan = true;
            }
            let refs: Vec<&[u8]> = inputs.iter().map(|v| v.as_slice()).collect();
            assert!(execute_operator_cpu(&op_desc, &refs, &mut cpu_out));
            for (g, c) in from_bytes(&vout).iter().zip(from_bytes(&cpu_out).iter()) {
                assert!((g - c).abs() < 1e-4, "mismatch op={op_type}: {g} vs {c}");
            }
        }
        assert!(
            saw_vulkan,
            "expected Vulkan compute backend dispatch on host/lavapipe ICD"
        );

        let vt = &*((*dev).vtbl as *const IDmlDeviceVtbl);
        assert_eq!((vt.base.Release)(dev), 0);
    }
}

#[test]
fn test_dml_hardening_regressions() {
    unsafe {
        let mut dev_raw: *mut c_void = ptr::null_mut();
        assert_eq!(
            DMLCreateDevice(ptr::null_mut(), 0, &IID_IDML_DEVICE, &mut dev_raw),
            S_OK
        );
        let dev = dev_raw as *mut DmlComObj;
        let vt = &*((*dev).vtbl as *const IDmlDeviceVtbl);

        // GetPrivateData returns DXGI_ERROR_MORE_DATA when buffer is too small.
        let pguid = Guid::new(9, 8, 7, [6; 8]);
        let payload = [10u8, 20, 30, 40, 50];
        assert_eq!(
            (vt.base.SetPrivateData)(dev, &pguid, payload.len() as u32, payload.as_ptr().cast()),
            S_OK
        );
        let mut small = [0u8; 2];
        let mut sz = small.len() as u32;
        assert_eq!(
            (vt.base.GetPrivateData)(dev, &pguid, &mut sz, small.as_mut_ptr().cast()),
            DXGI_ERROR_MORE_DATA
        );
        assert_eq!(sz, 5);
        let mut qsz = 0u32;
        assert_eq!(
            (vt.base.GetPrivateData)(dev, &pguid, &mut qsz, ptr::null_mut()),
            S_OK
        );
        assert_eq!(qsz, 5);

        // DMLCreateDeviceAndDirectMLOperator releases *out_device on operator creation failure.
        let bad_riid = Guid::new(0xDEAD, 0, 0, [0; 8]);
        let simple_desc = DmlOperatorDesc::default();
        let mut out_dev = ptr::null_mut();
        let mut out_op = ptr::null_mut();
        assert_ne!(
            DMLCreateDeviceAndDirectMLOperator(
                ptr::null_mut(),
                0,
                &simple_desc,
                &IID_IDML_DEVICE,
                &mut out_dev,
                &bad_riid,
                &mut out_op,
            ),
            S_OK
        );
        assert!(out_dev.is_null());
        assert!(out_op.is_null());

        // Invalid clip bounds (min > max or NaN) fail cleanly without panicking.
        let bad_clip = DmlOperatorDesc {
            op_type: DML_OPERATOR_ELEMENT_WISE_CLIP,
            clip_min: 5.0,
            clip_max: 1.0,
            input_count: 1,
            output_desc: DmlBufferTensorDesc {
                dimension_count: 1,
                sizes: [4, 1, 1, 1],
                ..Default::default()
            },
            ..Default::default()
        };
        let mut out = vec![0u8; 16];
        assert!(!execute_operator_cpu(
            &bad_clip,
            &[&to_bytes(&[1.0, 2.0, 3.0, 4.0])],
            &mut out
        ));
        let nan_clip = DmlOperatorDesc {
            clip_min: f32::NAN,
            ..bad_clip
        };
        assert!(!execute_operator_cpu(
            &nan_clip,
            &[&to_bytes(&[1.0, 2.0, 3.0, 4.0])],
            &mut out
        ));

        // Multi-batch Conv2D (N=2, C=1, H=2, W=2 with 1x1x2x2 kernel).
        let mut cdesc = DmlOperatorDesc {
            op_type: DML_OPERATOR_CONVOLUTION,
            input_count: 2,
            ..Default::default()
        };
        cdesc.input_descs[0].dimension_count = 4;
        cdesc.input_descs[0].sizes = [2, 1, 2, 2];
        cdesc.input_descs[1].dimension_count = 4;
        cdesc.input_descs[1].sizes = [1, 1, 2, 2];
        cdesc.output_desc.dimension_count = 4;
        cdesc.output_desc.sizes = [2, 1, 1, 1];
        let mut cout = vec![0u8; 8];
        run_op(
            dev,
            &cdesc,
            &[
                to_bytes(&[1.0, 2.0, 3.0, 4.0, 10.0, 20.0, 30.0, 40.0]),
                to_bytes(&[1.0, 1.0, 1.0, 1.0]),
            ],
            &mut cout,
        );
        assert_eq!(from_bytes(&cout), vec![10.0, 100.0]);

        // In-place RecordDispatch (input[0] and output[0] share the same buffer).
        let relu_desc = DmlOperatorDesc {
            op_type: DML_OPERATOR_ACTIVATION_RELU,
            input_count: 1,
            input_descs: [
                DmlBufferTensorDesc {
                    dimension_count: 1,
                    sizes: [4, 1, 1, 1],
                    ..Default::default()
                },
                DmlBufferTensorDesc::default(),
                DmlBufferTensorDesc::default(),
            ],
            output_desc: DmlBufferTensorDesc {
                dimension_count: 1,
                sizes: [4, 1, 1, 1],
                ..Default::default()
            },
            ..Default::default()
        };
        let mut inplace = to_bytes(&[-3.0, 0.0, 2.0, -5.0]);
        let mut op_raw = ptr::null_mut();
        assert_eq!(
            (vt.CreateOperator)(dev, &relu_desc, &IID_IDML_OPERATOR, &mut op_raw),
            S_OK
        );
        let op = op_raw as *mut DmlComObj;
        let mut comp_raw = ptr::null_mut();
        assert_eq!(
            (vt.CompileOperator)(dev, op, 0, &IID_IDML_COMPILED_OPERATOR, &mut comp_raw),
            S_OK
        );
        let comp = comp_raw as *mut DmlComObj;
        let mut tbl_raw = ptr::null_mut();
        assert_eq!(
            (vt.CreateBindingTable)(dev, &IID_IDML_BINDING_TABLE, &mut tbl_raw),
            S_OK
        );
        let tbl = tbl_raw as *mut DmlComObj;
        let tvt = &*((*tbl).vtbl as *const IDmlBindingTableVtbl);
        let mut rec_raw = ptr::null_mut();
        assert_eq!(
            (vt.CreateCommandRecorder)(dev, &IID_IDML_COMMAND_RECORDER, &mut rec_raw),
            S_OK
        );
        let rec = rec_raw as *mut DmlComObj;
        let rvt = &*((*rec).vtbl as *const IDmlCommandRecorderVtbl);
        let binding = DmlBufferBinding {
            buffer: inplace.as_mut_ptr().cast(),
            offset: 0,
            size_in_bytes: inplace.len() as u64,
        };
        assert_eq!((tvt.BindInputs)(tbl, 1, &binding), S_OK);
        assert_eq!((tvt.BindOutputs)(tbl, 1, &binding), S_OK);
        assert_eq!((rvt.RecordDispatch)(rec, ptr::null_mut(), comp, tbl), S_OK);
        assert_eq!(from_bytes(&inplace), vec![0.0, 0.0, 2.0, 0.0]);

        (rvt.base.base.Release)(rec);
        (tvt.base.base.Release)(tbl);
        let cvt = &*((*comp).vtbl as *const IDmlDispatchableVtbl);
        (cvt.base.base.Release)(comp);
        let ovt = &*((*op).vtbl as *const IDmlDeviceChildVtbl);
        (ovt.base.Release)(op);
        assert_eq!((vt.base.Release)(dev), 0);
    }
}

#[test]
fn test_dml_device_child_winml_com_and_ops_regressions() {
    unsafe {
        let mut dev_raw: *mut c_void = ptr::null_mut();
        assert_eq!(
            DMLCreateDevice(ptr::null_mut(), 0, &IID_IDML_DEVICE, &mut dev_raw),
            S_OK
        );
        let dev = dev_raw as *mut DmlComObj;
        let dvt = &*((*dev).vtbl as *const IDmlDeviceVtbl);

        // IDMLDeviceChild::GetDevice works at slot 6 on every device-child object.
        let desc = DmlOperatorDesc::default();
        let mut op_raw = ptr::null_mut();
        assert_eq!(
            (dvt.CreateOperator)(dev, &desc, &IID_IDML_OPERATOR, &mut op_raw),
            S_OK
        );
        let mut comp_raw = ptr::null_mut();
        assert_eq!(
            (dvt.CompileOperator)(
                dev,
                op_raw.cast(),
                0,
                &IID_IDML_COMPILED_OPERATOR,
                &mut comp_raw
            ),
            S_OK
        );
        let mut init_raw = ptr::null_mut();
        assert_eq!(
            (dvt.CreateOperatorInitializer)(
                dev,
                1,
                &(op_raw.cast()),
                &IID_IDML_OPERATOR_INITIALIZER,
                &mut init_raw
            ),
            S_OK
        );
        let mut tbl_raw = ptr::null_mut();
        assert_eq!(
            (dvt.CreateBindingTable)(dev, &IID_IDML_BINDING_TABLE, &mut tbl_raw),
            S_OK
        );
        let mut rec_raw = ptr::null_mut();
        assert_eq!(
            (dvt.CreateCommandRecorder)(dev, &IID_IDML_COMMAND_RECORDER, &mut rec_raw),
            S_OK
        );

        for child_raw in [op_raw, comp_raw, init_raw, tbl_raw, rec_raw] {
            let child = child_raw as *mut DmlComObj;
            let cvt = &*((*child).vtbl as *const IDmlDeviceChildVtbl);
            let mut got_dev = ptr::null_mut();
            assert_eq!((cvt.GetDevice)(child, &IID_IDML_DEVICE, &mut got_dev), S_OK);
            assert_eq!(got_dev, dev_raw);
            let mut qi_child = ptr::null_mut();
            assert_eq!(
                (cvt.base.QueryInterface)(child, &IID_IDML_DEVICE_CHILD, &mut qi_child),
                S_OK
            );
            assert_eq!(qi_child, child_raw);
            (cvt.base.Release)(qi_child.cast());
            (dvt.base.Release)(got_dev.cast());
            (cvt.base.Release)(child);
        }

        // CheckFeatureSupport rejects undersized query_size.
        let q = DmlFeatureQueryTensorDataTypeSupport {
            data_type: DML_TENSOR_DATA_TYPE_FLOAT32,
        };
        let mut sup = DmlFeatureDataTensorDataTypeSupport::default();
        assert_eq!(
            (dvt.CheckFeatureSupport)(
                dev,
                DML_FEATURE_TENSOR_DATA_TYPE_SUPPORT,
                2,
                &q as *const _ as *const c_void,
                core::mem::size_of::<DmlFeatureDataTensorDataTypeSupport>() as u32,
                &mut sup as *mut _ as *mut c_void,
            ),
            E_INVALIDARG
        );

        // RecordDispatch rejects offset > isize::MAX.
        let mut comp2 = ptr::null_mut();
        let mut op2 = ptr::null_mut();
        let mut tbl2 = ptr::null_mut();
        let mut rec2 = ptr::null_mut();
        assert_eq!(
            (dvt.CreateOperator)(dev, &desc, &IID_IDML_OPERATOR, &mut op2),
            S_OK
        );
        assert_eq!(
            (dvt.CompileOperator)(dev, op2.cast(), 0, &IID_IDML_COMPILED_OPERATOR, &mut comp2),
            S_OK
        );
        assert_eq!(
            (dvt.CreateBindingTable)(dev, &IID_IDML_BINDING_TABLE, &mut tbl2),
            S_OK
        );
        assert_eq!(
            (dvt.CreateCommandRecorder)(dev, &IID_IDML_COMMAND_RECORDER, &mut rec2),
            S_OK
        );
        let mut dummy = [0u8; 4];
        let bad_b = DmlBufferBinding {
            buffer: dummy.as_mut_ptr().cast(),
            offset: (isize::MAX as u64) + 1,
            size_in_bytes: 4,
        };
        let tvt2 = &*((*tbl2.cast::<DmlComObj>()).vtbl as *const IDmlBindingTableVtbl);
        let rvt2 = &*((*rec2.cast::<DmlComObj>()).vtbl as *const IDmlCommandRecorderVtbl);
        assert_eq!((tvt2.BindOutputs)(tbl2.cast(), 1, &bad_b), S_OK);
        assert_eq!(
            (rvt2.RecordDispatch)(rec2.cast(), ptr::null_mut(), comp2.cast(), tbl2.cast()),
            E_INVALIDARG
        );
        (rvt2.base.base.Release)(rec2.cast());
        (tvt2.base.base.Release)(tbl2.cast());
        let cvt2 = &*((*comp2.cast::<DmlComObj>()).vtbl as *const IDmlDeviceChildVtbl);
        (cvt2.base.Release)(comp2.cast());
        let ovt2 = &*((*op2.cast::<DmlComObj>()).vtbl as *const IDmlDeviceChildVtbl);
        (ovt2.base.Release)(op2.cast());
        assert_eq!((dvt.base.Release)(dev), 0);

        // WinML COM objects implement real vtables.
        let mut rt = ptr::null_mut();
        assert_eq!(WinMLCreateRuntime(&mut rt), S_OK);
        let rt_obj = rt as *mut WinMlComObj;
        let rt_vt = &*((*rt_obj).vtbl as *const IWinMlUnknownVtbl);
        assert_eq!((rt_vt.AddRef)(rt_obj), 2);
        let mut unk = ptr::null_mut();
        assert_eq!(
            (rt_vt.QueryInterface)(rt_obj, &IID_IUNKNOWN, &mut unk),
            S_OK
        );
        assert_eq!((rt_vt.Release)(unk.cast()), 2);
        assert_eq!((rt_vt.Release)(rt_obj), 1);
        assert_eq!((rt_vt.Release)(rt_obj), 0);

        let mut fac = ptr::null_mut();
        assert_eq!(WinMlGetActivationFactory(ptr::null(), &mut fac), S_OK);
        let fac_obj = fac as *mut WinMlComObj;
        let fac_vt = &*((*fac_obj).vtbl as *const IWinMlActivationFactoryVtbl);
        let mut fac_qi = ptr::null_mut();
        assert_eq!(
            (fac_vt.base.QueryInterface)(fac_obj, &IID_IACTIVATION_FACTORY, &mut fac_qi),
            S_OK
        );
        let mut trust = 99u32;
        assert_eq!((fac_vt.GetTrustLevel)(fac_obj, &mut trust), S_OK);
        assert_eq!(trust, 0);
        let mut inst = ptr::dangling_mut::<c_void>();
        assert_eq!((fac_vt.ActivateInstance)(fac_obj, &mut inst), E_NOTIMPL);
        assert!(inst.is_null());
        assert_eq!((fac_vt.base.Release)(fac_qi.cast()), 1);
        assert_eq!((fac_vt.base.Release)(fac_obj), 0);

        // Missing file returns DXGI_ERROR_NOT_FOUND instead of S_OK.
        let missing = CString::new("/nonexistent/krait_missing_model.onnx").unwrap();
        let mut bad_model = 123u64;
        assert_eq!(
            LearningModelCreateFromFilePath(missing.as_ptr(), &mut bad_model),
            DXGI_ERROR_NOT_FOUND
        );
        assert_eq!(bad_model, 0);

        // Unretrieved WinML evaluation outputs are dropped on ResultClose without leak.
        let (mut model, mut dev_id, mut sess, mut bind, mut t, mut res) =
            (0u64, 0u64, 0u64, 0u64, 0u64, 0u64);
        assert_eq!(
            LearningModelCreateFromBuffer(b"m".as_ptr(), 1, &mut model),
            S_OK
        );
        assert_eq!(LearningModelDeviceCreate(0, &mut dev_id), S_OK);
        assert_eq!(LearningModelSessionCreate(model, dev_id, &mut sess), S_OK);
        assert_eq!(LearningModelBindingCreate(sess, &mut bind), S_OK);
        let dims = [2u32];
        let vals = [3.0f32, 4.0];
        assert_eq!(
            TensorFloatCreate(dims.as_ptr(), 1, vals.as_ptr(), 2, &mut t),
            S_OK
        );
        let key = CString::new("x").unwrap();
        assert_eq!(LearningModelBindingBind(bind, key.as_ptr(), t), S_OK);
        assert_eq!(LearningModelSessionEvaluate(sess, bind, &mut res), S_OK);
        assert_eq!(LearningModelEvaluationResultClose(res), S_OK);
        assert_eq!(TensorFloatClose(t), S_OK);
        assert_eq!(LearningModelBindingClose(bind), S_OK);
        assert_eq!(LearningModelSessionClose(sess), S_OK);
        assert_eq!(LearningModelDeviceClose(dev_id), S_OK);
        assert_eq!(LearningModelClose(model), S_OK);
    }

    // Ops regressions: 0-sized dims, byte size overflow, pre-alloc output check.
    let zero_desc = DmlBufferTensorDesc {
        dimension_count: 2,
        sizes: [4, 0, 1, 1],
        ..Default::default()
    };
    assert_eq!(checked_tensor_element_count(&zero_desc), None);
    let huge_desc = DmlBufferTensorDesc {
        dimension_count: 4,
        sizes: [u32::MAX, u32::MAX, u32::MAX, 1],
        ..Default::default()
    };
    assert_eq!(compute_tensor_byte_size(&huge_desc), 0);
    let big_op = DmlOperatorDesc {
        op_type: DML_OPERATOR_ACTIVATION_RELU,
        input_count: 1,
        output_desc: DmlBufferTensorDesc {
            dimension_count: 1,
            sizes: [1_000_000, 1, 1, 1],
            ..Default::default()
        },
        ..Default::default()
    };
    let tiny_in = [0u8; 4];
    let mut tiny_out = [0u8; 4];
    assert!(!execute_operator_cpu(&big_op, &[&tiny_in], &mut tiny_out));

    // 4D GEMM [1, 1, 2, 2] * [1, 1, 2, 2].
    let mut g4 = DmlOperatorDesc {
        op_type: DML_OPERATOR_GEMM,
        alpha: 1.0,
        beta: 0.0,
        input_count: 2,
        ..Default::default()
    };
    g4.input_descs[0].dimension_count = 4;
    g4.input_descs[0].sizes = [1, 1, 2, 2];
    g4.input_descs[1].dimension_count = 4;
    g4.input_descs[1].sizes = [1, 1, 2, 2];
    g4.output_desc.dimension_count = 4;
    g4.output_desc.sizes = [1, 1, 2, 2];
    let mut gout = vec![0u8; 16];
    assert!(execute_operator_cpu(
        &g4,
        &[
            &to_bytes(&[1.0, 2.0, 3.0, 4.0]),
            &to_bytes(&[5.0, 6.0, 7.0, 8.0]),
        ],
        &mut gout
    ));
    assert_eq!(from_bytes(&gout), vec![19.0, 22.0, 43.0, 50.0]);

    // 4D NCHW resample [1, 1, 2, 2] -> [1, 1, 4, 4] nearest.
    let mut rs4 = DmlOperatorDesc {
        op_type: DML_OPERATOR_RESAMPLE,
        interpolation_mode: DML_INTERPOLATION_NEAREST_NEIGHBOR,
        input_count: 1,
        ..Default::default()
    };
    rs4.input_descs[0].dimension_count = 4;
    rs4.input_descs[0].sizes = [1, 1, 2, 2];
    rs4.output_desc.dimension_count = 4;
    rs4.output_desc.sizes = [1, 1, 4, 4];
    let mut rs_out = vec![0u8; 16 * 4];
    assert!(execute_operator_cpu(
        &rs4,
        &[&to_bytes(&[1.0, 2.0, 3.0, 4.0])],
        &mut rs_out
    ));
    assert_eq!(
        from_bytes(&rs_out),
        vec![1.0, 1.0, 2.0, 2.0, 1.0, 1.0, 2.0, 2.0, 3.0, 3.0, 4.0, 4.0, 3.0, 3.0, 4.0, 4.0]
    );

    // 3D transpose [2, 2, 3] -> [2, 3, 2].
    let mut tr3 = DmlOperatorDesc {
        op_type: DML_OPERATOR_TRANSPOSE,
        input_count: 1,
        ..Default::default()
    };
    tr3.input_descs[0].dimension_count = 3;
    tr3.input_descs[0].sizes = [2, 2, 3, 99];
    tr3.output_desc.dimension_count = 3;
    tr3.output_desc.sizes = [2, 3, 2, 99];
    let mut tr3_out = vec![0u8; 12 * 4];
    assert!(execute_operator_cpu(
        &tr3,
        &[&to_bytes(&[
            1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0, 11.0, 12.0
        ])],
        &mut tr3_out
    ));
    assert_eq!(
        from_bytes(&tr3_out),
        vec![1.0, 4.0, 2.0, 5.0, 3.0, 6.0, 7.0, 10.0, 8.0, 11.0, 9.0, 12.0]
    );

    // Non-divisible Pool2D (3x3 -> 2x2) and upsampling Pool2D (2x2 -> 3x3).
    let mut p_nd = DmlOperatorDesc {
        op_type: DML_OPERATOR_MAX_POOLING,
        input_count: 1,
        ..Default::default()
    };
    p_nd.input_descs[0].dimension_count = 4;
    p_nd.input_descs[0].sizes = [1, 1, 3, 3];
    p_nd.output_desc.dimension_count = 4;
    p_nd.output_desc.sizes = [1, 1, 2, 2];
    let mut p_out = vec![0u8; 16];
    assert!(execute_operator_cpu(
        &p_nd,
        &[&to_bytes(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0])],
        &mut p_out
    ));
    assert_eq!(from_bytes(&p_out), vec![5.0, 6.0, 8.0, 9.0]);

    p_nd.input_descs[0].sizes = [1, 1, 2, 2];
    p_nd.output_desc.sizes = [1, 1, 3, 3];
    let mut p_up = vec![0u8; 36];
    assert!(execute_operator_cpu(
        &p_nd,
        &[&to_bytes(&[1.0, 2.0, 3.0, 4.0])],
        &mut p_up
    ));
    assert_eq!(
        from_bytes(&p_up),
        vec![1.0, 2.0, 2.0, 3.0, 4.0, 4.0, 3.0, 4.0, 4.0]
    );
}

#[test]
fn directml_vulkan_compute_extended_ops_match_cpu() {
    let input_a: Vec<f32> = vec![-2.0, -0.5, 0.0, 0.5, 1.5, 3.0];
    let input_b: Vec<f32> = vec![1.0, 2.0, 4.0, 0.5, 2.0, 1.5];
    let a_bytes = to_bytes(&input_a);
    let b_bytes = to_bytes(&input_b);
    let n = input_a.len();

    let approx_eq = |gpu: &[f32], cpu: &[f32]| {
        assert_eq!(gpu.len(), cpu.len());
        for (g, c) in gpu.iter().zip(cpu.iter()) {
            assert!((g - c).abs() < 1e-3, "gpu={g} cpu={c}");
        }
    };

    for op_type in [
        DML_OPERATOR_ELEMENT_WISE_SUBTRACT,
        DML_OPERATOR_ELEMENT_WISE_DIVIDE,
        DML_OPERATOR_ELEMENT_WISE_SIGMOID,
        DML_OPERATOR_ELEMENT_WISE_TANH,
        DML_OPERATOR_ACTIVATION_GELU,
        DML_OPERATOR_ACTIVATION_SOFTMAX,
    ] {
        let mut d = DmlOperatorDesc {
            op_type,
            ..Default::default()
        };
        d.input_descs[0].dimension_count = 1;
        d.input_descs[0].sizes[0] = n as u32;
        d.input_descs[1].dimension_count = 1;
        d.input_descs[1].sizes[0] = n as u32;
        d.output_desc.dimension_count = 1;
        d.output_desc.sizes[0] = n as u32;
        let two_in = matches!(
            op_type,
            DML_OPERATOR_ELEMENT_WISE_SUBTRACT | DML_OPERATOR_ELEMENT_WISE_DIVIDE
        );
        let ins: Vec<&[u8]> = if two_in {
            vec![&a_bytes, &b_bytes]
        } else {
            vec![&a_bytes]
        };
        let mut cpu_out = vec![0u8; n * 4];
        let mut gpu_out = vec![0u8; n * 4];
        assert!(execute_operator_cpu(&d, &ins, &mut cpu_out));
        assert!(try_dispatch_elementwise_vulkan(&d, &ins, &mut gpu_out));
        approx_eq(&from_bytes(&gpu_out), &from_bytes(&cpu_out));
    }

    // GEMM 2x3 * 3x2
    let mut g = DmlOperatorDesc {
        op_type: DML_OPERATOR_GEMM,
        alpha: 2.0,
        ..Default::default()
    };
    g.input_descs[0].dimension_count = 2;
    g.input_descs[0].sizes = [2, 3, 1, 1];
    g.input_descs[1].dimension_count = 2;
    g.input_descs[1].sizes = [3, 2, 1, 1];
    g.output_desc.dimension_count = 2;
    g.output_desc.sizes = [2, 2, 1, 1];
    let mut g_cpu = vec![0u8; 16];
    let mut g_gpu = vec![0u8; 16];
    assert!(execute_operator_cpu(&g, &[&a_bytes, &b_bytes], &mut g_cpu));
    assert!(try_dispatch_elementwise_vulkan(
        &g,
        &[&a_bytes, &b_bytes],
        &mut g_gpu
    ));
    approx_eq(&from_bytes(&g_gpu), &from_bytes(&g_cpu));

    // Reduce (Sum, Average, Min, Max)
    for func in [
        DML_REDUCE_FUNCTION_SUM,
        DML_REDUCE_FUNCTION_AVERAGE,
        DML_REDUCE_FUNCTION_MIN,
        DML_REDUCE_FUNCTION_MAX,
    ] {
        let mut r = DmlOperatorDesc {
            op_type: DML_OPERATOR_REDUCE,
            reduce_function: func,
            ..Default::default()
        };
        r.input_descs[0].dimension_count = 1;
        r.input_descs[0].sizes[0] = n as u32;
        r.output_desc.dimension_count = 1;
        r.output_desc.sizes[0] = 1;
        let mut r_cpu = vec![0u8; 4];
        let mut r_gpu = vec![0u8; 4];
        assert!(execute_operator_cpu(&r, &[&a_bytes], &mut r_cpu));
        assert!(try_dispatch_elementwise_vulkan(&r, &[&a_bytes], &mut r_gpu));
        approx_eq(&from_bytes(&r_gpu), &from_bytes(&r_cpu));
    }

    // Cast F32 -> F16 -> F32 round-trip and F32 -> I32
    let mut c16 = DmlOperatorDesc {
        op_type: DML_OPERATOR_CAST,
        src_data_type: DML_TENSOR_DATA_TYPE_FLOAT32,
        dst_data_type: DML_TENSOR_DATA_TYPE_FLOAT16,
        ..Default::default()
    };
    c16.input_descs[0].dimension_count = 1;
    c16.input_descs[0].sizes[0] = n as u32;
    c16.output_desc.dimension_count = 1;
    c16.output_desc.sizes[0] = n as u32;
    let mut f16_bytes = vec![0u8; n.div_ceil(2) * 4];
    assert!(try_dispatch_elementwise_vulkan(
        &c16,
        &[&a_bytes],
        &mut f16_bytes
    ));
    c16.src_data_type = DML_TENSOR_DATA_TYPE_FLOAT16;
    c16.dst_data_type = DML_TENSOR_DATA_TYPE_FLOAT32;
    let mut rt_bytes = vec![0u8; n * 4];
    assert!(try_dispatch_elementwise_vulkan(
        &c16,
        &[&f16_bytes],
        &mut rt_bytes
    ));
    approx_eq(&from_bytes(&rt_bytes), &input_a);

    let mut ci = DmlOperatorDesc {
        op_type: DML_OPERATOR_CAST,
        src_data_type: DML_TENSOR_DATA_TYPE_FLOAT32,
        dst_data_type: DML_TENSOR_DATA_TYPE_INT32,
        ..Default::default()
    };
    ci.input_descs[0].dimension_count = 1;
    ci.input_descs[0].sizes[0] = n as u32;
    ci.output_desc.dimension_count = 1;
    ci.output_desc.sizes[0] = n as u32;
    let mut ci_cpu = vec![0u8; n * 4];
    let mut ci_gpu = vec![0u8; n * 4];
    assert!(execute_operator_cpu(&ci, &[&a_bytes], &mut ci_cpu));
    assert!(try_dispatch_elementwise_vulkan(
        &ci,
        &[&a_bytes],
        &mut ci_gpu
    ));
    assert_eq!(ci_gpu, ci_cpu);
}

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

    (rvt.base.Release)(rec);
    (tvt.base.Release)(tbl);
    let cvt = &*((*comp).vtbl as *const IDmlDispatchableVtbl);
    (cvt.base.Release)(comp);
    let ovt = &*((*op).vtbl as *const IDmlObjectVtbl);
    (ovt.Release)(op);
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

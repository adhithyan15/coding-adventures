use executor_protocol::{ExecutorRequest, ExecutorResponse, MessageFrame};
use matrix_cpu::{calibrate, profile, run_graph_on_cpu, CpuExecutor};
use matrix_ir::{DType, GraphBuilder, Shape};
use matrix_runtime::Runtime;

#[test]
fn binary64_advertisement_reaches_registry_calibration_and_wire() {
    let advertised = profile();
    assert_eq!(advertised.supported_dtypes, 0b0010_0111);
    assert_eq!(calibrate().supported_dtypes, advertised.supported_dtypes);

    let reply = CpuExecutor::new().handle(ExecutorRequest::Heartbeat);
    let wire = MessageFrame::response(19, &reply).to_bytes();
    let frame = MessageFrame::from_bytes(&wire).unwrap();
    assert_eq!(frame.correlation_id, 19);
    let decoded = frame.as_response().unwrap();
    assert_eq!(
        decoded,
        ExecutorResponse::Alive {
            profile: advertised
        }
    );
    let ExecutorResponse::Alive { profile } = decoded else {
        panic!("expected a CPU heartbeat");
    };
    let runtime = Runtime::new(profile);
    let cpu = &runtime.executors()[0];
    for dtype in [DType::F32, DType::U8, DType::I32, DType::F64] {
        assert!(cpu.supports_dtype(dtype.wire_tag()));
    }
    for reserved in [3, 4, 6, 7] {
        assert!(!cpu.supports_dtype(reserved));
    }
}

#[test]
fn capability_gated_graph_preserves_binary64_mantissa_bits() {
    let dtype = DType::F64;
    let runtime = Runtime::new(profile());
    assert!(runtime.executors()[0].supports_dtype(dtype.wire_tag()));

    // 1 + 2^-k is one exactly representable binary64 word throughout
    // this range. Every case rounds to 1 if sent through binary32.
    let exponents = 24..=52;
    let deltas: Vec<_> = exponents
        .clone()
        .flat_map(|k| 2f64.powi(-k).to_le_bytes())
        .collect();
    let n = exponents.clone().count();
    let mut g = GraphBuilder::new();
    let delta = g.input(dtype, Shape::from(&[n as u32]));
    let ones = g.constant(
        dtype,
        Shape::from(&[n as u32]),
        1.0_f64.to_le_bytes().repeat(n),
    );
    let sum = g.add(&ones, &delta);
    g.output(&sum);
    let outputs = run_graph_on_cpu(&g.build().unwrap(), &[deltas]).unwrap();
    let expected: Vec<_> = exponents
        .flat_map(|k| (1.0_f64.to_bits() | (1 << (52 - k))).to_le_bytes())
        .collect();
    assert_eq!(outputs, [expected]);
}

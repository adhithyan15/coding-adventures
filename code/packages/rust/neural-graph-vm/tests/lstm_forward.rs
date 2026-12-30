use matrix_cpu::run_graph_on_cpu;
use matrix_ir::{DType, Graph, Op, Shape, TensorId};
use neural_graph_vm::lstm_forward::{
    build_lstm_forward_graph, encode_lstm_input_columns, LstmForwardError, LstmForwardParameters,
    LstmGateParameters,
};

fn gate<'a>(
    input_weights: &'a [f32],
    recurrent_weights: &'a [f32],
    biases: &'a [f32],
) -> LstmGateParameters<'a> {
    LstmGateParameters {
        input_weights,
        recurrent_weights,
        biases,
    }
}

fn run(graph: &Graph, batch: u32, steps: u32, input: &[f32]) -> Vec<Vec<f32>> {
    let encoded = encode_lstm_input_columns(batch, steps, input).unwrap();
    run_graph_on_cpu(graph, &encoded)
        .unwrap()
        .into_iter()
        .map(|bytes| {
            let (values, rest) = bytes.as_chunks::<4>();
            assert!(rest.is_empty());
            values.iter().copied().map(f32::from_le_bytes).collect()
        })
        .collect()
}

fn close(actual: &[Vec<f32>], expected: &[Vec<f64>]) {
    assert_eq!(actual.len(), expected.len());
    for (output, (actual, expected)) in actual.iter().zip(expected).enumerate() {
        assert_eq!(actual.len(), expected.len());
        for (word, (&a, &b)) in actual.iter().zip(expected).enumerate() {
            assert!(
                (f64::from(a) - b).abs() < 5e-6,
                "output {output} word {word}: {a} vs {b}"
            );
        }
    }
}

#[derive(Clone, Copy)]
enum Math {
    Correct,
    SwappedWriteAndForget,
    SquashedCarry,
}

fn reference(
    batch: usize,
    steps: usize,
    input: &[f32],
    parameters: &LstmForwardParameters<'_>,
    form: Math,
) -> Vec<Vec<f64>> {
    let width = parameters.input.input_weights.len();
    let mut expected = vec![vec![0.0; width * batch]; 2 * steps];
    let sigmoid = |z: f64| 1.0 / (1.0 + (-z).exp());
    for row in 0..batch {
        let mut cells = vec![0.0; width];
        let mut hidden = vec![0.0; width];
        for t in 0..steps {
            let x = f64::from(input[t * batch + row]);
            for dest in 0..width {
                let project = |p: LstmGateParameters<'_>| {
                    let history: f64 = hidden
                        .iter()
                        .enumerate()
                        .map(|(source, value)| {
                            f64::from(p.recurrent_weights[source * width + dest]) * value
                        })
                        .sum();
                    history + f64::from(p.biases[dest]) + f64::from(p.input_weights[dest]) * x
                };
                let mut write = sigmoid(project(parameters.input));
                let mut forget = sigmoid(project(parameters.forget));
                if matches!(form, Math::SwappedWriteAndForget) {
                    std::mem::swap(&mut write, &mut forget);
                }
                let prior = if matches!(form, Math::SquashedCarry) {
                    f64::tanh(cells[dest])
                } else {
                    cells[dest]
                };
                let candidate = project(parameters.candidate).tanh();
                let cell = forget * prior + write * candidate;
                cells[dest] = cell;
                expected[2 * t][row * width + dest] = cell;
                expected[2 * t + 1][row * width + dest] =
                    sigmoid(project(parameters.read)) * cell.tanh();
            }
            hidden.copy_from_slice(&expected[2 * t + 1][row * width..(row + 1) * width]);
        }
    }
    expected
}

#[test]
fn scalar_hand_expansion_exposes_cell_then_hidden_for_each_step() {
    let neutral = gate(&[0.0], &[0.0], &[0.0]);
    let parameters = LstmForwardParameters {
        input: neutral,
        forget: neutral,
        candidate: gate(&[1.0], &[1.0], &[0.0]),
        read: neutral,
    };
    let lowered = build_lstm_forward_graph(2, 2, &parameters).unwrap();
    assert_eq!(lowered.samples, [TensorId(0), TensorId(1)]);
    assert_eq!(
        lowered.graph.outputs,
        [
            lowered.cells[0],
            lowered.hidden[0],
            lowered.cells[1],
            lowered.hidden[1]
        ]
    );
    for input in &lowered.graph.inputs {
        assert_eq!(
            (input.dtype, &input.shape),
            (DType::F32, &Shape::from(&[2, 1]))
        );
    }
    let x = [0.75, -0.5, 0.0, 0.25];
    let first = [0.5 * 0.75_f64.tanh(), 0.5 * (-0.5_f64).tanh()];
    let h0 = first.map(|c| 0.5 * c.tanh());
    let c1 = [
        0.5 * (first[0] + h0[0].tanh()),
        0.5 * (first[1] + (0.25 + h0[1]).tanh()),
    ];
    let h1 = c1.map(|c| 0.5 * c.tanh());
    close(
        &run(&lowered.graph, 2, 2, &x),
        &[first.to_vec(), h0.to_vec(), c1.to_vec(), h1.to_vec()],
    );
}

#[test]
fn actual_valid_wrong_graphs_expose_gate_swap_and_squashed_carry() {
    let parameters = LstmForwardParameters {
        input: gate(&[0.3, -0.7], &[0.1, 0.4, -0.15, 0.2], &[-1.2, 1.8]),
        forget: gate(&[-0.5, 0.4], &[0.3, 0.25, 0.5, -0.4], &[1.2, 1.2]),
        candidate: gate(&[1.2, -0.8], &[0.3, 1.4, -0.5, 0.25], &[0.7, -0.2]),
        read: gate(&[0.7, -1.5], &[-0.2, 0.6, 0.5, -0.1], &[-0.8, 0.6]),
    };
    let x = [0.85, -0.9, -0.2, 0.4, 0.65, -0.1, 0.35, 0.8];
    let lowered = build_lstm_forward_graph(2, 4, &parameters).unwrap();
    let correct = run(&lowered.graph, 2, 4, &x);
    close(&correct, &reference(2, 4, &x, &parameters, Math::Correct));
    let swapped = build_lstm_forward_graph(
        2,
        4,
        &LstmForwardParameters {
            input: parameters.forget,
            forget: parameters.input,
            ..parameters
        },
    )
    .unwrap();
    let wrong_gate = run(&swapped.graph, 2, 4, &x);
    close(
        &wrong_gate,
        &reference(2, 4, &x, &parameters, Math::SwappedWriteAndForget),
    );

    // Patch the valid graph's direct use of c[t]. The already-present
    // tanh(c[t]) is topologically available and the shapes are identical.
    let mut squashed = lowered.graph.clone();
    for cell in &lowered.cells[..3] {
        let alternative = squashed
            .ops
            .iter()
            .find_map(|op| match op {
                Op::Tanh { input, output } if input == cell => Some(*output),
                _ => None,
            })
            .unwrap();
        let mut replacements = 0;
        for op in &mut squashed.ops {
            if let Op::Mul { lhs, rhs, .. } = op {
                for input in [lhs, rhs] {
                    if input == cell {
                        *input = alternative;
                        replacements += 1;
                    }
                }
            }
        }
        assert_eq!(replacements, 1);
    }
    squashed.validate().unwrap();
    let wrong_carry = run(&squashed, 2, 4, &x);
    close(
        &wrong_carry,
        &reference(2, 4, &x, &parameters, Math::SquashedCarry),
    );

    assert_eq!(wrong_carry[..2], correct[..2]);
    for wrong in [wrong_gate, wrong_carry] {
        assert!(wrong[6]
            .iter()
            .zip(&correct[6])
            .any(|(a, b)| (a - b).abs() > 0.025));
        assert!(wrong[7]
            .iter()
            .zip(&correct[7])
            .any(|(a, b)| (a - b).abs() > 0.004));
    }

    let mut changed = x;
    changed[0] = -1.1;
    let other = run(&lowered.graph, 2, 4, &changed);
    for (unchanged, changed) in correct.iter().zip(&other) {
        assert!(unchanged[2..]
            .iter()
            .zip(&changed[2..])
            .all(|(a, b)| a.to_bits() == b.to_bits()));
    }
    assert!(other[6][..2]
        .iter()
        .zip(&correct[6][..2])
        .any(|(a, b)| (a - b).abs() > 0.01));
}

#[test]
fn generated_asymmetric_lstm_traces_match_f64() {
    let mut seed = 97643_u32;
    let mut random_words = |count| {
        (0..count)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                ((seed >> 16) as f32 - 32768.0) / 16384.0
            })
            .collect::<Vec<_>>()
    };
    for group in 0..48_u32 {
        let batch = 1 + group % 4;
        let steps = 1 + group % 7;
        let width = (1 + (group / 4) % 8) as usize;
        let p: [_; 4] = std::array::from_fn(|_| {
            (
                random_words(width),
                random_words(width * width),
                random_words(width),
            )
        });
        let [input, forget, candidate, read] = p.each_ref().map(|(w, rec, b)| gate(w, rec, b));
        let parameters = LstmForwardParameters {
            input,
            forget,
            candidate,
            read,
        };
        let x = random_words((batch * steps) as usize);
        let lowered = build_lstm_forward_graph(batch, steps, &parameters).unwrap();
        close(
            &run(&lowered.graph, batch, steps, &x),
            &reference(
                batch as usize,
                steps as usize,
                &x,
                &parameters,
                Math::Correct,
            ),
        );
    }
}

#[test]
fn exact_resource_ledger_and_immediate_dimension_limits() {
    let g = gate(&[2.0; 8], &[-2.0; 64], &[2.0; 8]);
    let max = LstmForwardParameters {
        input: g,
        forget: g,
        candidate: g,
        read: g,
    };
    let lowered = build_lstm_forward_graph(256, 16, &max).unwrap();
    assert_eq!(lowered.graph.ops.len(), 708);
    assert_eq!(lowered.graph.outputs.len(), 32);
    for id in &lowered.graph.outputs {
        assert_eq!(
            lowered.graph.tensor(*id).unwrap().shape,
            Shape::from(&[256, 8])
        );
    }
    let bytes: u64 = lowered
        .graph
        .tensors
        .iter()
        .map(|t| t.shape.byte_size(t.dtype).unwrap())
        .sum();
    let work: u64 = lowered
        .graph
        .ops
        .iter()
        .filter_map(|op| {
            let Op::MatMul { a, b, .. } = op else {
                return None;
            };
            let a = &lowered.graph.tensor(*a).unwrap().shape.dims;
            let b = &lowered.graph.tensor(*b).unwrap().shape.dims;
            Some(u64::from(a[0]) * u64::from(a[1]) * u64::from(b[1]))
        })
        .sum();
    assert_eq!(bytes, 5_704_208);
    assert_eq!(work, 1_179_648);

    for (batch, steps) in [(257, 16), (256, 17), (0, 1), (1, 0), (u32::MAX, u32::MAX)] {
        assert_eq!(
            build_lstm_forward_graph(batch, steps, &max),
            Err(LstmForwardError::InvalidShape)
        );
        assert_eq!(
            encode_lstm_input_columns(batch, steps, &[]),
            Err(LstmForwardError::InvalidShape)
        );
    }
    let big = gate(&[0.0; 9], &[0.0; 81], &[0.0; 9]);
    assert_eq!(
        build_lstm_forward_graph(1, 1, &LstmForwardParameters { input: big, ..max }),
        Err(LstmForwardError::InvalidShape),
    );
}

#[test]
fn malformed_gate_and_input_payloads_never_reach_graph_construction() {
    let neutral = gate(&[0.0, 0.0], &[0.0; 4], &[0.0, 0.0]);
    let parameters = LstmForwardParameters {
        input: neutral,
        forget: neutral,
        candidate: neutral,
        read: neutral,
    };
    for bad in [
        gate(&[0.0], &[0.0; 4], &[0.0; 2]),
        gate(&[0.0; 2], &[0.0; 3], &[0.0; 2]),
        gate(&[0.0; 2], &[0.0; 4], &[]),
    ] {
        assert_eq!(
            build_lstm_forward_graph(
                1,
                1,
                &LstmForwardParameters {
                    read: bad,
                    ..parameters
                }
            ),
            Err(LstmForwardError::ParameterLength),
        );
    }
    for bits in [0x7fc0_0001, 0xff80_0000, 0x4000_0001, 0xc000_0001] {
        let bad = f32::from_bits(bits);
        let weights = [0.0, bad, 0.0, 0.0];
        assert_eq!(
            build_lstm_forward_graph(
                1,
                1,
                &LstmForwardParameters {
                    candidate: LstmGateParameters {
                        recurrent_weights: &weights,
                        ..neutral
                    },
                    ..parameters
                },
            ),
            Err(LstmForwardError::ParameterValue),
        );
        assert_eq!(
            encode_lstm_input_columns(1, 2, &[1.0, bad]),
            Err(LstmForwardError::InputValue)
        );
    }
    assert_eq!(
        encode_lstm_input_columns(1, 2, &[1.0]),
        Err(LstmForwardError::InputLength)
    );
    let bytes = encode_lstm_input_columns(2, 2, &[-0.0, 2.0, -2.0, f32::from_bits(1)]).unwrap();
    assert_eq!(
        bytes[0].as_slice(),
        [(-0.0_f32).to_le_bytes(), 2.0_f32.to_le_bytes()].concat()
    );
    assert_eq!(
        bytes[1].as_slice(),
        [(-2.0_f32).to_le_bytes(), f32::from_bits(1).to_le_bytes()].concat()
    );
    for e in [
        LstmForwardError::InvalidShape,
        LstmForwardError::ParameterLength,
        LstmForwardError::ParameterValue,
        LstmForwardError::InputLength,
        LstmForwardError::InputValue,
    ] {
        assert!(!e.to_string().is_empty());
    }
}

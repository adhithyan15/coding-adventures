use matrix_cpu::run_graph_on_cpu;
use matrix_ir::{DType, Shape, TensorId};
use neural_graph_vm::lstm_forward::{
    build_lstm_continuation_graph, build_lstm_forward_graph, encode_lstm_input_columns,
    LstmContinuationGraph, LstmForwardParameters, LstmGateParameters, LstmInitialStateError,
    MAX_LSTM_CELL_MAGNITUDE,
};

fn from_words(words: &[f32], width: usize) -> LstmForwardParameters<'_> {
    let gate_size = width * (width + 2);
    let bias = width * (width + 1);
    let [input, forget, candidate, read] = std::array::from_fn(|gate| {
        let words = &words[gate * gate_size..(gate + 1) * gate_size];
        LstmGateParameters {
            input_weights: &words[..width],
            recurrent_weights: &words[width..bias],
            biases: &words[bias..],
        }
    });
    LstmForwardParameters {
        input,
        forget,
        candidate,
        read,
    }
}

fn unstride(bytes: &[u8]) -> Vec<f32> {
    let (words, rest) = bytes.as_chunks::<4>();
    assert!(rest.is_empty());
    words.iter().copied().map(f32::from_le_bytes).collect()
}

fn invoke(
    model: &LstmContinuationGraph,
    batch: u32,
    steps: u32,
    samples: &[f32],
    cell: &[f32],
    hidden: &[f32],
) -> Vec<Vec<u8>> {
    let mut bindings = model.encode_initial_state(cell, hidden).unwrap().to_vec();
    bindings.extend(encode_lstm_input_columns(batch, steps, samples).unwrap());
    run_graph_on_cpu(&model.forward.graph, &bindings).unwrap()
}

#[test]
fn named_state_encodes_row_major_exact_words_and_rejects_both_domains() {
    let p = from_words(&[0.0; 4 * 2 * 4], 2);
    let model = build_lstm_continuation_graph(2, 3, &p).unwrap();
    let [cell, hidden] = [model.initial_cell, model.initial_hidden];
    assert_eq!([cell, hidden], [TensorId(0), TensorId(1)]);
    assert_eq!(
        model.forward.samples,
        [TensorId(2), TensorId(3), TensorId(4)]
    );
    assert_eq!(
        model.forward.graph.outputs[4..],
        [model.next_cell, model.next_hidden]
    );
    for id in [cell, hidden, model.next_cell, model.next_hidden] {
        let tensor = model.forward.graph.tensor(id).unwrap();
        assert_eq!(tensor.dtype, DType::F32);
        assert_eq!(tensor.shape, Shape::from(&[2, 2]));
    }
    let cap = MAX_LSTM_CELL_MAGNITUDE;
    let cells = [cap, -cap, -0.0, f32::from_bits(1)];
    let hidden = [1.0, -1.0, 0.0, -0.0];
    let encoded = model.encode_initial_state(&cells, &hidden).unwrap();
    for (data, expect) in encoded.iter().zip([cells, hidden]) {
        assert_eq!(
            data,
            &expect
                .into_iter()
                .flat_map(f32::to_le_bytes)
                .collect::<Vec<_>>()
        );
    }

    for bad in [
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        cap.next_up(),
        -cap.next_up(),
    ] {
        assert_eq!(
            model.encode_initial_state(&[bad, 0.0, 0.0, 0.0], &hidden),
            Err(LstmInitialStateError::CellValue)
        );
    }
    for bad in [
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        1.0_f32.next_up(),
        -1.0_f32.next_up(),
    ] {
        assert_eq!(
            model.encode_initial_state(&cells, &[0.0, 0.0, 0.0, bad]),
            Err(LstmInitialStateError::HiddenValue)
        );
    }
    assert_eq!(
        model.encode_initial_state(&cells[..3], &hidden),
        Err(LstmInitialStateError::Length)
    );
    assert_eq!(
        model.encode_initial_state(&cells, &[0.0; 5]),
        Err(LstmInitialStateError::Length)
    );
}

#[test]
fn initial_state_distinguishes_roles_and_does_not_cross_rows() {
    let zeros = [0.0; 8];
    let mut words = [0.0; 32];
    words[18..22].copy_from_slice(&[0.5, 0.9, -0.7, 0.3]);
    let p = from_words(&words, 2);
    let model = build_lstm_continuation_graph(2, 2, &p).unwrap();
    let cells = [1.4, -1.6, 0.4, 0.5];
    let hidden = [0.5, 0.3, -0.75, 0.8];
    let output = invoke(&model, 2, 2, &zeros[..4], &cells, &hidden);
    let first_cell = unstride(&output[0]);
    let first_hidden = unstride(&output[1]);
    for (row, (c, h)) in cells
        .as_chunks::<2>()
        .0
        .iter()
        .zip(hidden.as_chunks::<2>().0)
        .enumerate()
    {
        for channel in 0..2 {
            let a = f64::from(h[0]) * f64::from(words[18 + channel]);
            let b = f64::from(h[1]) * f64::from(words[20 + channel]);
            let expected_c = 0.5 * (f64::from(c[channel]) + (a + b).tanh());
            let expected_h = 0.5 * expected_c.tanh();
            assert!((f64::from(first_cell[row * 2 + channel]) - expected_c).abs() < 1e-6);
            assert!((f64::from(first_hidden[row * 2 + channel]) - expected_h).abs() < 1e-6);
        }
    }
    for (c, h) in [
        ([0.0, 0.0, 0.4, 0.5], hidden),
        (cells, [0.0, 0.0, -0.75, 0.8]),
    ] {
        let changed = invoke(&model, 2, 2, &zeros[..4], &c, &h);
        assert_ne!(output[0][..8], changed[0][..8]);
        for (a, b) in output.iter().zip(changed) {
            assert_eq!(a[8..], b[8..]);
        }
    }
}

#[test]
fn zero_and_split_execution_reproduce_every_cpu_word() {
    let mut state = 712643_u32;
    let mut vox = || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        ((state & 255) as f32 - 128.0) / 128.0
    };
    for (batch, width, total, first) in [(1, 1, 2, 1), (3, 2, 7, 3), (5, 4, 13, 8), (4, 8, 16, 15)]
    {
        let weights: Vec<_> = (0..4 * width * (width + 2)).map(|_| vox()).collect();
        let p = from_words(&weights, width);
        let xs: Vec<_> = (0..batch * total).map(|_| vox() * 2.0).collect();
        let zero = vec![0.0; batch * width];
        let full = build_lstm_continuation_graph(batch as u32, total as u32, &p).unwrap();
        let original = build_lstm_forward_graph(batch as u32, total as u32, &p).unwrap();
        let zero_state = invoke(&full, batch as u32, total as u32, &xs, &zero, &zero);
        let cols = encode_lstm_input_columns(batch as u32, total as u32, &xs).unwrap();
        assert_eq!(
            zero_state,
            run_graph_on_cpu(&original.graph, &cols).unwrap()
        );
        let a = build_lstm_continuation_graph(batch as u32, first as u32, &p).unwrap();
        let b = build_lstm_continuation_graph(batch as u32, (total - first) as u32, &p).unwrap();
        let cell: Vec<_> = zero.iter().map(|_| vox() * 8.0).collect();
        let hidden: Vec<_> = zero.iter().map(|_| vox()).collect();
        let expected = invoke(&full, batch as u32, total as u32, &xs, &cell, &hidden);
        let mut observed = invoke(
            &a,
            batch as u32,
            first as u32,
            &xs[..first * batch],
            &cell,
            &hidden,
        );
        let carried_cell = unstride(&observed[2 * first - 2]);
        let carried_hidden = unstride(&observed[2 * first - 1]);
        observed.extend(invoke(
            &b,
            batch as u32,
            (total - first) as u32,
            &xs[first * batch..],
            &carried_cell,
            &carried_hidden,
        ));
        assert_eq!(observed, expected);
    }
}

#[test]
fn saturated_write_at_exact_cell_endpoint_remains_admissible() {
    let cap = MAX_LSTM_CELL_MAGNITUDE;
    let weights = [2.0; 4 * 8 * 10];
    let p = from_words(&weights, 8);
    let model = build_lstm_continuation_graph(1, 2, &p).unwrap();
    let observed = invoke(&model, 1, 2, &[2.0; 2], &[cap; 8], &[1.0; 8]);
    for pair in observed.as_chunks::<2>().0 {
        let cell = unstride(&pair[0]);
        let hidden = unstride(&pair[1]);
        assert_eq!(cell, vec![cap; 8]);
        assert_eq!(hidden, vec![1.0; 8]);
        assert!(model.encode_initial_state(&cell, &hidden).is_ok());
    }
}

#[test]
fn largest_descriptor_adds_only_two_state_inputs() {
    let p = from_words(&[0.0; 4 * 8 * 10], 8);
    let zero = build_lstm_forward_graph(256, 16, &p).unwrap();
    let continued = build_lstm_continuation_graph(256, 16, &p).unwrap();
    let bytes = |graph: &matrix_ir::Graph| {
        graph
            .tensors
            .iter()
            .map(|t| t.shape.byte_size(t.dtype).unwrap())
            .sum::<u64>()
    };
    assert_eq!(zero.graph.ops.len(), 708);
    assert_eq!(continued.forward.graph.ops.len(), zero.graph.ops.len());
    assert_eq!(
        continued.forward.graph.outputs.len(),
        zero.graph.outputs.len()
    );
    assert_eq!(
        continued.forward.graph.tensors.len(),
        zero.graph.tensors.len() + 2
    );
    assert_eq!(bytes(&continued.forward.graph), 5_720_592);
    assert!(zero
        .graph
        .constants
        .iter()
        .zip(&continued.forward.graph.constants)
        .all(|(a, b)| a.bytes == b.bytes && a.tensor.shape == b.tensor.shape));
    for (batch, steps) in [(0, 1), (257, 1), (1, 0), (1, 17)] {
        assert_eq!(
            build_lstm_continuation_graph(batch, steps, &p).unwrap_err(),
            build_lstm_forward_graph(batch, steps, &p).unwrap_err()
        );
    }
}

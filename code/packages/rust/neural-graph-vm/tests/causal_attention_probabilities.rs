use matrix_cpu::run_graph_on_cpu;
use matrix_ir::{DType, Shape};
use neural_graph_vm::causal_attention::{
    build_batched_causal_attention, build_batched_causal_attention_with_probabilities,
    encode_batched_causal_attention_inputs, CausalAttentionError, CausalAttentionShape,
};

const RAGGED: CausalAttentionShape = CausalAttentionShape {
    batch: 3,
    tokens: 4,
    query_key_width: 2,
    value_width: 1,
};

fn words(data: &[u8]) -> Vec<f32> {
    let (words, remainder) = data.as_chunks::<4>();
    assert!(remainder.is_empty());
    words.iter().copied().map(f32::from_le_bytes).collect()
}

#[test]
fn probability_binding_uses_an_existing_typed_tensor_after_context() {
    for (shape, lengths) in [
        (
            CausalAttentionShape {
                batch: 1,
                tokens: 1,
                query_key_width: 1,
                value_width: 1,
            },
            vec![1],
        ),
        (RAGGED, vec![4, 2, 0]),
        (
            CausalAttentionShape {
                batch: 8,
                tokens: 32,
                query_key_width: 16,
                value_width: 16,
            },
            vec![32; 8],
        ),
    ] {
        let default = build_batched_causal_attention(shape, &lengths).unwrap();
        let mut opted = build_batched_causal_attention_with_probabilities(shape, &lengths).unwrap();
        assert_eq!(
            opted.forward.graph.outputs,
            [default.contexts, opted.probabilities]
        );
        let readback = opted.forward.graph.tensor(opted.probabilities).unwrap();
        assert_eq!(readback.dtype, DType::F32);
        assert_eq!(
            readback.shape,
            Shape::from(&[shape.batch, shape.tokens, shape.tokens])
        );
        assert!(opted
            .forward
            .graph
            .ops
            .iter()
            .any(|op| op.output() == opted.probabilities));
        assert_eq!(opted.forward.graph.outputs.pop(), Some(opted.probabilities));
        assert_eq!(opted.forward, default);
        assert_eq!(opted.forward.graph.to_bytes(), default.graph.to_bytes());
    }
}

#[test]
fn independent_probability_and_context_oracle_covers_mask_and_ragged_rows() {
    let lengths = [4, 2, 0];
    let result = build_batched_causal_attention_with_probabilities(RAGGED, &lengths).unwrap();
    let q: Vec<_> = (0..24).map(|i| (i as f32 - 11.0) * 0.125).collect();
    let mut k: Vec<_> = (0..24)
        .map(|i| ((i * 7 % 23) as f32 - 11.0) * 0.125)
        .collect();
    let mut v: Vec<_> = (0..12).map(|i| (6.0 - i as f32) * 0.25).collect();
    let run = |k: &[f32], v: &[f32]| {
        let inputs = encode_batched_causal_attention_inputs(RAGGED, &q, k, v).unwrap();
        let output = run_graph_on_cpu(&result.forward.graph, &inputs).unwrap();
        (words(&output[0]), words(&output[1]))
    };
    let (context, probability) = run(&k, &v);
    assert_eq!(probability.len(), 48);
    for (b, &length) in lengths.iter().enumerate() {
        for t in 0..4 {
            let row = &probability[(b * 4 + t) * 4..(b * 4 + t + 1) * 4];
            if t >= length as usize {
                assert!(row.iter().all(|p| p.to_bits() == 0));
                assert_eq!(context[b * 4 + t].to_bits(), 0);
                continue;
            }
            let offset = b * 8;
            let scores: Vec<_> = (0..=t)
                .map(|j| {
                    (f64::from(q[offset + 2 * t]) * f64::from(k[offset + 2 * j])
                        + f64::from(q[offset + 2 * t + 1]) * f64::from(k[offset + 2 * j + 1]))
                        / 2.0_f64.sqrt()
                })
                .collect();
            let total: f64 = scores.iter().map(|s| s.exp()).sum();
            let mut expected_context = 0.0;
            for (j, score) in scores.iter().enumerate() {
                let p = score.exp() / total;
                assert!((f64::from(row[j]) - p).abs() <= 2e-6);
                expected_context += p * f64::from(v[b * 4 + j]);
            }
            assert!((f64::from(context[b * 4 + t]) - expected_context).abs() <= 2e-6);
            assert!(row[t + 1..].iter().all(|p| p.to_bits() == 0));
        }
    }

    // Change a future key for early queries and the sign of all values.
    k[6..8].fill(32.0);
    v.iter_mut().for_each(|x| *x = -*x);
    let (_, changed) = run(&k, &v);
    for i in (0..12).chain(16..48) {
        assert_eq!(probability[i].to_bits(), changed[i].to_bits());
    }
    assert_ne!(&probability[12..16], &changed[12..16]);
}

#[test]
fn extreme_logits_keep_opt_in_probabilities_finite_and_padding_exact() {
    let shape = CausalAttentionShape {
        batch: 2,
        tokens: 3,
        query_key_width: 16,
        value_width: 1,
    };
    let graph = build_batched_causal_attention_with_probabilities(shape, &[3, 0])
        .unwrap()
        .forward
        .graph;
    let q = [32.0; 96];
    let mut keys = q;
    keys[16..32].fill(-32.0);
    let values = [-32.0, 32.0, 0.0, 12.0, -28.0, 10.0];
    let input = encode_batched_causal_attention_inputs(shape, &q, &keys, &values).unwrap();
    let result = run_graph_on_cpu(&graph, &input).unwrap();
    let p = words(&result[1]);
    assert_eq!(&p[..9], &[1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.5, 0.0, 0.5]);
    assert!(p[9..].iter().all(|x| x.to_bits() == 0));
    assert_eq!(words(&result[0]), [-32.0, -32.0, -16.0, 0.0, 0.0, 0.0]);
}

#[test]
fn opt_in_uses_the_same_shape_and_length_admission() {
    for (shape, lengths, expected) in [
        (
            CausalAttentionShape { batch: 9, ..RAGGED },
            vec![4, 2, 0],
            CausalAttentionError::InvalidShape,
        ),
        (
            RAGGED,
            vec![4, 2],
            CausalAttentionError::InvalidValidLengths,
        ),
        (
            RAGGED,
            vec![4, 5, 0],
            CausalAttentionError::InvalidValidLengths,
        ),
    ] {
        assert_eq!(
            build_batched_causal_attention_with_probabilities(shape, &lengths).unwrap_err(),
            expected
        );
        assert_eq!(
            build_batched_causal_attention(shape, &lengths).unwrap_err(),
            expected
        );
    }
}

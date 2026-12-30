use matrix_cpu::run_graph_on_cpu;
use matrix_ir::{DType, Graph, Shape, TensorId};
use neural_graph_vm::causal_attention::{
    build_batched_causal_attention, encode_batched_causal_attention_inputs, CausalAttentionError,
    CausalAttentionShape,
};

fn shape(batch: u32, tokens: u32, query_key_width: u32, value_width: u32) -> CausalAttentionShape {
    CausalAttentionShape {
        batch,
        tokens,
        query_key_width,
        value_width,
    }
}

fn execute(g: &Graph, s: CausalAttentionShape, inputs: &[Vec<f32>; 3]) -> Vec<f32> {
    let [q, k, v] = inputs;
    let encoded = encode_batched_causal_attention_inputs(s, q, k, v).unwrap();
    let [output]: [Vec<u8>; 1] = run_graph_on_cpu(g, &encoded).unwrap().try_into().unwrap();
    let (words, tail) = output.as_chunks::<4>();
    assert!(tail.is_empty());
    words.iter().copied().map(f32::from_le_bytes).collect()
}

fn reference(s: CausalAttentionShape, lengths: &[u32], inputs: &[Vec<f32>; 3]) -> Vec<f64> {
    let (t, dk, dv) = (
        s.tokens as usize,
        s.query_key_width as usize,
        s.value_width as usize,
    );
    let [queries, keys, values] = inputs;
    let mut contexts = vec![0.0; lengths.len() * t * dv];
    for (batch, &length) in lengths.iter().enumerate() {
        let qk_base = batch * t * dk;
        let v_base = batch * t * dv;
        for query in 0..length as usize {
            // The oracle enumerates admitted pairs directly.
            let mut scores = Vec::with_capacity(query + 1);
            for key in 0..=query {
                let mut dot = 0.0;
                for feature in 0..dk {
                    let q = f64::from(queries[qk_base + query * dk + feature]);
                    let k = f64::from(keys[qk_base + key * dk + feature]);
                    dot += q * k;
                }
                scores.push(dot / (dk as f64).sqrt());
            }
            let largest = scores.iter().copied().reduce(f64::max).unwrap();
            let weights: Vec<_> = scores.iter().map(|score| (score - largest).exp()).collect();
            let mass: f64 = weights.iter().sum();
            for feature in 0..dv {
                contexts[v_base + query * dv + feature] = weights
                    .iter()
                    .enumerate()
                    .map(|(key, weight)| {
                        weight / mass * f64::from(values[v_base + key * dv + feature])
                    })
                    .sum();
            }
        }
    }
    contexts
}

fn assert_close(actual: &[f32], oracle: &[f64]) {
    assert_eq!(actual.len(), oracle.len());
    for (index, (&actual, &expected)) in actual.iter().zip(oracle).enumerate() {
        assert!(
            (f64::from(actual) - expected).abs() <= 2e-5,
            "context[{index}]: {actual} vs {expected}"
        );
    }
}

#[test]
fn hand_computed_unequal_widths_respect_zero_one_and_full_lengths() {
    let dimensions = shape(3, 3, 2, 3);
    let lengths = [0, 1, 3];
    let graph = build_batched_causal_attention(dimensions, &lengths).unwrap();
    assert_eq!(
        [graph.queries, graph.keys, graph.values],
        [TensorId(0), TensorId(1), TensorId(2)]
    );
    assert_eq!(graph.graph.outputs, [graph.contexts]);
    assert_eq!(graph.graph.inputs[0].shape, Shape::from(&[3, 3, 2]));
    assert_eq!(graph.graph.inputs[1].shape, Shape::from(&[3, 3, 2]));
    assert_eq!(graph.graph.inputs[2].shape, Shape::from(&[3, 3, 3]));
    let context = graph.graph.tensor(graph.contexts).unwrap();
    assert_eq!(context.shape, Shape::from(&[3, 3, 3]));
    assert_eq!(context.dtype, DType::F32);

    let inputs = [
        vec![0.0; 18],
        vec![0.0; 18],
        vec![
            32.0, -32.0, -0.0, -32.0, 32.0, -1.0, 4.0, -5.0, 6.0, 1.0, -2.0, 3.0, -32.0, 32.0,
            -0.0, 32.0, -32.0, 0.0, 3.0, -3.0, 0.0, 0.0, 3.0, 6.0, 6.0, 0.0, -3.0,
        ],
    ];
    let actual = execute(&graph.graph, dimensions, &inputs);
    let expected = [
        0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, -2.0, 3.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
        3.0, -3.0, 0.0, 1.5, 0.0, 3.0, 3.0, 0.0, 1.0,
    ];
    assert_close(&actual, &expected);
    assert_close(&actual, &reference(dimensions, &lengths, &inputs));
    assert!(actual[..9]
        .iter()
        .chain(&actual[12..18])
        .all(|x| x.to_bits() == 0));
}

#[test]
fn generated_attention_matches_reference_and_isolates_suffixes_and_batches() {
    let mut seed = 641_u32;
    let mut vector = |count| {
        (0..count)
            .map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (seed >> 16) as f32 / 16_384.0 - 2.0
            })
            .collect()
    };
    for case in 0..112 {
        let batch = 2 + case % 4;
        let tokens = 2 + case % 7;
        let dk = 1 + case % 12;
        let dv = 1 + case % 8;
        let dimensions = shape(batch as u32, tokens as u32, dk as u32, dv as u32);
        let mut lengths: Vec<_> = (0..batch)
            .map(|b| ((case + b) % (tokens + 1)) as u32)
            .collect();
        lengths[0] = tokens as u32;
        let mut inputs = [
            vector(batch * tokens * dk),
            vector(batch * tokens * dk),
            vector(batch * tokens * dv),
        ];
        let graph = build_batched_causal_attention(dimensions, &lengths)
            .unwrap()
            .graph;
        let normal = execute(&graph, dimensions, &inputs);
        assert_close(&normal, &reference(dimensions, &lengths, &inputs));

        let prefix = 1 + case % (tokens - 1);
        for (array, width) in inputs.iter_mut().zip([dk, dk, dv]) {
            for (position, value) in array[prefix * width..tokens * width].iter_mut().enumerate() {
                *value = [32.0, -32.0, -0.0, -f32::from_bits(1)][position % 4];
            }
        }
        let changed = execute(&graph, dimensions, &inputs);
        let untouched = normal[..prefix * dv]
            .iter()
            .zip(&changed[..prefix * dv])
            .chain(normal[tokens * dv..].iter().zip(&changed[tokens * dv..]));
        assert!(untouched
            .into_iter()
            .all(|(a, b)| a.to_bits() == b.to_bits()));
        for (b, &length) in lengths.iter().enumerate() {
            let start = (b * tokens + length as usize) * dv;
            let end = (b + 1) * tokens * dv;
            assert!(changed[start..end].iter().all(|x| x.to_bits() == 0));
        }
        assert_ne!(
            normal[prefix * dv..tokens * dv],
            changed[prefix * dv..tokens * dv]
        );
        assert_close(&changed, &reference(dimensions, &lengths, &inputs));
    }
}

#[test]
fn largest_graph_matches_resource_ledger_and_shape_contract() {
    let g = build_batched_causal_attention(shape(8, 32, 16, 16), &[32; 8])
        .unwrap()
        .graph;
    assert_eq!(g.ops.len(), 37);
    let sizes: Vec<_> = g
        .tensors
        .iter()
        .map(|t| {
            assert!(t.shape.rank() <= 4);
            t.shape.byte_size(t.dtype).unwrap()
        })
        .collect();
    assert_eq!(sizes.iter().copied().max(), Some(512 * 1024));
    assert_eq!(sizes.iter().sum::<u64>(), 6_017_040);
    assert!(sizes.iter().sum::<u64>() < 6 * 1024 * 1024);

    for dimensions in [
        shape(0, 1, 1, 1),
        shape(9, 1, 1, 1),
        shape(1, 0, 1, 1),
        shape(1, 33, 1, 1),
        shape(1, 1, 0, 1),
        shape(1, 1, 17, 1),
        shape(1, 1, 1, 0),
        shape(1, 1, 1, 17),
        shape(u32::MAX, 99, 99, 99),
    ] {
        let error = build_batched_causal_attention(dimensions, &[1]).unwrap_err();
        assert_eq!(error, CausalAttentionError::InvalidShape);
        assert!(error.to_string().contains("shape"));
        assert_eq!(
            encode_batched_causal_attention_inputs(dimensions, &[], &[], &[]),
            Err(CausalAttentionError::InvalidShape),
        );
    }
    for lengths in [&[][..], &[0, 1], &[3]] {
        let error = build_batched_causal_attention(shape(1, 2, 1, 1), lengths).unwrap_err();
        assert_eq!(error, CausalAttentionError::InvalidValidLengths);
        assert!(error.to_string().contains("length"));
    }
}

#[test]
fn bounded_fuzz_of_input_encoding_rejects_malformed_payloads() {
    let dimensions = shape(1, 2, 2, 1);
    let valid = [vec![-0.0, 32.0, -32.0, 0.0], vec![1.0; 4], vec![2.0; 2]];
    let [q, k, v] = &valid;
    let encoded = encode_batched_causal_attention_inputs(dimensions, q, k, v).unwrap();
    assert_eq!(encoded[0][..4], (-0.0_f32).to_le_bytes());
    let error = encode_batched_causal_attention_inputs(dimensions, q, k, &v[..1]).unwrap_err();
    assert_eq!(error, CausalAttentionError::InputLength);
    assert!(error.to_string().contains("length"));
    let mut seed = 93_u32;
    for index in 0..480 {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let value = match index % 11 {
            0 => f32::NAN,
            1 => f32::INFINITY,
            2 => -f32::from_bits(32.0_f32.to_bits() + 1),
            _ => f32::from_bits(seed),
        };
        let mut changed = valid.clone();
        let input = &mut changed[index % 3];
        let at = index % input.len();
        input[at] = value;
        let [q, k, v] = &changed;
        let result = encode_batched_causal_attention_inputs(dimensions, q, k, v);
        if value.abs() <= 32.0 {
            assert!(result.is_ok());
        } else {
            let error = result.unwrap_err();
            assert_eq!(error, CausalAttentionError::InputValue);
            assert!(error.to_string().contains("finite"));
        }
    }
}

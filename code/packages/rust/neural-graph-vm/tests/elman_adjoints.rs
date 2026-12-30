use neural_graph_vm::elman_adjoints::{
    build_elman_adjoints_graph, encode_elman_adjoint_inputs, ElmanAdjointParameters,
    ElmanAdjointShape, ElmanAdjointsError as Error,
};

#[test]
fn time_major_wires_detach_from_batch_major_samples() {
    let shape = ElmanAdjointShape {
        batch: 2,
        steps: 2,
        width: 2,
    };
    let weights = ElmanAdjointParameters {
        input_weights: &[1.0, -1.0],
        recurrent_weights: &[0.5, 0.25, -0.25, 0.75],
        biases: &[0.0, 0.125],
    };
    let lower = build_elman_adjoints_graph(shape, weights).unwrap();
    let graph = &lower.graph;
    assert_eq!(
        graph.inputs.iter().map(|t| t.id).collect::<Vec<_>>(),
        [
            lower.initial,
            lower.samples[0],
            lower.samples[1],
            lower.cotangent
        ]
    );
    assert_eq!(
        graph.outputs,
        [
            lower.final_state,
            lower.d_inputs[0],
            lower.d_inputs[1],
            lower.d_initial,
            lower.d_input_weights,
            lower.d_recurrent_weights,
            lower.d_bias
        ]
    );
    let payloads = encode_elman_adjoint_inputs(
        shape,
        &[1.0, -1.0, 2.0, -2.0],
        &[0.25, 0.5, 0.75, 1.0],
        &[1.0, 2.0, -1.0, -2.0],
    )
    .unwrap();
    let expected = [
        vec![1.0_f32, -1.0, 2.0, -2.0],
        vec![0.25, 0.75],
        vec![0.5, 1.0],
        vec![1.0, 2.0, -1.0, -2.0],
    ];
    for (payload, want) in payloads.iter().zip(expected) {
        assert_eq!(
            *payload,
            want.into_iter()
                .flat_map(f32::to_le_bytes)
                .collect::<Vec<_>>()
        );
    }
}

fn parameters<'a>(w: &'a [f32], r: &'a [f32], bias: &'a [f32]) -> ElmanAdjointParameters<'a> {
    ElmanAdjointParameters {
        input_weights: w,
        recurrent_weights: r,
        biases: bias,
    }
}

fn execute(
    shape: ElmanAdjointShape,
    weights: ElmanAdjointParameters<'_>,
    initial: &[f32],
    sequence: &[f32],
    cotangent: &[f32],
) -> Vec<Vec<f32>> {
    let lower = build_elman_adjoints_graph(shape, weights).unwrap();
    let bytes = encode_elman_adjoint_inputs(shape, initial, sequence, cotangent).unwrap();
    let output = matrix_cpu::run_graph_on_cpu(&lower.graph, &bytes).unwrap();
    output
        .iter()
        .map(|values| {
            let (words, trailing) = values.as_chunks::<4>();
            assert!(trailing.is_empty());
            words.iter().copied().map(f32::from_le_bytes).collect()
        })
        .collect()
}

#[test]
fn one_step_nonzero_initial_state_and_arbitrary_cotangent() {
    let geometry = ElmanAdjointShape {
        batch: 1,
        steps: 1,
        width: 2,
    };
    let w = [1.0, -1.0];
    let r = [0.5, 0.25, 0.5, -0.5];
    let b = [-2.5, 1.0];
    let outputs = execute(
        geometry,
        parameters(&w, &r, &b),
        &[2.0, -1.0],
        &[2.0],
        &[3.0, -2.0],
    );
    assert_eq!(
        outputs,
        [
            vec![0.0, 0.0],
            vec![5.0],
            vec![1.0, 2.5],
            vec![6.0, -4.0],
            vec![6.0, -4.0, -3.0, 2.0],
            vec![3.0, -2.0],
        ]
    );
}

#[test]
fn zero_cotangent_and_zero_feedback_have_distinct_effects() {
    let geometry = ElmanAdjointShape {
        batch: 2,
        steps: 3,
        width: 2,
    };
    let w = [0.25, -0.5];
    let bias = [0.125, 0.25];
    let initial = [1.0, -1.0, 2.0, -2.0];
    let sample = [0.5, 0.75, 1.0, 0.125, -0.375, -0.5];
    let upstream = [0.75, -0.5, -1.25, 2.0];
    let feedback = [0.5, -0.25, 0.125, 0.375];
    let alive = execute(
        geometry,
        parameters(&w, &feedback, &bias),
        &initial,
        &sample,
        &upstream,
    );
    let muted = execute(
        geometry,
        parameters(&w, &feedback, &bias),
        &initial,
        &sample,
        &[0.0; 4],
    );
    assert_eq!(alive[0], muted[0]);
    assert!(alive[1].iter().all(|&value| value != 0.0));
    assert!(alive[4].iter().all(|&value| value != 0.0));
    assert!(muted[1..].iter().flatten().all(|&value| value == 0.0));

    let no_feedback = execute(
        geometry,
        parameters(&w, &[0.0; 4], &bias),
        &initial,
        &sample,
        &upstream,
    );
    assert_eq!(no_feedback[1], [0.0, 0.0]);
    assert_eq!(no_feedback[2], [0.0, 0.0]);
    assert!(no_feedback[3].iter().all(|&value| value != 0.0));
    assert_eq!(no_feedback[4], [0.0; 4]);
    assert!(no_feedback[6].iter().all(|&value| value != 0.0));

    // Changing just the first row's cotangent preserves the other
    // sequence's local gradients while changing the shared recurrence.
    let one = execute(
        geometry,
        parameters(&w, &feedback, &bias),
        &initial,
        &sample,
        &[0.0, 0.0, -1.25, 2.0],
    );
    assert_eq!(one[0], alive[0]);
    for d_x in 1..=3 {
        assert_eq!(one[d_x], [0.0, alive[d_x][1]]);
    }
    assert_eq!(&one[4][..2], &[0.0, 0.0]);
    assert_eq!(&one[4][2..], &alive[4][2..]);
    assert_ne!(one[6], alive[6]);
}

#[test]
fn validates_geometry_payloads_and_owns_constants() {
    let shape = ElmanAdjointShape {
        batch: 1,
        steps: 1,
        width: 1,
    };
    for geometry in [
        ElmanAdjointShape { batch: 5, ..shape },
        ElmanAdjointShape { steps: 0, ..shape },
        ElmanAdjointShape { steps: 9, ..shape },
        ElmanAdjointShape { width: 5, ..shape },
        ElmanAdjointShape { width: 0, ..shape },
    ] {
        assert_eq!(
            build_elman_adjoints_graph(geometry, parameters(&[], &[], &[])).unwrap_err(),
            Error::Shape
        );
        assert_eq!(
            encode_elman_adjoint_inputs(geometry, &[], &[], &[]).unwrap_err(),
            Error::Shape
        );
    }
    for (i, vectors) in [
        parameters(&[], &[0.0], &[0.0]),
        parameters(&[0.0], &[], &[0.0]),
        parameters(&[0.0], &[0.0], &[]),
    ]
    .into_iter()
    .enumerate()
    {
        let err = build_elman_adjoints_graph(shape, vectors).unwrap_err();
        assert_eq!(err, Error::ParameterLength);
        assert!(err.to_string().contains("ParameterLength"), "operand {i}");
    }
    for bad in [f32::NAN, f32::NEG_INFINITY, 32.25, -32.25] {
        for params in [
            parameters(&[bad], &[0.0], &[0.0]),
            parameters(&[0.0], &[bad], &[0.0]),
            parameters(&[0.0], &[0.0], &[bad]),
        ] {
            assert_eq!(
                build_elman_adjoints_graph(shape, params).unwrap_err(),
                Error::ParameterValue
            );
        }
        for rows in [[bad, 0.0, 0.0], [0.0, bad, 0.0], [0.0, 0.0, bad]] {
            assert_eq!(
                encode_elman_adjoint_inputs(shape, &rows[..1], &rows[1..2], &rows[2..])
                    .unwrap_err(),
                Error::InputValue
            );
        }
    }
    for (init, sequence, final_gradient) in [
        (&[][..], &[0.0][..], &[0.0][..]),
        (&[0.0][..], &[0.0, 0.0][..], &[0.0][..]),
        (&[0.0][..], &[0.0][..], &[][..]),
    ] {
        assert_eq!(
            encode_elman_adjoint_inputs(shape, init, sequence, final_gradient).unwrap_err(),
            Error::InputLength
        );
    }
    let mut model = [0.25, 0.5, 0.125];
    let compiled =
        build_elman_adjoints_graph(shape, parameters(&model[..1], &model[1..2], &model[2..]))
            .unwrap();
    model.fill(32.0);
    let data = encode_elman_adjoint_inputs(shape, &[-0.0], &[1.0], &[1.0]).unwrap();
    assert_eq!(data[0], (-0.0_f32).to_le_bytes());
    let actual = matrix_cpu::run_graph_on_cpu(&compiled.graph, &data).unwrap();
    let state = f32::from_le_bytes(actual[0][..4].try_into().unwrap());
    assert_eq!(state, 0.375_f32.tanh());
}

#[test]
fn maximum_shape_has_exact_native_resource_accounting() {
    let geometry = ElmanAdjointShape {
        batch: 4,
        steps: 8,
        width: 4,
    };
    let graph = build_elman_adjoints_graph(geometry, parameters(&[1.0; 4], &[1.0; 16], &[1.0; 4]))
        .unwrap()
        .graph;
    graph.validate().unwrap();
    let table: u64 = graph
        .tensors
        .iter()
        .map(|tensor| tensor.shape.numel().unwrap())
        .sum();
    let literals: usize = graph
        .constants
        .iter()
        .map(|constant| constant.bytes.len())
        .sum();
    assert_eq!(table, 1904);
    assert_eq!(literals, 240);
    assert_eq!(table * 4 + literals as u64, 7856);
    assert_eq!(graph.ops.len(), 148);
    assert!(graph
        .tensors
        .iter()
        .all(|tensor| tensor.shape.rank() <= 2 && tensor.shape.numel().unwrap() <= 16));
    assert_eq!(graph.ops.iter().filter(|op| matches!(op, matrix_ir::Op::ReduceSum { axes, keep_dims:false, .. } if axes.as_slice() == [0])).count(), 8);

    let outputs = execute(
        geometry,
        parameters(&[32.0; 4], &[32.0; 16], &[32.0; 4]),
        &[32.0; 16],
        &[32.0; 32],
        &[32.0; 16],
    );
    assert_eq!(outputs[0], [1.0; 16]);
    assert!(outputs[1..].iter().flatten().all(|&value| value == 0.0));
}

fn objective(
    shape: ElmanAdjointShape,
    x: &[f64],
    initial: &[f64],
    w: &[f64],
    r: &[f64],
    bias: &[f64],
    u: &[f32],
) -> f64 {
    let h = shape.width as usize;
    let t = shape.steps as usize;
    x.chunks_exact(t)
        .zip(initial.chunks_exact(h))
        .zip(u.chunks_exact(h))
        .map(|((sequence, start), d_state)| {
            let mut state = start.to_vec();
            for &value in sequence {
                let old = state;
                state = (0..h)
                    .map(|j| {
                        let mut z = bias[j] + w[j] * value;
                        for i in (0..h).rev() {
                            z += old[i] * r[i * h + j];
                        }
                        z.tanh()
                    })
                    .collect();
            }
            state
                .iter()
                .zip(d_state)
                .map(|(&v, &d)| v * f64::from(d))
                .sum::<f64>()
        })
        .sum()
}

#[test]
fn independent_finite_differences_for_every_binding() {
    let mut seed = 20_853_u32;
    let mut next = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        ((seed >> 21) as f32 - 1024.0) / 1355.0
    };
    let mut checks = 0;
    let mut worst: f64 = 0.0;
    for case in 0..64 {
        let batch = 1 + case % 4;
        let width = 1 + (case / 2) % 4;
        let steps = 1 + (case / 4) % 8;
        let shape = ElmanAdjointShape {
            batch,
            steps,
            width,
        };
        let x: Vec<_> = (0..batch * steps).map(|_| next()).collect();
        let initial: Vec<_> = (0..batch * width).map(|_| next()).collect();
        let w: Vec<_> = (0..width).map(|_| next()).collect();
        let r: Vec<_> = (0..width * width).map(|_| next()).collect();
        let b: Vec<_> = (0..width).map(|_| next()).collect();
        let u: Vec<_> = (0..batch * width).map(|_| next()).collect();
        let got = execute(shape, parameters(&w, &r, &b), &initial, &x, &u);
        let h_t = objective(
            shape,
            &x.iter().copied().map(f64::from).collect::<Vec<_>>(),
            &initial.iter().copied().map(f64::from).collect::<Vec<_>>(),
            &w.iter().copied().map(f64::from).collect::<Vec<_>>(),
            &r.iter().copied().map(f64::from).collect::<Vec<_>>(),
            &b.iter().copied().map(f64::from).collect::<Vec<_>>(),
            &u,
        );
        let observed = got[0]
            .iter()
            .zip(&u)
            .map(|(&h, &d)| f64::from(h) * f64::from(d))
            .sum::<f64>();
        assert!((observed - h_t).abs() <= 2e-6);
        let dx: Vec<_> = (0..batch as usize)
            .flat_map(|row| got[1..=steps as usize].iter().map(move |t| t[row]))
            .collect();
        let actual = [
            &dx,
            &got[steps as usize + 1],
            &got[steps as usize + 2],
            &got[steps as usize + 3],
            &got[steps as usize + 4],
        ];
        let mut rows =
            [x, initial, w, r, b].map(|row| row.into_iter().map(f64::from).collect::<Vec<_>>());
        let loss = |a: &[Vec<f64>; 5]| objective(shape, &a[0], &a[1], &a[2], &a[3], &a[4], &u);
        const EPS: f64 = 1e-6;
        for (operand, value) in actual.iter().enumerate() {
            assert_eq!(value.len(), rows[operand].len());
            for (index, actual) in value.iter().enumerate() {
                let center = rows[operand][index];
                rows[operand][index] = center + EPS;
                let upper = loss(&rows);
                rows[operand][index] = center - EPS;
                let lower = loss(&rows);
                rows[operand][index] = center;
                let expected = (upper - lower) / (2.0 * EPS);
                let drift = (expected - f64::from(*actual)).abs();
                assert!(
                    drift <= 2e-6,
                    "case {case} operand {operand} at {index}: {actual} vs {expected}"
                );
                worst = worst.max(drift);
                checks += 1;
            }
        }
    }
    assert_eq!(checks, 1952);
    eprintln!("64 settings, {checks} independent finite differences, maximum drift {worst:.10}");
}

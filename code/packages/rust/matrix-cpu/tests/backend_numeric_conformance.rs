//! Exercise placed CPU operations from authored MatrixIR and compare bytes
//! with small scalar oracles that do not use the executor's buffer helpers.

use matrix_cpu::{run_graph_on_cpu, PreparedCpuGraph};
use matrix_ir::{DType, Graph, GraphBuilder, Shape};

const DTYPES: [DType; 4] = [DType::F32, DType::F64, DType::I32, DType::U8];

fn encode(dtype: DType, values: &[f64]) -> Vec<u8> {
    match dtype {
        DType::F32 => values
            .iter()
            .flat_map(|&x| (x as f32).to_le_bytes())
            .collect(),
        DType::F64 => values.iter().flat_map(|x| x.to_le_bytes()).collect(),
        DType::I32 => values
            .iter()
            .flat_map(|&x| (x as i32).to_le_bytes())
            .collect(),
        DType::U8 => values.iter().map(|&x| x as u8).collect(),
    }
}

fn checked_outputs(graph: &Graph, inputs: &[Vec<u8>]) -> Vec<Vec<u8>> {
    let ordinary = run_graph_on_cpu(graph, inputs).unwrap();
    let prepared = PreparedCpuGraph::prepare(graph, 1024 * 1024).unwrap();
    assert_eq!(prepared.run(inputs).unwrap(), ordinary);
    ordinary
}

// Use wide arithmetic and reduce modulo the dtype rather than calling the
// narrow wrapping operations that the executor uses.
fn integer_word(dtype: DType, wide: i64) -> f64 {
    match dtype {
        DType::I32 => {
            let offset = 1_i64 << 31;
            ((wide + offset).rem_euclid(2 * offset) - offset) as f64
        }
        DType::U8 => wide.rem_euclid(256) as f64,
        DType::F32 | DType::F64 => wide as f64,
    }
}

#[test]
fn elementwise_predicates_and_selection_match_scalar_words_for_every_dtype() {
    for dtype in DTYPES {
        let (left, right) = match dtype {
            DType::I32 => (
                [i64::from(i32::MIN), i64::from(i32::MAX), -8, 4],
                [-1, 2, -8, 3],
            ),
            DType::U8 => ([250, 1, 7, 0], [10, 2, 7, 1]),
            DType::F32 | DType::F64 => ([-9, -2, 7, 4], [2, -1, 7, -3]),
        };
        let mut graph = GraphBuilder::new();
        let x = graph.input(dtype, Shape::from(&[4]));
        let y = graph.input(dtype, Shape::from(&[4]));
        let neg = graph.neg(&x);
        let abs = graph.abs(&x);
        let sum = graph.add(&x, &y);
        let sub = graph.sub(&x, &y);
        let mul = graph.mul(&x, &y);
        let max = graph.max(&x, &y);
        let min = graph.min(&x, &y);
        let eq = graph.equal(&x, &y);
        let lt = graph.less(&x, &y);
        let gt = graph.greater(&x, &y);
        let selected = graph.where_(&lt, &sum, &sub);
        for output in [
            &neg, &abs, &sum, &sub, &mul, &max, &min, &eq, &lt, &gt, &selected,
        ] {
            graph.output(output);
        }

        let mut expected = vec![Vec::new(); 11];
        for (x, y) in left.into_iter().zip(right) {
            let values = [
                -x,
                x.abs(),
                x + y,
                x - y,
                x * y,
                x.max(y),
                x.min(y),
                i64::from(x == y),
                i64::from(x < y),
                i64::from(x > y),
                if x < y { x + y } else { x - y },
            ];
            for (slot, value) in expected.iter_mut().zip(values) {
                slot.push(integer_word(dtype, value));
            }
        }
        let expected: Vec<_> = expected
            .iter()
            .enumerate()
            .map(|(i, values)| {
                encode(
                    if (7..10).contains(&i) {
                        DType::U8
                    } else {
                        dtype
                    },
                    values,
                )
            })
            .collect();
        let input = [
            encode(dtype, &left.map(|x| x as f64)),
            encode(dtype, &right.map(|x| x as f64)),
        ];
        assert_eq!(
            checked_outputs(&graph.build().unwrap(), &input),
            expected,
            "{dtype:?}"
        );
    }
}

fn decode_float(dtype: DType, data: &[u8]) -> Vec<f64> {
    match dtype {
        DType::F32 => data
            .as_chunks::<4>()
            .0
            .iter()
            .map(|word| f64::from(f32::from_le_bytes(*word)))
            .collect(),
        DType::F64 => data
            .as_chunks::<8>()
            .0
            .iter()
            .map(|word| f64::from_le_bytes(*word))
            .collect(),
        _ => unreachable!("this fixture only builds floating operations"),
    }
}

#[test]
fn floating_nonlinear_and_division_match_independent_reference_values() {
    use std::f64::consts::{E, LN_2};

    let references = [
        [0.5, 1.0, 2.0, 3.0],
        [
            1.284_025_416_687_741_4,
            E,
            54.598_150_033_144_236,
            8_103.083_927_575_384,
        ],
        [-2.0 * LN_2, 0.0, 2.0 * LN_2, 2.197_224_577_336_219_6],
        [
            0.244_918_662_403_709_13,
            0.761_594_155_955_764_9,
            0.999_329_299_739_067,
            0.999_999_969_540_041,
        ],
        [4.0, 1.0, 0.25, 1.0 / 9.0],
        [0.125, 0.5, 8.0, 18.0],
        [0.0625, 1.0, 2.0, 3.0],
    ];
    for (dtype, tolerance) in [(DType::F32, 2e-6), (DType::F64, 2e-14)] {
        let mut graph = GraphBuilder::new();
        let x = graph.input(dtype, Shape::from(&[4]));
        let y = graph.input(dtype, Shape::from(&[4]));
        let sqrt = graph.sqrt(&x);
        let exp = graph.exp(&x);
        let log = graph.log(&x);
        let tanh = graph.tanh(&x);
        let recip = graph.recip(&x);
        let div = graph.div(&x, &y);
        let pow = graph.pow(&x, &y);
        for output in [&sqrt, &exp, &log, &tanh, &recip, &div, &pow] {
            graph.output(output);
        }
        let input = [
            encode(dtype, &[0.25, 1.0, 4.0, 9.0]),
            encode(dtype, &[2.0, 2.0, 0.5, 0.5]),
        ];
        let outputs = checked_outputs(&graph.build().unwrap(), &input);
        assert_eq!(outputs.len(), references.len());
        for (slot, (data, expected)) in outputs.iter().zip(references).enumerate() {
            let actual = decode_float(dtype, data);
            assert_eq!(actual.len(), expected.len());
            for (value, expected) in actual.into_iter().zip(expected) {
                assert!(
                    (value - expected).abs() <= tolerance * expected.abs().max(1.0),
                    "{dtype:?} output {slot}: {value} vs {expected}"
                );
            }
        }
    }
}

#[test]
fn reductions_cover_all_and_disconnected_axes_preserving_group_order() {
    for dtype in DTYPES {
        for [planes, rows, cols] in [[2, 3, 4], [3, 2, 2]] {
            let mut graph = GraphBuilder::new();
            let x = graph.input(dtype, Shape::from(&[planes, rows, cols]));
            let mut values = Vec::new();
            let mut by_row = vec![Vec::new(); rows as usize];
            let mut by_plane_column = vec![Vec::new(); (planes * cols) as usize];
            for p in 0..planes {
                for r in 0..rows {
                    for c in 0..cols {
                        let unsigned = i64::from((p * 5 + r * 3 + c) % 11);
                        let value = if dtype == DType::U8 {
                            unsigned
                        } else {
                            unsigned - 6
                        };
                        values.push(value);
                        by_row[r as usize].push(value);
                        by_plane_column[(p * cols + c) as usize].push(value);
                    }
                }
            }

            // The reference groups are formed above by explicit plane, row
            // and column indices, independent of IR axis/stride arithmetic.
            let all = [values.clone()];
            let mut expected = Vec::new();
            for (axes, collapsed, kept, groups) in [
                (&[][..], vec![], vec![1, 1, 1], &all[..]),
                (&[2, 0][..], vec![rows], vec![1, rows, 1], &by_row[..]),
                (
                    &[1][..],
                    vec![planes, cols],
                    vec![planes, 1, cols],
                    &by_plane_column[..],
                ),
            ] {
                for (keep_dims, shape) in [(false, collapsed), (true, kept)] {
                    let sum = graph.reduce_sum(&x, axes.to_vec(), keep_dims);
                    let max = graph.reduce_max(&x, axes.to_vec(), keep_dims);
                    let mean = graph.reduce_mean(&x, axes.to_vec(), keep_dims);
                    let (mut sums, mut maxes, mut means) = (Vec::new(), Vec::new(), Vec::new());
                    for group in groups {
                        let sum: i64 = group.iter().sum();
                        let count = i64::try_from(group.len()).unwrap();
                        assert!(dtype != DType::U8 || sum < 256);
                        sums.push(sum as f64);
                        maxes.push(*group.iter().max().unwrap() as f64);
                        means.push(match dtype {
                            DType::I32 | DType::U8 => (sum / count) as f64,
                            DType::F32 | DType::F64 => sum as f64 / count as f64,
                        });
                    }
                    for (output, oracle) in [(&sum, sums), (&max, maxes), (&mean, means)] {
                        assert_eq!(output.shape.dims, shape);
                        graph.output(output);
                        expected.push(encode(dtype, &oracle));
                    }
                }
            }
            let input = [encode(
                dtype,
                &values.iter().map(|&x| x as f64).collect::<Vec<_>>(),
            )];
            assert_eq!(
                checked_outputs(&graph.build().unwrap(), &input),
                expected,
                "{dtype:?}"
            );
        }
    }
}

#[test]
fn rectangular_matrix_products_match_wide_dot_products_for_each_dtype() {
    for dtype in DTYPES {
        for (m, k, n) in [(1_u32, 3_u32, 2_u32), (3, 2, 4), (2, 4, 3)] {
            let mut graph = GraphBuilder::new();
            let left = graph.input(dtype, Shape::from(&[m, k]));
            let right = graph.input(dtype, Shape::from(&[k, n]));
            let result = graph.matmul(&left, &right);
            graph.output(&result);
            let value = |i, scale| {
                if dtype == DType::U8 {
                    i64::from((i * scale + 231) % 256)
                } else {
                    i64::from((i * scale + 1) % 11) - 5
                }
            };
            let a: Vec<_> = (0..m * k).map(|index| value(index, 9)).collect();
            let b: Vec<_> = (0..k * n).map(|index| value(index, 3)).collect();
            let mut expected = Vec::new();
            for row in a.chunks_exact(k as usize) {
                for column in 0..n as usize {
                    let dot: i64 = row
                        .iter()
                        .zip(b[column..].iter().step_by(n as usize))
                        .map(|(lhs, rhs)| lhs * rhs)
                        .sum();
                    expected.push(integer_word(dtype, dot));
                }
            }
            let inputs = [
                encode(dtype, &a.iter().map(|&x| x as f64).collect::<Vec<_>>()),
                encode(dtype, &b.iter().map(|&x| x as f64).collect::<Vec<_>>()),
            ];
            assert_eq!(
                checked_outputs(&graph.build().unwrap(), &inputs),
                [encode(dtype, &expected)]
            );
        }
    }
}

#[test]
fn cast_matrix_and_endpoint_rounding_match_literal_words() {
    let mut graph = GraphBuilder::new();
    let matrix = DTYPES.map(|dtype| graph.input(dtype, Shape::from(&[4])));
    let float_cases = [DType::F32, DType::F64].map(|dtype| graph.input(dtype, Shape::from(&[6])));
    let input = graph.input(DType::I32, Shape::from(&[2]));

    let mut inputs = Vec::new();
    let mut expected = Vec::new();
    for (src, tensor) in DTYPES.into_iter().zip(&matrix) {
        inputs.push(encode(src, &[0.0, 1.0, 127.0, 255.0]));
        for dst in DTYPES {
            let output = graph.cast(tensor, dst);
            graph.output(&output);
            expected.push(encode(dst, &[0.0, 1.0, 127.0, 255.0]));
        }
    }
    for (src, tensor) in [DType::F32, DType::F64].into_iter().zip(&float_cases) {
        inputs.push(encode(src, &[-300.75, -1.75, -0.0, 63.75, 255.75, 300.75]));
        let output = graph.cast(tensor, DType::U8);
        graph.output(&output);
        expected.push(vec![0, 0, 0, 63, 255, 255]);
        let output = graph.cast(tensor, DType::I32);
        graph.output(&output);
        expected.push(encode(DType::I32, &[-300.0, -1.0, 0.0, 63.0, 255.0, 300.0]));
    }
    inputs.push(encode(DType::I32, &[16_777_217.0, -16_777_217.0]));
    let output = graph.cast(&input, DType::F32);
    graph.output(&output);
    expected.push(encode(DType::F32, &[16_777_216.0, -16_777_216.0]));
    let output = graph.cast(&input, DType::F64);
    graph.output(&output);
    expected.push(encode(DType::F64, &[16_777_217.0, -16_777_217.0]));
    assert_eq!(checked_outputs(&graph.build().unwrap(), &inputs), expected);
}

#[test]
fn composed_layout_operations_preserve_independent_word_order() {
    for dtype in DTYPES {
        for columns in [3, 5] {
            let mut graph = GraphBuilder::new();
            let x = graph.input(dtype, Shape::from(&[1, 2, columns]));
            let retained = columns.div_ceil(2);
            let tail = graph.input(dtype, Shape::from(&[retained, 1]));
            let repeated = graph.broadcast(&x, Shape::from(&[2, 2, columns]));
            let columns_first = graph.transpose(&repeated, vec![2, 0, 1]);
            let even_columns = graph.slice(&columns_first, 0, 0, columns, 2);
            let flat = graph.reshape(&even_columns, Shape::from(&[retained, 4]));
            let joined = graph.concat(&[&flat, &tail], 1);
            for output in [&repeated, &columns_first, &even_columns, &flat, &joined] {
                graph.output(output);
            }

            let word_bytes = dtype.size_bytes();
            let make_words = |n, base| -> Vec<Vec<u8>> {
                (0..n)
                    .map(|index| {
                        (0..word_bytes)
                            .map(|byte| (base + index * 17 + byte * 31) as u8)
                            .collect()
                    })
                    .collect()
            };
            let matrix = make_words((2 * columns) as usize, 7);
            let tail_words = make_words(retained as usize, 129);
            let repeated: Vec<_> = matrix
                .iter()
                .cycle()
                .take(matrix.len() * 2)
                .flatten()
                .copied()
                .collect();
            let mut transposed = Vec::new();
            let mut sliced = Vec::new();
            let mut joined = Vec::new();
            for column in 0..columns as usize {
                let words = [&matrix[column], &matrix[columns as usize + column]];
                let lanes: Vec<_> = words
                    .into_iter()
                    .cycle()
                    .take(4)
                    .flatten()
                    .copied()
                    .collect();
                transposed.extend_from_slice(&lanes);
                if column % 2 == 0 {
                    sliced.extend_from_slice(&lanes);
                    joined.extend_from_slice(&lanes);
                    joined.extend_from_slice(&tail_words[column / 2]);
                }
            }
            let inputs = [
                matrix.into_iter().flatten().collect(),
                tail_words.into_iter().flatten().collect(),
            ];
            let expected = [repeated, transposed, sliced.clone(), sliced, joined];
            assert_eq!(checked_outputs(&graph.build().unwrap(), &inputs), expected);
        }
    }
}

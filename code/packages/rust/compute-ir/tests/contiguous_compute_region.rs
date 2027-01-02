use compute_ir::{
    BufferId, ComputeGraph, ComputeIrError, ContiguousComputeRegionError as Error,
    DisjointRegionShapeError as ShapeError, ExecutorId, OpTiming, PlacedConstant, PlacedOp,
    PlacedTensor, Residency, WIRE_FORMAT_VERSION,
};
use matrix_ir::{DType, Op, Shape, TensorId};
use std::ops::Range;

const CPU: ExecutorId = ExecutorId(0);
const GPU: ExecutorId = ExecutorId(7);
const TIMING: OpTiming = OpTiming { estimated_ns: 1 };

fn at(executor: ExecutorId, buffer: u64) -> Residency {
    Residency {
        executor,
        buffer: BufferId(buffer),
    }
}

fn desc(id: u32, executor: ExecutorId, buffer: u64) -> PlacedTensor {
    PlacedTensor {
        id: TensorId(id),
        dtype: DType::F32,
        shape: Shape::from(&[1]),
        residency: at(executor, buffer),
    }
}

fn reserve(residency: Residency) -> PlacedOp {
    PlacedOp::Alloc {
        residency,
        bytes: 4,
    }
}

fn free(residency: Residency) -> PlacedOp {
    PlacedOp::Free { residency }
}

fn compute(executor: ExecutorId, op: Op) -> PlacedOp {
    PlacedOp::Compute {
        executor,
        op,
        timing: TIMING,
    }
}

fn add(lhs: u32, rhs: u32, output: u32) -> PlacedOp {
    compute(
        GPU,
        Op::Add {
            lhs: TensorId(lhs),
            rhs: TensorId(rhs),
            output: TensorId(output),
        },
    )
}

fn copy(tensor: u32, src: Residency, dst: Residency) -> PlacedOp {
    PlacedOp::Transfer {
        tensor: TensorId(tensor),
        src,
        dst,
        bytes: 4,
        timing: TIMING,
    }
}

fn graph(tensors: Vec<PlacedTensor>, inputs: &[usize], ops: Vec<PlacedOp>) -> ComputeGraph {
    ComputeGraph {
        format_version: WIRE_FORMAT_VERSION,
        inputs: inputs.iter().map(|&id| tensors[id].clone()).collect(),
        outputs: Vec::new(),
        constants: Vec::new(),
        tensors,
        ops,
    }
}

fn two_steps(buffers: [u64; 4], lhs: [u32; 2], rhs: [u32; 2]) -> (ComputeGraph, Range<usize>) {
    let tensors: Vec<_> = (0..4)
        .zip(buffers)
        .map(|(id, buffer)| desc(id, GPU, buffer))
        .collect();
    let mut ops = Vec::new();
    for (index, &buffer) in buffers.iter().enumerate().skip(2) {
        if !buffers[..index].contains(&buffer) {
            ops.push(reserve(at(GPU, buffer)));
        }
    }
    let start = ops.len();
    ops.extend([add(lhs[0], lhs[1], 2), add(rhs[0], rhs[1], 3)]);
    (graph(tensors, &[0, 1], ops), start..start + 2)
}

#[test]
fn transferred_inputs_internal_values_and_staged_writes_in_stable_order() {
    let from = at(CPU, 4);
    let into = at(GPU, 4);
    let b = at(GPU, 5);
    let tmp = at(GPU, 6);
    let out = at(GPU, 7);
    // Dormant row 4 aliases a write address. Row 5 will use it later,
    // after the region completes and a new allocation generation begins.
    let mut plan = graph(
        vec![
            desc(0, CPU, 4),
            desc(1, GPU, 5),
            desc(2, GPU, 6),
            desc(3, GPU, 7),
            desc(4, GPU, 6),
            desc(5, GPU, 6),
        ],
        &[0, 1],
        vec![
            reserve(into),
            copy(0, from, into),
            reserve(tmp),
            reserve(out),
            add(1, 1, 2),
            add(2, 0, 3),
            free(tmp),
            reserve(tmp),
            add(3, 3, 5),
        ],
    );
    plan.outputs.push(plan.tensors[3].clone());
    plan.validate().unwrap();
    let result = plan.check_contiguous_compute_region(4..6, GPU).unwrap();
    assert_eq!(
        result.required_inputs(),
        &[(TensorId(1), b), (TensorId(0), into)]
    );
    assert_eq!(
        result.staged_outputs(),
        &[(TensorId(2), tmp), (TensorId(3), out)]
    );
    let one = plan.check_contiguous_compute_region(5..6, GPU).unwrap();
    assert_eq!(
        one.required_inputs(),
        &[(TensorId(2), tmp), (TensorId(0), into)]
    );
    assert_eq!(one.staged_outputs(), &[(TensorId(3), out)]);
}

#[test]
fn catches_late_write_to_alternate_alias_with_no_logical_raw_edge() {
    let (plan, region) = two_steps([1, 2, 3, 1], [0, 0], [1, 1]);
    plan.validate().unwrap();
    assert!(plan.placement_score().is_ok());
    let [PlacedOp::Compute { op: first, .. }, PlacedOp::Compute { op: last, .. }] =
        &plan.ops[region.clone()]
    else {
        panic!("expected two compute records")
    };
    // The first op reads tensor 0 and the other writes tensor 3 into
    // tensor 0's buffer. No logical read-after-write edge captures this.
    assert!(!first.inputs().contains(&last.output()));
    assert!(!last.inputs().contains(&first.output()));
    assert_eq!(
        plan.check_contiguous_compute_region(region.clone(), GPU),
        Err(Error::OccupiedOutput {
            op_index: region.start + 1,
            tensor: TensorId(3),
            residency: at(GPU, 1)
        }),
    );
}

#[test]
fn malformed_ranges_and_selected_member_errors() {
    let (mut plan, region) = two_steps([1, 2, 3, 4], [0, 0], [2, 1]);
    let reversed = Range { start: 5, end: 2 };
    for range in [0..0, reversed, 1..usize::MAX] {
        assert_eq!(
            plan.check_contiguous_compute_region(range, GPU),
            Err(Error::InvalidRange)
        );
    }
    plan.format_version += 1;
    assert_eq!(
        plan.check_contiguous_compute_region(region.clone(), GPU),
        Err(Error::InvalidGraph(
            ComputeIrError::UnsupportedFormatVersion(2)
        ))
    );
    plan.format_version = WIRE_FORMAT_VERSION;
    assert_eq!(
        plan.check_contiguous_compute_region(0..3, GPU),
        Err(Error::NonCompute { op_index: 0 })
    );
    assert_eq!(
        plan.check_contiguous_compute_region(region.clone(), CPU),
        Err(Error::WrongExecutor {
            op_index: region.start,
            expected: CPU,
            actual: GPU
        })
    );
    plan.ops.push(free(at(GPU, 3)));
    assert_eq!(
        plan.check_contiguous_compute_region(region.start..plan.ops.len(), GPU),
        Err(Error::NonCompute {
            op_index: region.end
        })
    );
    plan.ops[region.start] = compute(
        GPU,
        Op::Const {
            constant: 0,
            output: TensorId(2),
        },
    );
    plan.constants.push(PlacedConstant {
        tensor: TensorId(0),
        bytes: vec![0; 4],
        residency: at(GPU, 1),
    });
    plan.validate().unwrap();
    assert_eq!(
        plan.check_contiguous_compute_region(region.clone(), GPU),
        Err(Error::Constant {
            op_index: region.start
        })
    );
}

#[test]
fn move_away_leaves_written_storage_until_explicit_free() {
    let src = at(GPU, 5);
    let dst = at(CPU, 5);
    let mut plan = graph(
        vec![desc(0, GPU, 5), desc(1, GPU, 6), desc(2, GPU, 5)],
        &[0, 1],
        vec![reserve(dst), copy(0, src, dst), add(1, 1, 2)],
    );
    plan.validate().unwrap();
    assert_eq!(
        plan.check_contiguous_compute_region(2..3, GPU),
        Err(Error::OccupiedOutput {
            op_index: 2,
            tensor: TensorId(2),
            residency: src
        })
    );
    plan.ops.splice(2..2, [free(src), reserve(src)]);
    let result = plan.check_contiguous_compute_region(4..5, GPU).unwrap();
    assert_eq!(result.staged_outputs(), &[(TensorId(2), src)]);
    // Reusing this physical generation still cannot redefine an old logical ID.
    plan.ops[4] = add(1, 1, 0);
    assert_eq!(
        plan.check_contiguous_compute_region(4..5, GPU),
        Err(Error::ReboundOutput {
            op_index: 4,
            tensor: TensorId(0)
        })
    );

    let original = at(CPU, 8);
    plan.inputs[0].residency = original;
    plan.ops = vec![
        reserve(src),
        copy(0, original, src),
        copy(0, src, original),
        add(1, 1, 2),
    ];
    plan.validate().unwrap();
    assert_eq!(
        plan.check_contiguous_compute_region(3..4, GPU),
        Err(Error::OccupiedOutput {
            op_index: 3,
            tensor: TensorId(2),
            residency: src
        })
    );
    assert_eq!(
        plan.check_contiguous_compute_region(2..4, GPU),
        Err(Error::NonCompute { op_index: 2 })
    );
    // Even with no current binding, Free must not reset the logical ID history.
    plan.ops
        .splice(3..3, [free(original), free(src), reserve(src)]);
    plan.ops[6] = add(1, 1, 0);
    plan.validate().unwrap();
    assert_eq!(
        plan.check_contiguous_compute_region(6..7, GPU),
        Err(Error::ReboundOutput {
            op_index: 6,
            tensor: TensorId(0)
        })
    );
}

#[test]
fn prefix_ownership_refuses_aliases_and_accepts_irrelevant_collisions() {
    let src = at(CPU, 4);
    let dst = at(GPU, 4);
    let mut plan = graph(
        vec![
            desc(0, CPU, 4),
            desc(1, CPU, 4),
            desc(2, GPU, 6),
            desc(3, GPU, 7),
        ],
        &[0, 1, 2],
        vec![
            reserve(dst),
            copy(0, src, dst),
            reserve(at(GPU, 7)),
            add(0, 2, 3),
        ],
    );
    plan.validate().unwrap();
    assert_eq!(
        plan.check_contiguous_compute_region(3..4, GPU),
        Err(Error::AmbiguousInput {
            op_index: 3,
            tensor: TensorId(0)
        })
    );
    plan.ops[3] = add(2, 2, 3);
    assert!(plan.check_contiguous_compute_region(3..4, GPU).is_ok());
    plan.inputs.push(desc(2, GPU, 8));
    assert_eq!(
        plan.check_contiguous_compute_region(3..4, GPU),
        Err(Error::AmbiguousInput {
            op_index: 3,
            tensor: TensorId(2)
        })
    );
}

#[test]
fn generated_address_and_operand_assignments_match_direct_oracle() {
    let mut admitted = 0;
    let mut refused = 0;
    for lhs_buffer in 1..=2 {
        for rhs_buffer in 1..=2 {
            for temporary in 1..=4 {
                for output in 1..=4 {
                    let buffers = [lhs_buffer, rhs_buffer, temporary, output];
                    for first in 0..4 {
                        for second in 0..9 {
                            let [lhs_a, lhs_b, rhs_a, rhs_b] =
                                [first / 2, first % 2, second / 3, second % 3];
                            let (plan, region) = two_steps(buffers, [lhs_a, lhs_b], [rhs_a, rhs_b]);
                            plan.validate().unwrap();
                            let hazard = if lhs_buffer == rhs_buffer {
                                Some(Error::AmbiguousInput {
                                    op_index: region.start,
                                    tensor: TensorId(lhs_a),
                                })
                            } else if buffers[..2].contains(&temporary) {
                                Some(Error::OccupiedOutput {
                                    op_index: region.start,
                                    tensor: TensorId(2),
                                    residency: at(GPU, temporary),
                                })
                            } else if buffers[..3].contains(&output) {
                                Some(Error::OccupiedOutput {
                                    op_index: region.start + 1,
                                    tensor: TensorId(3),
                                    residency: at(GPU, output),
                                })
                            } else {
                                None
                            };
                            let actual = plan.check_contiguous_compute_region(region, GPU);
                            if let Some(error) = hazard {
                                refused += 1;
                                assert_eq!(actual, Err(error));
                            } else {
                                admitted += 1;
                                let mut external = Vec::new();
                                for id in [lhs_a, lhs_b, rhs_a, rhs_b] {
                                    let binding = (TensorId(id), at(GPU, buffers[id as usize]));
                                    if id < 2 && !external.contains(&binding) {
                                        external.push(binding);
                                    }
                                }
                                let actual = actual.unwrap();
                                assert_eq!(actual.required_inputs(), external.as_slice());
                                assert_eq!(
                                    actual.staged_outputs(),
                                    &[
                                        (TensorId(2), at(GPU, temporary)),
                                        (TensorId(3), at(GPU, output))
                                    ]
                                );
                            }
                        }
                    }
                }
            }
        }
    }
    assert_eq!((admitted, refused), (144, 2160));
}

#[test]
fn disjoint_regions_reclassify_a_previous_staged_value_as_external() {
    let (plan, region) = two_steps([1, 2, 3, 4], [0, 1], [2, 0]);
    let middle = region.start + 1;
    let roster = [(region.start..middle, GPU), (middle..region.end, GPU)];
    let report = plan.check_disjoint_compute_regions(&roster).unwrap();
    assert!(std::ptr::eq(report.graph(), &plan));
    assert!(std::ptr::eq(report.requests(), roster.as_slice()));

    let first = report.results()[0].as_ref().unwrap();
    assert_eq!(
        first.required_inputs(),
        &[(TensorId(0), at(GPU, 1)), (TensorId(1), at(GPU, 2))]
    );
    assert_eq!(first.staged_outputs(), &[(TensorId(2), at(GPU, 3))]);

    let second = report.results()[1].as_ref().unwrap();
    assert_eq!(
        second.required_inputs(),
        &[(TensorId(2), at(GPU, 3)), (TensorId(0), at(GPU, 1))]
    );
    assert_eq!(second.staged_outputs(), &[(TensorId(3), at(GPU, 4))]);
}

fn mixed_disjoint_graph(aliased_ingress: bool) -> ComputeGraph {
    let plan = graph(
        vec![
            desc(0, GPU, 1),
            desc(1, GPU, if aliased_ingress { 1 } else { 2 }),
            desc(2, GPU, 3),
            desc(3, GPU, 4),
            desc(4, GPU, 4),
            desc(5, GPU, 4),
            desc(6, CPU, 6),
            desc(7, GPU, 7),
        ],
        &[0, 1],
        vec![
            reserve(at(GPU, 3)),
            reserve(at(GPU, 4)),
            reserve(at(CPU, 4)),
            reserve(at(CPU, 6)),
            reserve(at(GPU, 7)),
            add(0, 1, 2), // alias refusal in the first requested range
            add(2, 2, 3), // still runs in the graph's canonical history
            copy(3, at(GPU, 4), at(CPU, 4)),
            add(2, 2, 4), // transfer left this source buffer occupied
            free(at(GPU, 4)),
            reserve(at(GPU, 4)),
            add(2, 2, 5), // a fresh ID can use the next allocation generation
            free(at(GPU, 4)),
            reserve(at(GPU, 4)),
            add(2, 2, 5), // the older binding of this ID is still remembered
            compute(
                CPU,
                Op::Neg {
                    input: TensorId(3),
                    output: TensorId(6),
                },
            ),
            add(2, 2, 7),
        ],
    );
    plan.validate().unwrap();
    plan
}

#[test]
fn disjoint_refusals_keep_the_original_history_for_later_ranges() {
    let plan = mixed_disjoint_graph(true);
    let roster = [
        (5..8, GPU),
        (8..9, GPU),
        (11..12, GPU),
        (14..15, GPU),
        (15..16, CPU),
    ];
    let report = plan.check_disjoint_compute_regions(&roster).unwrap();
    let [first, sticky, reused, rebound, after] = report.results() else {
        panic!("each request must have one outcome")
    };
    assert_eq!(
        *first,
        Err(Error::AmbiguousInput {
            op_index: 5,
            tensor: TensorId(0)
        })
    );
    assert_eq!(
        *sticky,
        Err(Error::OccupiedOutput {
            op_index: 8,
            tensor: TensorId(4),
            residency: at(GPU, 4)
        })
    );
    let reused = reused.as_ref().unwrap();
    assert_eq!(reused.required_inputs(), &[(TensorId(2), at(GPU, 3))]);
    assert_eq!(reused.staged_outputs(), &[(TensorId(5), at(GPU, 4))]);
    assert_eq!(
        *rebound,
        Err(Error::ReboundOutput {
            op_index: 14,
            tensor: TensorId(5)
        })
    );
    let after = after.as_ref().unwrap();
    assert_eq!(after.required_inputs(), &[(TensorId(3), at(CPU, 4))]);
    assert_eq!(after.staged_outputs(), &[(TensorId(6), at(CPU, 6))]);
}

#[test]
fn disjoint_roster_errors_precede_graph_validation_and_suffix_errors_reach_every_range() {
    let (mut plan, region) = two_steps([1, 2, 3, 4], [0, 1], [2, 0]);
    let roster = [
        (region.start..region.start + 1, GPU),
        (region.start + 1..region.end, GPU),
    ];
    assert!(plan
        .check_disjoint_compute_regions(&roster)
        .unwrap()
        .results()
        .iter()
        .all(Result::is_ok));

    let invalid_suffix = at(GPU, 9);
    plan.ops.push(free(invalid_suffix));
    assert!(plan
        .check_disjoint_compute_regions(&[])
        .unwrap()
        .results()
        .is_empty());
    assert!(matches!(
        plan.check_disjoint_compute_regions(&[(region.clone(), GPU), (0..1, GPU)]),
        Err(ShapeError::NotMonotoneDisjoint { range_index: 1 })
    ));
    assert!(matches!(
        plan.check_disjoint_compute_regions(&[(region.clone(), GPU), (region.clone(), GPU)]),
        Err(ShapeError::NotMonotoneDisjoint { range_index: 1 })
    ));
    let reversed = Range { start: 5, end: 2 };
    for invalid in [0..0, reversed, 1..usize::MAX] {
        assert!(matches!(
            plan.check_disjoint_compute_regions(&[(region.clone(), GPU), (invalid, GPU)]),
            Err(ShapeError::InvalidRange { range_index: 1 })
        ));
    }

    let expected = Err(Error::InvalidGraph(ComputeIrError::FreeUnallocated {
        op_index: u32::try_from(region.end).unwrap(),
        residency: invalid_suffix,
    }));
    let report = plan.check_disjoint_compute_regions(&roster).unwrap();
    assert_eq!(report.results(), &[expected.clone(), expected]);
}

#[test]
fn exhaustive_disjoint_breakpoints_match_the_single_region_contract() {
    // Vary both ranges and both executor requests on schedules containing
    // ambiguity, transfers, reusable allocation generations and rebindings.
    for aliased_ingress in [false, true] {
        let plan = mixed_disjoint_graph(aliased_ingress);
        let end = plan.ops.len();
        for a in 0..end {
            for b in a + 1..end {
                for c in b..end {
                    for d in c + 1..=end {
                        for (first, second) in [(CPU, CPU), (CPU, GPU), (GPU, CPU), (GPU, GPU)] {
                            let roster = [(a..b, first), (c..d, second)];
                            let report = plan.check_disjoint_compute_regions(&roster).unwrap();
                            let expected = roster.each_ref().map(|(range, executor)| {
                                plan.check_contiguous_compute_region(range.clone(), *executor)
                            });
                            assert_eq!(report.results(), expected, "{roster:?}");
                        }
                    }
                }
            }
        }
    }
}

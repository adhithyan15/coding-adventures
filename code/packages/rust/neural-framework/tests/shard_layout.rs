use neural_framework::shard_layout::{BalancedShards, ShardIntersection};
use std::iter::FusedIterator;
use std::num::NonZeroU32;
use std::ops::Range;

fn layout(length: u64, count: u32) -> BalancedShards {
    BalancedShards::new(length, NonZeroU32::new(count).unwrap())
}

/// Accumulate the remainder one shard at a time. This small reference has no
/// widened product, inverse owner formula, or streaming boundary advance.
fn reference_intervals(length: u64, count: u32) -> Vec<Range<u64>> {
    let count = u64::from(count);
    let base = length / count;
    let remainder = length % count;
    let mut carry = 0;
    let mut start = 0;
    (0..count)
        .map(|_| {
            carry += remainder;
            let end = start + base + carry / count;
            carry %= count;
            let interval = start..end;
            start = end;
            interval
        })
        .collect()
}

fn reference_intersections(
    source: &[Range<u64>],
    destination: &[Range<u64>],
) -> Vec<ShardIntersection> {
    let mut expected = Vec::new();
    for (source_rank, left) in source.iter().enumerate() {
        for (destination_rank, right) in destination.iter().enumerate() {
            let start = left.start.max(right.start);
            let end = left.end.min(right.end);
            if start < end {
                expected.push(ShardIntersection {
                    source_rank: source_rank as u32,
                    destination_rank: destination_rank as u32,
                    global: start..end,
                    source_offset: start - left.start,
                    destination_offset: start - right.start,
                });
            }
        }
    }
    expected
}

fn take_fused(mut stream: impl FusedIterator<Item = ShardIntersection>) -> Vec<ShardIntersection> {
    let spans = stream.by_ref().collect();
    assert_eq!(stream.next(), None);
    assert_eq!(stream.next(), None);
    spans
}

#[test]
fn exhaustive_tiny_layouts_match_cartesian_reference() {
    for length in 0..=20 {
        for source_count in 1..=12 {
            let source = layout(length, source_count);
            let expected_source = reference_intervals(length, source_count);
            for (rank, span) in expected_source.iter().enumerate() {
                assert_eq!(source.interval(rank as u32).as_ref(), Some(span));
            }
            assert_eq!(source.interval(source_count), None);
            for destination_count in 1..=12 {
                let destination = layout(length, destination_count);
                let expected_destination = reference_intervals(length, destination_count);
                let expected = reference_intersections(&expected_source, &expected_destination);
                let spans = take_fused(source.intersections(destination).unwrap());
                assert_eq!(spans, expected);
                assert_eq!(
                    spans
                        .iter()
                        .map(|span| span.global.end - span.global.start)
                        .sum::<u64>(),
                    length
                );
                assert!(spans.len() < source_count as usize + destination_count as usize);
            }
        }
    }
}

#[test]
fn trillions_and_maximum_u64_length_match_the_remainder_reference() {
    for length in [1_000_000_000_039, u64::MAX - 1, u64::MAX] {
        for (source_count, destination_count) in [(1, 1), (16, 32), (23, 7), (2, 3)] {
            let source = layout(length, source_count);
            let destination = layout(length, destination_count);
            let source_reference = reference_intervals(length, source_count);
            let destination_reference = reference_intervals(length, destination_count);
            assert_eq!(
                take_fused(source.intersections(destination).unwrap()),
                reference_intersections(&source_reference, &destination_reference),
            );
            assert_eq!(layout(length, 1).interval(0), Some(0..length));
        }
    }

    // u64::MAX == (2^32 - 1) * (2^32 + 1).
    let largest = layout(u64::MAX, u32::MAX);
    let width = u64::from(u32::MAX) + 2;
    assert_eq!(largest.interval(0), Some(0..width));
    assert_eq!(
        largest.interval(u32::MAX - 1),
        Some(u64::MAX - width..u64::MAX)
    );
    assert_eq!(largest.interval(u32::MAX), None);

    let shorter = layout(u64::MAX - 1, u32::MAX);
    assert_eq!(shorter.interval(0), Some(0..width - 1));
    assert_eq!(
        shorter.interval(u32::MAX - 1),
        Some(u64::MAX - width - 1..u64::MAX - 1)
    );
}

#[test]
fn maximum_sparse_layout_skips_billions_of_empty_ranks() {
    let source = layout(2, u32::MAX);
    let destination = layout(2, u32::MAX - 1);
    assert_eq!(source.interval(0), Some(0..0));
    assert_eq!(destination.interval(0), Some(0..0));
    let expected = [
        ShardIntersection {
            source_rank: 2_147_483_647,
            destination_rank: 2_147_483_646,
            global: 0..1,
            source_offset: 0,
            destination_offset: 0,
        },
        ShardIntersection {
            source_rank: 4_294_967_294,
            destination_rank: 4_294_967_293,
            global: 1..2,
            source_offset: 0,
            destination_offset: 0,
        },
    ];
    assert_eq!(
        take_fused(source.intersections(destination).unwrap()),
        expected
    );
}

#[test]
fn zero_length_and_mismatched_extents_have_distinct_results() {
    let empty = layout(0, u32::MAX);
    assert_eq!(empty.interval(u32::MAX - 1), Some(0..0));
    assert!(take_fused(empty.intersections(layout(0, 1)).unwrap()).is_empty());
    assert!(empty.intersections(layout(1, 1)).is_none());
    assert!(layout(u64::MAX, 1)
        .intersections(layout(u64::MAX - 1, 1))
        .is_none());
}

//! # Sort-based uniqueness, without hashing and without recursion
//!
//! Spec section 3, step 7: duplicate names are found by **sorting**, not by a
//! hash table.
//!
//! * A hash table needs a hash function. A keyed one needs a random key (so
//!   the reader would not be deterministic); an unkeyed one can be flooded by
//!   an attacker who picks colliding names (CWE-407). Sorting has neither
//!   problem: its worst case is the same as its average case.
//! * The standard library's sorts are recursive internally (a bounded
//!   `O(log n)` depth, but recursion all the same). The crate promises "no
//!   recursion anywhere", so the sort here is a **bottom-up merge sort**: two
//!   nested loops and one scratch buffer, `O(n log n)` time, `O(n)` extra
//!   space, constant stack, and stable.
//!
//! Stability is the property the "smallest later line" rule leans on. We sort
//! *indices* `0..n` (index order is line order). A stable sort keeps equal
//! keys in index order, so after sorting, every group of equal keys is a run
//! of indices in increasing order. In each group every element except the
//! first is a "later occurrence". The error the spec asks for is the later
//! occurrence with the smallest index across all groups, which is the one a
//! plain top-to-bottom reader would have hit first.

use std::cmp::Ordering;

/// Sort `idx` (a permutation of indices) by `cmp`, stably, with no recursion.
///
/// Loop audit: the outer loop doubles `width` (at most 32 rounds), the middle
/// loop walks the array once per round, and the inner loop copies each
/// element once per round: `O(n log n)` comparisons in total.
fn merge_sort_indices<F>(idx: &mut [u32], mut cmp: F)
where
    F: FnMut(u32, u32) -> Ordering,
{
    let n = idx.len();
    if n < 2 {
        return;
    }
    let mut scratch: Vec<u32> = vec![0; n];
    let mut width = 1usize;
    // `from` holds the current runs of length `width`; each round merges
    // pairs of runs into `to`, then the roles swap.
    let mut in_scratch = false;
    while width < n {
        {
            let (from, to): (&[u32], &mut [u32]) = if in_scratch {
                (&scratch, &mut *idx)
            } else {
                (&*idx, &mut scratch)
            };
            let mut start = 0usize;
            while start < n {
                let mid = (start + width).min(n);
                let end = (start + 2 * width).min(n);
                let (mut i, mut j, mut k) = (start, mid, start);
                while i < mid && j < end {
                    // The right element is taken only when it is strictly
                    // smaller. On a tie the left one goes first, which is
                    // what makes the sort stable.
                    if cmp(from[j], from[i]) == Ordering::Less {
                        to[k] = from[j];
                        j += 1;
                    } else {
                        to[k] = from[i];
                        i += 1;
                    }
                    k += 1;
                }
                while i < mid {
                    to[k] = from[i];
                    i += 1;
                    k += 1;
                }
                while j < end {
                    to[k] = from[j];
                    j += 1;
                    k += 1;
                }
                start = end;
            }
        }
        in_scratch = !in_scratch;
        width *= 2;
    }
    if in_scratch {
        idx.copy_from_slice(&scratch);
    }
}

/// The permutation that sorts `n` items by `cmp`: `result[r]` is the index of
/// the item with rank `r`. Stable (equal items keep index order), no
/// recursion, `O(n log n)` comparisons, `O(n)` space. `n` must fit `u32`;
/// callers bound it by a limit (see [`first_duplicate`]).
///
/// The `hnl` conversions use it to rank flops and cells by flattened
/// instance name (spec 5.1 steps 4 and 5), so that those orders cost one
/// `O(n log n)` sort and no recursion either.
pub(crate) fn sorted_indices<F>(n: usize, mut cmp: F) -> Vec<u32>
where
    F: FnMut(u32, u32) -> Ordering,
{
    // Callers bound `n` by the limits (at most 5,242,880 symbols), far
    // below `u32::MAX`; the saturating cast documents that it never wraps.
    let n32 = u32::try_from(n).unwrap_or(u32::MAX);
    let mut idx: Vec<u32> = (0..n32).collect();
    merge_sort_indices(&mut idx, &mut cmp);
    idx
}

/// Among `n` items whose order is given by `cmp`, find the "later
/// occurrence with the smallest index" of any duplicated key: the smallest
/// `b` such that some `a < b` has `cmp(a, b) == Equal`.
///
/// Returns `None` when all keys are distinct. `n` must fit `u32`.
pub(crate) fn first_duplicate<F>(n: usize, mut cmp: F) -> Option<usize>
where
    F: FnMut(u32, u32) -> Ordering,
{
    let idx = sorted_indices(n, &mut cmp);
    let mut best: Option<u32> = None;
    for w in idx.windows(2) {
        if cmp(w[0], w[1]) == Ordering::Equal {
            // Stable sort: w[1] > w[0] and it is a later occurrence.
            best = Some(best.map_or(w[1], |b| b.min(w[1])));
        }
    }
    best.map(|b| b as usize)
}

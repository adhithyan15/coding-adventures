//! Fault injection: what happens when a collection cannot get working memory.
//!
//! Every test uses [`FlatHeap::set_reservation_budget`] on its own heap, so
//! "the allocator said no" happens at an exact, repeatable point. The sweep
//! `for budget in 0..` fails the first reservation, then the second, and so on
//! until the collection has all it asks for, which visits **every** failure
//! point of every entry point without naming any of them.

use super::*;

/// A node is `[next, id]`; `next` is a declared reference field.
const NODE: usize = 16;

struct Graph {
    heap: FlatHeap,
    /// The one root slot. Boxed so its address is stable.
    root: Box<usize>,
    kind: u16,
}

fn node(heap: &mut FlatHeap, kind: u16, id: usize) -> usize {
    let n = heap.alloc(NODE, kind) as usize;
    assert_ne!(n, 0);
    // SAFETY: `n` is a live 16-byte block.
    unsafe { *((n + 8) as *mut usize) = id };
    n
}

/// `root → old(1) → young(2) → young(3)`, plus three unreachable young nodes.
/// The old → young edge is recorded by the write barrier.
fn graph(tenure: u8) -> Graph {
    let mut heap = FlatHeap::new();
    heap.set_tenure_age(tenure);
    let kind = heap.register_kind(&[0]);
    let old = node(&mut heap, kind, 1);
    for _ in 0..tenure {
        heap.collect(&[old]).unwrap();
    }
    assert_eq!(heap.object_count_by_generation(), (0, 1));
    let third = node(&mut heap, kind, 3);
    let second = node(&mut heap, kind, 2);
    // SAFETY: all three are live nodes.
    unsafe {
        *(second as *mut usize) = third;
        *(old as *mut usize) = second;
        heap.write_barrier(old, second);
    }
    for _ in 0..3 {
        node(&mut heap, kind, 99);
    }
    Graph { heap, root: Box::new(old), kind }
}

impl Graph {
    fn slots(&self) -> [usize; 1] {
        [&*self.root as *const usize as usize]
    }

    fn region(&self) -> [(*const u8, usize); 1] {
        [(&*self.root as *const usize as *const u8, 8)]
    }

    /// The ids reachable from the root, checking that every link names the base
    /// of a live node of the right kind (a freed or half-moved one would not).
    fn chain(&self) -> Vec<usize> {
        let mut ids = Vec::new();
        let mut at = *self.root;
        while at != 0 {
            assert_eq!(self.heap.kind_of(at), self.kind, "link names a dead block");
            assert_eq!(self.heap.payload_size_at_base(at), Some(NODE));
            // SAFETY: just shown to be the base of a live node.
            unsafe {
                ids.push(*((at + 8) as *const usize));
                at = *(at as *const usize);
            }
        }
        ids
    }

    /// Everything a failed collection must not have changed.
    fn snapshot(&self) -> (usize, usize, u64, usize, usize, usize, Vec<usize>) {
        let (young, old) = self.heap.object_count_by_generation();
        (
            *self.root,
            self.heap.live_bytes(),
            self.heap.collection_count(),
            young,
            old,
            self.heap.remembered_len(),
            self.chain(),
        )
    }
}

type Collect = fn(&mut Graph) -> Result<usize, GcError>;

/// Every stop-the-world entry point, with the roots it takes from the graph.
fn entries() -> Vec<(&'static str, bool, Collect)> {
    // SAFETY (all of them): the root slot lives as long as the graph.
    vec![
        ("collect", false, |g| Ok(g.heap.collect(&[*g.root])?.freed)),
        ("collect_region", false, |g| unsafe {
            let r = g.region();
            Ok(g.heap.collect_region(r[0].0, r[0].1)?.freed)
        }),
        ("collect_precise", false, |g| unsafe {
            let s = g.slots();
            Ok(g.heap.collect_precise(&s)?.freed)
        }),
        ("collect_mixed", false, |g| unsafe {
            let (s, r) = (g.slots(), g.region());
            Ok(g.heap.collect_mixed(&s, &r)?.freed)
        }),
        ("collect_minor", true, |g| Ok(g.heap.collect_minor(&[*g.root])?.freed)),
        ("collect_minor_region", true, |g| unsafe {
            let r = g.region();
            Ok(g.heap.collect_minor_region(r[0].0, r[0].1)?.freed)
        }),
        ("collect_minor_mixed", true, |g| unsafe {
            let s = g.slots();
            Ok(g.heap.collect_minor_mixed(&s, &[])?.freed)
        }),
        ("collect_compacting", false, |g| unsafe {
            let s = g.slots();
            Ok(g.heap.collect_compacting(&s, &[])?.freed)
        }),
        ("collect_minor_compacting", true, |g| unsafe {
            let s = g.slots();
            Ok(g.heap.collect_minor_compacting(&s, &[])?.freed)
        }),
    ]
}

#[test]
fn every_failure_point_of_every_collection_leaves_the_heap_usable() {
    for tenure in [1u8, 3] {
        for (name, _, collect) in entries() {
            let mut failures = 0;
            for budget in 0.. {
                let mut g = graph(tenure);
                let before = g.snapshot();
                g.heap.set_reservation_budget(Some(budget));
                match collect(&mut g) {
                    Err(error) => {
                        failures += 1;
                        assert_eq!(g.snapshot(), before, "{name}/{budget}: {error}");
                        // The same heap, with memory back, collects normally.
                        g.heap.set_reservation_budget(None);
                        assert_eq!(collect(&mut g), Ok(3), "{name}/{budget}: retry");
                        assert_eq!(g.chain(), [1, 2, 3], "{name}/{budget}: retry");
                        // And the one after that sees no stale marks.
                        assert_eq!(collect(&mut g), Ok(0), "{name}/{budget}: again");
                        assert_eq!(g.chain(), [1, 2, 3]);
                    }
                    Ok(freed) => {
                        assert_eq!(freed, 3, "{name}: enough budget behaves normally");
                        assert_eq!(g.chain(), [1, 2, 3], "{name}");
                        break;
                    }
                }
            }
            assert!(failures > 0, "{name}: the seam never refused anything");
        }
    }
}

/// Which structures each kind of collection reserves, in order. This pins the
/// failure points, so a new allocation that skips the seam has to be explained.
#[test]
fn each_entry_point_reports_the_structure_it_could_not_grow() {
    fn errors(tenure: u8, collect: Collect) -> Vec<(GcPhase, i64)> {
        let mut seen = Vec::new();
        for budget in 0.. {
            let mut g = graph(tenure);
            g.heap.set_reservation_budget(Some(budget));
            match collect(&mut g) {
                Err(e) => seen.push((e.phase(), e.code())),
                Ok(_) => break,
            }
        }
        seen
    }
    let (p, list) = (GcPhase::FullCollection, entries());
    let by_name = |n: &str| list.iter().find(|e| e.0 == n).unwrap().2;
    // Codes: 1 worklist, 2 remembered, 4 promotion, 5 forwarding, 7 arena, 8 arena list.
    assert_eq!(errors(1, by_name("collect")), [(p, 1)]);
    assert_eq!(errors(3, by_name("collect")), [(p, 1), (p, 2)]);
    let m = GcPhase::MinorCollection;
    assert_eq!(errors(1, by_name("collect_minor")), [(m, 1), (m, 4)]);
    assert_eq!(errors(3, by_name("collect_minor")), [(m, 1), (m, 4), (m, 2)]);
    let c = GcPhase::Compaction;
    assert_eq!(
        errors(1, by_name("collect_compacting")),
        [(c, 1), (c, 1), (c, 5), (c, 8), (c, 7)]
    );
}

#[test]
fn a_failed_incremental_start_or_finish_can_be_retried() {
    for tenure in [1u8, 3] {
        let mut g = graph(tenure);
        let before = g.snapshot();
        let slots = g.slots();
        g.heap.set_reservation_budget(Some(0));
        // SAFETY: the root slot lives as long as the graph.
        unsafe {
            let error = g.heap.incremental_start(&slots, &[]).unwrap_err();
            assert_eq!((error.phase(), error.code()), (GcPhase::IncrementalStart, 1));
            assert!(!g.heap.incremental_in_progress());
            assert_eq!(g.snapshot(), before);

            g.heap.set_reservation_budget(None);
            g.heap.incremental_start(&slots, &[]).unwrap();
            while !g.heap.incremental_step(1) {}
            if tenure > 1 {
                g.heap.set_reservation_budget(Some(0));
                let error = g.heap.incremental_finish().unwrap_err();
                assert_eq!((error.phase(), error.code()), (GcPhase::IncrementalFinish, 2));
                assert!(g.heap.incremental_in_progress(), "the cycle is still there to retry");
                assert_eq!(g.heap.object_count(), 6, "nothing was swept");
                g.heap.set_reservation_budget(None);
            }
            assert_eq!(g.heap.incremental_finish().unwrap().freed, 3);
        }
        assert_eq!(g.chain(), [1, 2, 3]);
    }
}

#[test]
fn an_allocation_that_cannot_be_queued_during_a_mark_fails_to_null() {
    let mut g = graph(1);
    let slots = g.slots();
    // SAFETY: the root slot lives as long as the graph.
    unsafe {
        g.heap.incremental_start(&slots, &[]).unwrap();
        g.heap.set_reservation_budget(Some(0));
        let count = g.heap.object_count();
        assert!(g.heap.alloc(NODE, g.kind).is_null());
        assert_eq!(g.heap.object_count(), count, "no half-born object");
        g.heap.set_reservation_budget(None);
        assert!(!g.heap.alloc(NODE, g.kind).is_null());
        while !g.heap.incremental_step(1) {}
        g.heap.incremental_finish().unwrap();
    }
    assert_eq!(g.chain(), [1, 2, 3]);
}

/// `old → young` where the barrier could not record `old`.
fn old_with_unrecorded_child(call_barrier: bool) -> (Graph, usize) {
    let mut heap = FlatHeap::new();
    let kind = heap.register_kind(&[0]);
    let old = node(&mut heap, kind, 1);
    heap.collect(&[old]).unwrap();
    let young = node(&mut heap, kind, 2);
    heap.set_reservation_budget(Some(0));
    // SAFETY: both are live nodes.
    unsafe {
        *(old as *mut usize) = young;
        if call_barrier {
            heap.write_barrier(old, young);
        }
    }
    heap.set_reservation_budget(None);
    (Graph { heap, root: Box::new(old), kind }, young)
}

#[test]
fn a_write_barrier_that_cannot_grow_the_set_still_keeps_the_child() {
    for compacting in [false, true] {
        let (mut g, _) = old_with_unrecorded_child(true);
        assert!(g.heap.remembered_overflowed());
        assert_eq!(g.heap.remembered_len(), 0);
        g.heap.set_auto_minor(true);
        assert!(!g.heap.should_collect_minor(), "a full collection is preferred");
        let slots = g.slots();
        // SAFETY: the root slot lives as long as the graph.
        let freed = unsafe {
            if compacting {
                g.heap.collect_minor_compacting(&slots, &[]).unwrap().freed
            } else {
                g.heap.collect_minor(&[*g.root]).unwrap().freed
            }
        };
        assert_eq!(freed, 0);
        assert_eq!(g.chain(), [1, 2]);
        g.heap.collect(&[*g.root]).unwrap();
        assert!(!g.heap.remembered_overflowed(), "a full collection rebuilds the set");
    }
}

/// The negative control for the test above: with **no** record of the edge at
/// all, a minor cycle really does free the child. So it is the overflow flag,
/// not some other path, that keeps it alive.
#[test]
fn without_the_overflow_flag_the_same_child_would_be_freed() {
    let (mut g, young) = old_with_unrecorded_child(false);
    assert!(!g.heap.remembered_overflowed());
    assert_eq!(g.heap.collect_minor(&[*g.root]).unwrap().freed, 1);
    assert_eq!(g.heap.payload_size_at_base(young), None);
}

#[test]
fn abandoning_a_half_done_sweep_leaves_no_dangling_remembered_entry() {
    let mut heap = FlatHeap::new();
    heap.set_tenure_age(2);
    let kind = heap.register_kind(&[0]);
    // An old object with a young child, then dropped: it is in the remembered
    // set, and the stepped sweep below frees it.
    let doomed = node(&mut heap, kind, 1);
    heap.collect(&[doomed]).unwrap();
    heap.collect(&[doomed]).unwrap();
    let child = node(&mut heap, kind, 2);
    // SAFETY: both are live nodes.
    unsafe {
        *(doomed as *mut usize) = child;
        heap.write_barrier(doomed, child);
        assert_eq!(heap.remembered_len(), 1);
        heap.incremental_start(&[], &[]).unwrap();
        heap.incremental_sweep_step(100);
        heap.incremental_abandon();
    }
    assert_eq!(heap.remembered_len(), 0);
    assert!(heap.remembered_overflowed());
    assert_eq!(heap.live_bytes(), 0);
    assert_eq!(heap.collect_minor(&[]).unwrap().freed, 0);
}

/// Once the sweep has begun the mark is over, so the barrier must not shade:
/// re-marking a survivor the sweep has already passed would leave a mark bit
/// that makes the next collection treat it as scanned.
#[test]
fn a_store_during_a_sweep_does_not_re_mark_a_swept_survivor() {
    let mut heap = FlatHeap::new();
    let kind = heap.register_kind(&[0]);
    let parent = node(&mut heap, kind, 1);
    // Allocated last, so it is at the head of the list and swept first.
    let survivor = node(&mut heap, kind, 2);
    let roots = [parent, survivor];
    let slots = [
        &roots[0] as *const usize as usize,
        &roots[1] as *const usize as usize,
    ];
    // SAFETY: the slots name live nodes held in `roots`.
    unsafe {
        heap.incremental_start(&slots, &[]).unwrap();
        while !heap.incremental_step(1) {}
        assert!(!heap.incremental_sweep_step(1), "`parent` is still to be swept");
        *(parent as *mut usize) = survivor;
        heap.write_barrier(parent, survivor);
        assert_eq!(heap.incremental_grey_count(), 0, "nothing is shaded during a sweep");
        heap.incremental_finish().unwrap();
    }
    assert_eq!(heap.incremental_grey_count(), 0);
    let child = node(&mut heap, kind, 3);
    // SAFETY: both are live nodes.
    unsafe { *(survivor as *mut usize) = child };
    assert_eq!(heap.collect(&[survivor]).unwrap().freed, 1, "only `parent`");
    assert_eq!(heap.payload_size_at_base(child), Some(NODE), "child traced through survivor");
}

/// A partial sweep can promote a survivor whose child is still young. Abandoning
/// the cycle drops the remembered set, so the overflow flag is all that lets the
/// next minor collection find that old-to-young edge.
#[test]
fn abandoning_a_sweep_keeps_the_young_child_of_a_promoted_survivor() {
    let mut heap = FlatHeap::new();
    heap.set_tenure_age(1);
    let kind = heap.register_kind(&[0]);
    let child = node(&mut heap, kind, 2);
    // Allocated after `child`, so the first sweep step visits only `parent`.
    let parent = node(&mut heap, kind, 1);
    // SAFETY: both are live nodes; both are young, so no barrier entry is due.
    unsafe {
        *(parent as *mut usize) = child;
        heap.write_barrier(parent, child);
    }
    let root = [parent];
    let slot = [&root[0] as *const usize as usize];
    // SAFETY: the slot names a live node held in `root`.
    unsafe {
        heap.incremental_start(&slot, &[]).unwrap();
        while !heap.incremental_step(1) {}
        assert!(!heap.incremental_sweep_step(1));
    }
    heap.incremental_abandon();
    assert_eq!(heap.object_count_by_generation(), (1, 1), "only `parent` was promoted");
    assert_eq!(heap.collect_minor(&[]).unwrap().freed, 0);
    assert_eq!(heap.kind_of(child), kind);
    assert_eq!(heap.payload_size_at_base(child), Some(NODE), "child of the old parent");
}

/// An object born while a stepped sweep is running keeps its birth mark unless
/// the finish clears it, and the next collection would then not trace it.
#[test]
fn an_object_born_during_a_sweep_is_traced_by_the_next_collection() {
    let mut heap = FlatHeap::new();
    let kind = heap.register_kind(&[0]);
    let keep = node(&mut heap, kind, 1);
    let slot = [&keep as *const usize as usize];
    // SAFETY: `slot` names `keep`, which outlives the cycle.
    let newborn = unsafe {
        heap.incremental_start(&slot, &[]).unwrap();
        while !heap.incremental_step(1) {}
        heap.incremental_sweep_step(1); // `keep` is swept; the cursor is past the head
        let newborn = node(&mut heap, kind, 2);
        heap.incremental_finish().unwrap();
        newborn
    };
    let child = node(&mut heap, kind, 3);
    // SAFETY: both are live nodes.
    unsafe { *(newborn as *mut usize) = child };
    assert_eq!(heap.collect(&[newborn]).unwrap().freed, 1, "only `keep`");
    assert_eq!(heap.payload_size_at_base(child), Some(NODE), "child traced through newborn");
}

#[test]
fn mobility_classification_reports_exhaustion_and_recovers() {
    let mut g = graph(1);
    let slots = g.slots();
    let mut codes = Vec::new();
    for budget in 0.. {
        g.heap.set_reservation_budget(Some(budget));
        // SAFETY: the root slot lives as long as the graph.
        match unsafe { g.heap.classify_mobility(&slots, &[]) } {
            Err(e) => codes.push(e.code()),
            Ok(movable) => {
                assert_eq!(movable.len(), 3);
                break;
            }
        }
    }
    assert_eq!(codes, [1, 1, 6]);
}

#[test]
fn root_reservations_go_through_the_same_seam() {
    let mut heap = FlatHeap::new();
    let mut roots: Vec<usize> = Vec::new();
    heap.set_reservation_budget(Some(0));
    assert_eq!(
        heap.reserve_roots(&mut roots, 4),
        Err(GcError::Roots { phase: GcPhase::RootGathering, entries: 4 })
    );
    assert_eq!(heap.reserve_roots(&mut roots, 0), Ok(()), "asking for nothing succeeds");
    // An empty heap asks for nothing, so even a zero budget collects it.
    assert!(heap.collect(&[]).is_ok());
    heap.set_reservation_budget(None);
    assert_eq!(heap.reserve_roots(&mut roots, 4), Ok(()));
    assert!(roots.capacity() >= 4);
}

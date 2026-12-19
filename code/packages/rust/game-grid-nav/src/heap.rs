//! Pre-allocated search workspace (`NavScratch`) and indexed binary min-heap.
//!
//! Uses a generation-stamped `seen_gen` / `closed_gen` pair so repeated
//! searches over a `NavGrid` perform **zero heap allocations** on the hot path,
//! and safely reset stamps in-place when `current_gen` wraps at `u32::MAX`.

use core::cmp::Ordering;

use crate::{validate_grid_dims, NavError, MAX_GRID_CELLS};

/// Sentinel value in `parent` indicating a root node (start or goal).
pub(crate) const NONE_PARENT: u32 = u32::MAX;

/// Priority-queue node ordered strictly by `(f_score, h_score, g_score, y, x)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct HeapNode {
    pub f_score: u64,
    pub h_score: u64,
    pub g_score: u64,
    pub y: u16,
    pub x: u16,
    pub idx: u32,
}

impl Ord for HeapNode {
    #[inline]
    fn cmp(&self, other: &Self) -> Ordering {
        self.f_score
            .cmp(&other.f_score)
            .then_with(|| self.h_score.cmp(&other.h_score))
            .then_with(|| self.g_score.cmp(&other.g_score))
            .then_with(|| self.y.cmp(&other.y))
            .then_with(|| self.x.cmp(&other.x))
    }
}

impl PartialOrd for HeapNode {
    #[inline]
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Pre-allocated reusable workspace for zero-allocation grid pathfinding and
/// multi-goal distance field computation.
///
/// Allocate once via [`NavScratch::for_grid`] or [`NavScratch::new`] and pass
/// `&mut scratch` across repeated [`NavGrid::find_path_into`](crate::NavGrid::find_path_into)
/// and [`NavGrid::compute_distance_field_into`](crate::NavGrid::compute_distance_field_into)
/// queries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NavScratch {
    pub(crate) capacity: usize,
    pub(crate) current_gen: u32,
    pub(crate) seen_gen: Vec<u32>,
    pub(crate) closed_gen: Vec<u32>,
    pub(crate) g_score: Vec<u64>,
    pub(crate) parent: Vec<u32>,
    pub(crate) heap_pos: Vec<u32>,
    pub(crate) heap: Vec<HeapNode>,
    pub(crate) bfs_queue: Vec<u32>,
}

impl NavScratch {
    /// Allocate a reusable workspace sized for up to `max_cells` grid cells.
    ///
    /// Rejects `0` or `> MAX_GRID_CELLS` (`65_536`) with
    /// [`NavError::InvalidDimensions`] (`CWE-400`).
    pub fn new(max_cells: usize) -> Result<Self, NavError> {
        Self::with_initial_generation(max_cells, 0)
    }

    /// Allocate a reusable workspace sized for a `width x height` grid.
    ///
    /// Enforces `1..=MAX_GRID_DIM` and `width * height <= MAX_GRID_CELLS`.
    pub fn for_grid(width: u16, height: u16) -> Result<Self, NavError> {
        let _ = validate_grid_dims(width, height)?;
        let cells = usize::from(width) * usize::from(height);
        Self::with_initial_generation(cells, 0)
    }

    /// Allocate a reusable workspace starting at a caller-selected generation
    /// counter (for deterministic replay/wrap testing).
    ///
    /// All `seen_gen` / `closed_gen` arrays start zeroed; if `initial_gen` is
    /// `u32::MAX`, the very first search wraps cleanly in-place to `1` without
    /// allocating.
    pub fn with_initial_generation(max_cells: usize, initial_gen: u32) -> Result<Self, NavError> {
        if max_cells == 0 || max_cells > MAX_GRID_CELLS {
            return Err(NavError::InvalidDimensions);
        }
        Ok(Self {
            capacity: max_cells,
            current_gen: initial_gen,
            seen_gen: vec![0; max_cells],
            closed_gen: vec![0; max_cells],
            g_score: vec![0; max_cells],
            parent: vec![NONE_PARENT; max_cells],
            heap_pos: vec![0; max_cells],
            heap: Vec::with_capacity(max_cells),
            bfs_queue: Vec::with_capacity(max_cells),
        })
    }

    /// Maximum number of grid cells this workspace can serve.
    #[inline]
    pub const fn capacity(&self) -> usize {
        self.capacity
    }

    /// Current generation stamp (increments by `1` per search, wrapping cleanly
    /// at `u32::MAX` back to `1` after an in-place zero clear).
    #[inline]
    pub const fn generation(&self) -> u32 {
        self.current_gen
    }

    /// Advance the generation stamp for a fresh search using zero heap
    /// allocations. When `current_gen == u32::MAX`, clears `seen_gen` and
    /// `closed_gen` in place and resets `current_gen` to `1` so stale visits
    /// can never alias.
    pub(crate) fn begin_search(&mut self) -> u32 {
        if self.current_gen == u32::MAX {
            self.seen_gen.fill(0);
            self.closed_gen.fill(0);
            self.current_gen = 1;
        } else {
            self.current_gen += 1;
        }
        self.heap.clear();
        self.bfs_queue.clear();
        self.current_gen
    }

    #[inline]
    pub(crate) fn is_seen(&self, idx: usize, gen: u32) -> bool {
        self.seen_gen[idx] == gen
    }

    #[inline]
    pub(crate) fn is_closed(&self, idx: usize, gen: u32) -> bool {
        self.closed_gen[idx] == gen
    }

    #[inline]
    pub(crate) fn mark_closed(&mut self, idx: usize, gen: u32) {
        self.closed_gen[idx] = gen;
    }

    /// Insert an unseen node into the indexed binary min-heap.
    pub(crate) fn heap_insert(&mut self, node: HeapNode, gen: u32) -> Result<(), NavError> {
        let idx = node.idx as usize;
        let pos = self.heap.len();
        if pos >= self.heap.capacity() {
            return Err(NavError::ScratchTooSmall);
        }
        self.seen_gen[idx] = gen;
        self.g_score[idx] = node.g_score;
        self.heap.push(node);
        self.heap_pos[idx] = pos as u32;
        self.sift_up(pos);
        Ok(())
    }

    /// Decrease the key of an already-open node in the indexed binary min-heap.
    #[inline]
    pub(crate) fn heap_decrease_key(&mut self, node: HeapNode) {
        let idx = node.idx as usize;
        let pos = self.heap_pos[idx] as usize;
        self.g_score[idx] = node.g_score;
        if pos < self.heap.len() {
            self.heap[pos] = node;
            self.sift_up(pos);
        }
    }

    /// Pop the minimum node `(f_score, h_score, g_score, y, x)` from the heap.
    #[inline]
    pub(crate) fn heap_pop(&mut self) -> Option<HeapNode> {
        if self.heap.is_empty() {
            return None;
        }
        let top = self.heap[0];
        let last_idx = self.heap.len() - 1;
        if last_idx > 0 {
            let moved = self.heap[last_idx];
            self.heap[0] = moved;
            self.heap_pos[moved.idx as usize] = 0;
            self.heap.pop();
            self.sift_down(0);
        } else {
            self.heap.pop();
        }
        Some(top)
    }

    /// Push a cell index into the BFS queue without exceeding pre-allocated capacity.
    #[inline]
    pub(crate) fn bfs_push(&mut self, idx: u32) -> Result<(), NavError> {
        if self.bfs_queue.len() >= self.bfs_queue.capacity() {
            return Err(NavError::ScratchTooSmall);
        }
        self.bfs_queue.push(idx);
        Ok(())
    }

    #[inline]
    fn swap_heap(&mut self, a: usize, b: usize) {
        let idx_a = self.heap[a].idx as usize;
        let idx_b = self.heap[b].idx as usize;
        self.heap.swap(a, b);
        self.heap_pos[idx_a] = b as u32;
        self.heap_pos[idx_b] = a as u32;
    }

    #[inline]
    fn sift_up(&mut self, mut pos: usize) {
        while pos > 0 {
            let parent = (pos - 1) / 2;
            if self.heap[pos] < self.heap[parent] {
                self.swap_heap(pos, parent);
                pos = parent;
            } else {
                break;
            }
        }
    }

    #[inline]
    fn sift_down(&mut self, mut pos: usize) {
        let len = self.heap.len();
        loop {
            let left = 2 * pos + 1;
            if left >= len {
                break;
            }
            let right = left + 1;
            let mut best = left;
            if right < len && self.heap[right] < self.heap[left] {
                best = right;
            }
            if self.heap[best] < self.heap[pos] {
                self.swap_heap(pos, best);
                pos = best;
            } else {
                break;
            }
        }
    }
}

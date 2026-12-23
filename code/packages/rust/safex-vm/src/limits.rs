//! # Budgets (SAFEX00, SAFEX20 §9)
//!
//! Every limit is finite, and each one is separate: raising one never
//! disables another. A [`crate::CheckedPattern`] carries the limits it was
//! compiled with, and every operation on it is bounded by them.
//!
//! | Field | Stops | When |
//! |---|---|---|
//! | `max_ast_nodes`, `max_nesting_depth`, `max_class_ranges`, `max_name_bytes` | an oversized IR | validation |
//! | `max_repeat`, `max_capture_slots` | wide counts | validation |
//! | `max_compile_steps`, `max_instructions`, `max_program_bytes` | expansion blow-up | before lowering emits anything |
//! | `max_ambiguity_check_steps`, `max_ambiguity_check_bytes` | an expensive ambiguity check | at compile time, after lowering |
//! | `max_vm_workspace_bytes` | a program no call could run | at compile time, and again before each call allocates |
//! | `max_input_bytes` | oversized input | before the input is read |
//! | `max_decode_steps`, `max_match_steps`, `max_live_threads`, `max_vm_workspace_bytes` | runtime work and memory | while matching |
//! | `max_iteration_steps`, `max_matches` | `find_all`, `split`, `replace` | across the whole call |
//! | `max_output_bytes` | large `split` and `replace` results | before appending |
//! | `max_context_chars` | a long `after` / `before` window | validation |
//! | `max_same_text_length` | a long `the same text as` capture | validation |
//! | `max_nesting_depth_match` | a deep `nested` | validation |
//! | `max_template_parts` | huge `replace` templates | before the template is read |
//! | `max_result_bytes` | many matches with many captures | before each result is built |
//!
//! ## Why the ambiguity check has two budgets
//!
//! A step budget does not bound memory tightly enough. The worst step is one
//! that discovers a new state: the checker keeps the state (about 90 bytes)
//! and its visited key (about 56), and charges both twice for container
//! growth, roughly **300 bytes per step** on a 64-bit target. The default
//! 2,000,000 steps would therefore allow about 600 MB. So every byte the
//! check holds on to is also charged to `max_ambiguity_check_bytes`, before
//! the allocation, and running out of it is "not analysed" like running out
//! of steps. The charge is **modelled** from type sizes; the hostile tests
//! measure the real peak with a counting allocator. The run of the VM that
//! confirms a witness gets only the bytes that are left.
//!
//! ### What is not charged
//!
//! A few allocations of the check have a fixed size, whatever the pattern and
//! the budgets:
//!
//! - the headers of its (empty) tables, vectors and budget;
//! - the diagnostic built from a confirmed witness: two capture lists (at
//!   most `max_capture_slots / 2` entries each), two paths to a node (at most
//!   `max_nesting_depth` entries each) and one parent table (one entry per IR
//!   node, bounded by `max_ast_nodes`);
//! - the list of at most two accepting readings.
//!
//! Lowering and validation run before the check and are bounded by the node
//! and instruction budgets, not by a byte budget.

/// Finite ceilings for compiling and running one pattern.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// IR nodes.
    pub max_ast_nodes: usize,
    /// Tree depth.
    pub max_nesting_depth: usize,
    /// Set ranges, summed over all `Set` nodes.
    pub max_class_ranges: usize,
    /// Capture-name bytes, summed over all captures.
    pub max_name_bytes: usize,
    /// Largest repetition bound.
    pub max_repeat: u32,
    /// Two per capture.
    pub max_capture_slots: usize,
    /// Lowering actions plus program-validation actions (each separately).
    pub max_compile_steps: u64,
    /// Instructions in the program.
    pub max_instructions: u64,
    /// Work in the ambiguity check (SAFEX20 §7). Running out is "not
    /// analysed", which refuses compilation under `ambiguity: reject`.
    pub max_ambiguity_check_steps: u64,
    /// Bytes the ambiguity check may keep. Running out is "not analysed".
    pub max_ambiguity_check_bytes: u64,
    /// Conservative bytes for the program and its tables.
    pub max_program_bytes: u64,
    /// UTF-8 bytes of input.
    pub max_input_bytes: usize,
    /// Scalars read, cumulative over one call (re-reads count).
    pub max_decode_steps: u64,
    /// Weighted VM work for `is_match` and `find`.
    pub max_match_steps: u64,
    /// Threads in one VM thread list.
    pub max_live_threads: usize,
    /// Conservative logical bytes of VM workspace. What one search does not
    /// need is the room an iteration has for its memo of dead states.
    pub max_vm_workspace_bytes: u64,
    /// Weighted VM work for a whole `find_all`, `split` or `replace`.
    pub max_iteration_steps: u64,
    /// Matches returned or replaced by one call.
    pub max_matches: usize,
    /// Bytes of `split` pieces or `replace` output.
    pub max_output_bytes: usize,
    /// Memory for the list of results itself: each returned match and its
    /// capture slots, or each `split` piece.
    pub max_result_bytes: usize,
    /// Parts in a `replace` template.
    pub max_template_parts: usize,
    /// The longest text an `after` or `before` window may match, in
    /// characters.
    pub max_context_chars: u32,
    /// The longest text a capture used by `the same text as` may hold, in
    /// characters. It is the factor `K` of the cost model.
    pub max_same_text_length: u32,
    /// The deepest `nested` may be asked to go. Its program grows linearly
    /// with the depth.
    pub max_nesting_depth_match: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_ast_nodes: 16_384,
            max_nesting_depth: 256,
            max_class_ranges: 65_536,
            max_name_bytes: 8_192,
            max_repeat: 100_000,
            max_capture_slots: 512,
            max_compile_steps: 262_144,
            max_instructions: 65_536,
            max_ambiguity_check_steps: 2_000_000,
            max_ambiguity_check_bytes: 67_108_864,
            max_program_bytes: 4_194_304,
            max_input_bytes: 1_048_576,
            max_decode_steps: 8_388_608,
            max_match_steps: 100_000_000,
            max_live_threads: 100_000,
            max_vm_workspace_bytes: 67_108_864,
            max_iteration_steps: 200_000_000,
            max_matches: 100_000,
            max_output_bytes: 4_194_304,
            max_result_bytes: 67_108_864,
            max_context_chars: 256,
            max_same_text_length: 1_024,
            max_nesting_depth_match: 64,
            max_template_parts: 4_096,
        }
    }
}

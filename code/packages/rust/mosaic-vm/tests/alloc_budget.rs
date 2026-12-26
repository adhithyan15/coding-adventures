//! # Allocation budgets for `mosaic-vm`
//!
//! The VM walks an analysed component and drives a renderer. Rendering cost
//! must stay proportional to the tree.
//!
//! The counting allocator forwards every request to the system allocator and
//! tallies it per thread. The number asserted here is the total bytes asked
//! for while the closure ran, which is an upper bound on its peak use. A
//! budget is a ceiling, not an exact figure: each sits two to three times
//! above the measured number written beside it. It is there to catch work
//! that grows, and, for a refused input, work that should not have started.

use coding_adventures_test_bootstrap::counting_alloc::measure;
use mosaic_analyzer::{analyze, MosaicSlot, MosaicType, MosaicValue};
use mosaic_vm::{EmitResult, MosaicRenderer, MosaicVM, ResolvedProperty};

coding_adventures_test_bootstrap::install_counting_allocator!();

/// Run `f` and return its value with the bytes it asked the heap for.
/// `measure` reports `None` if the allocator is not installed, so this fails
/// instead of passing on a count of zero.
fn allocated<R>(f: impl FnOnce() -> R) -> (R, u64) {
    let (value, stats) = measure(f);
    let stats = stats.expect("the counting allocator is installed");
    (value, stats.bytes_allocated)
}

/// A renderer that only counts the nodes it is shown.
#[derive(Default)]
struct Count(usize);

impl MosaicRenderer for Count {
    fn begin_component(&mut self, _name: &str, _slots: &[MosaicSlot]) {}
    fn end_component(&mut self) {}
    fn begin_node(&mut self, _tag: &str, _primitive: bool, _properties: &[ResolvedProperty]) {
        self.0 += 1;
    }
    fn end_node(&mut self, _tag: &str) {}
    fn render_slot_child(&mut self, _slot_name: &str, _slot_type: &MosaicType) {}
    fn begin_when(&mut self, _slot_name: &str) {}
    fn end_when(&mut self) {}
    fn begin_each(&mut self, _slot: &str, _item: &str, _element: &MosaicType) {}
    fn end_each(&mut self) {}
    fn emit(self) -> EmitResult {
        EmitResult {
            output: self.0.to_string(),
            component_name: String::new(),
        }
    }
}

/// Walking a two-node tree stays within its budget.
#[test]
fn a_small_tree_is_walked_within_budget() {
    let file = analyze("component Card { Column { Text { content: \"Hi\"; } } }").expect("analyse");
    let vm = MosaicVM::new(file);
    let (result, bytes) = allocated(|| vm.run(Count::default()));
    assert_eq!(result.expect("run").output, "2");
    // Measured 362 bytes on Linux x86-64, rustc 1.100.
    assert!(bytes <= 1 * 1024, "{bytes} bytes");
}

/// A property naming a slot that does not exist stops the walk with an
/// error, within the same ceiling as a successful walk.
#[test]
fn an_unknown_slot_is_refused_within_budget() {
    let mut file = analyze("component Card { Text { content: \"Hi\"; } }").expect("analyse");
    file.component.root.properties[0].value = MosaicValue::SlotRef("missing".to_string());
    let vm = MosaicVM::new(file);
    let (result, bytes) = allocated(|| vm.run(Count::default()));
    let error = result.expect_err("refused");
    assert!(
        error.0.contains("Unresolved slot reference"),
        "wrong refusal"
    );
    // Measured 63 bytes on Linux x86-64, rustc 1.100.
    assert!(bytes <= 192, "{bytes} bytes");
}

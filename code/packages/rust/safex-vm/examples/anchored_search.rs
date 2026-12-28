//! Reproduce the mandatory text-start search's work without wall-clock noise.
//!
//! Run from this package with `cargo run --release -p safex-vm --example
//! anchored_search`. Every input misses at its first character. Growing the
//! unused tail must not grow the search's decoded work, and the pattern must
//! remain a Search that admits iteration.
use safex_vm::ir::PositionKind;
use safex_vm::{CheckedPattern, Extent, Ir, Limits, Operation};

fn main() {
    let mut ir = Ir::new();
    let start = ir.position(PositionKind::StartOfText);
    let literal = ir.literal("abc");
    let root = ir.seq(&[start, literal]);
    let pattern = CheckedPattern::compile(&ir.finish(root, Extent::Search), Limits::default())
        .expect("the small example is valid");
    assert!(pattern.allowed_operations().allows(Operation::FindAll));
    for bytes in [1, 1024, 1024 * 1024] {
        let text = "x".repeat(bytes);
        let (found, usage) = pattern.find_with_usage(&text).expect("within the limits");
        assert!(found.is_none());
        println!(
            "bytes={bytes} steps={} decoded={}",
            usage.steps, usage.decode_steps
        );
    }
}

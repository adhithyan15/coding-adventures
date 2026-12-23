//! The `TEST`-pin programs: expectation from the ISA model, cross-checked on the netlist.

use ingot4_tt_package::testpin::{programs, IMAGE};

#[test]
fn the_two_variants_differ_and_come_from_the_model() {
    let ps = programs().unwrap();
    assert_eq!(ps.len(), 2);
    let (a, b) = (&ps[0], &ps[1]);
    assert_eq!((a.name.as_str(), a.uio_in), ("T1a", 0x80));
    assert_eq!((b.name.as_str(), b.uio_in), ("T1b", 0x7F));
    assert_eq!(a.image, IMAGE);
    // taken: R2 = 2, ACC = 6, PC after the HLT at 9; not taken: R2 = 1, ACC = 5, PC 6
    assert_eq!((a.regs[2], a.acc, a.pc), (2, 6, 10));
    assert_eq!((b.regs[2], b.acc, b.pc), (1, 5, 6));
    assert_eq!(a.steps, 5);
    assert_eq!(b.steps, 5);
    assert!(a.source.contains("ingot4-isa model"));
}

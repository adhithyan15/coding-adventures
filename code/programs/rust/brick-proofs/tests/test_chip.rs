//! `conform --chip`: a chip that cites the worked brick in instance form conforms; each way a chip's
//! lock can be wrong has its own named reason; a hostile lock is a clean refusal.

mod common;
use brick_kit::{verify_receipts, Lock};
use brick_proofs::bricks::ripple_adder::Brick;
use brick_proofs::chip::{conform_chip, registered_modules, ChipReason};
use brick_proofs::conform::Ctx;
use brick_proofs::kit::{self, BrickProof};
use common::*;
use gate_netlist_format::Netlist;
use hnl_bricks_comb::{ripple_adder, ripple_adder_inst};
use hnl_builder::NetlistBuilder;
use hnl_flat::from_netlist;
use hw_proof::brick::CiteLine;

/// A chip with a 4-bit adder in **instance form**.
fn chip_instance() -> Netlist {
    let mut b = NetlistBuilder::new("chip_top");
    let a = b.input("a", 4);
    let x = b.input("b", 4);
    let cin = b.input_bit("cin");
    let (sum, cout) = ripple_adder_inst(&mut b, "u_add", &a, &x, cin);
    b.output_bus("sum", &sum);
    b.output_sig("cout", cout);
    b.finish().unwrap()
}

/// The same chip with the adder **inline**: no module `ripple_adder_w4` exists in it.
fn chip_inline() -> Netlist {
    let mut b = NetlistBuilder::new("chip_top");
    let a = b.input("a", 4);
    let x = b.input("b", 4);
    let cin = b.input_bit("cin");
    let (sum, cout) = ripple_adder(&mut b, &a, &x, cin);
    b.output_bus("sum", &sum);
    b.output_sig("cout", cout);
    b.finish().unwrap()
}

/// The chip's module digests: a module made the top of the chip's own netlist.
fn digests(nl: Netlist) -> impl Fn(&str) -> Option<String> {
    move |m: &str| {
        let mut n = nl.clone();
        n.top = m.to_string();
        let flat = from_netlist(&n).ok()?;
        kit::module_digest(&flat).ok()
    }
}

/// The lock line citing `brick`'s claim at `params` from module `module`.
fn cite(receipt: &str, params: &str, module: &str) -> CiteLine {
    let claims = verify_receipts(&[receipt]).unwrap();
    let c = claims.iter().find(|c| c.line.params == params).unwrap();
    CiteLine {
        name: c.line.name.clone(),
        version: c.line.version,
        params: c.line.params.clone(),
        module: module.to_string(),
        module_sha: c.line.module_sha.clone(),
        claim_sha: c.line.claim_sha.clone(),
        relies: c.line.requires.clone(),
    }
}

fn lock_text(lines: Vec<CiteLine>) -> Vec<u8> {
    Lock::new(lines).unwrap().render().unwrap().into_bytes()
}

fn real_receipt() -> String {
    std::fs::read_to_string(program_dir().join("receipts/ripple-adder.txt")).unwrap()
}

fn bricks() -> Vec<Box<dyn BrickProof>> {
    brick_proofs::bricks::all()
}

#[test]
fn a_chip_citing_the_instance_form_conforms() {
    let lock = lock_text(vec![cite(&real_receipt(), "width=4", "ripple_adder_w4")]);
    let r = conform_chip(&bricks(), &real_ctx(), &lock, &digests(chip_instance()));
    assert!(r.conforms(), "{:?}", r.failures);
    assert_eq!(r.cite_lines.len(), 1);
    assert!(r.cite_lines[0]
        .starts_with("brick-cite ripple-adder v1 params width=4 module ripple_adder_w4 "));
}

#[test]
fn a_chip_that_inlines_the_brick_cannot_cite_it() {
    let lock = lock_text(vec![cite(&real_receipt(), "width=4", "ripple_adder_w4")]);
    let r = conform_chip(&bricks(), &real_ctx(), &lock, &digests(chip_inline()));
    assert_eq!(r.failures.len(), 1);
    assert_eq!(r.failures[0].name(), "module-missing");
    assert!(
        r.cite_lines.is_empty(),
        "no cite line exists for an unchecked lock"
    );
}

#[test]
fn a_changed_module_is_module_changed() {
    let lock = lock_text(vec![cite(&real_receipt(), "width=4", "ripple_adder_w4")]);
    let wrong = |_: &str| Some(format!("hnlf-sha256:{}", "0".repeat(64)));
    let r = conform_chip(&bricks(), &real_ctx(), &lock, &wrong);
    assert_eq!(
        r.failures.iter().map(|f| f.name()).collect::<Vec<_>>(),
        ["module-changed"]
    );
}

#[test]
fn a_lock_that_pins_another_claim_is_not_current() {
    let mut line = cite(&real_receipt(), "width=4", "ripple_adder_w4");
    line.claim_sha = "ab".repeat(32);
    let r = conform_chip(
        &bricks(),
        &real_ctx(),
        &lock_text(vec![line]),
        &digests(chip_instance()),
    );
    assert_eq!(
        r.failures.iter().map(|f| f.name()).collect::<Vec<_>>(),
        ["claim-not-current"]
    );
}

#[test]
fn a_brick_or_module_that_is_not_registered() {
    // an unknown brick
    let mut line = cite(&real_receipt(), "width=4", "ripple_adder_w4");
    line.name = "no-such-brick".to_string();
    line.relies = line
        .relies
        .iter()
        .map(|r| r.replace("ripple-adder", "no-such-brick"))
        .collect();
    let r = conform_chip(
        &bricks(),
        &real_ctx(),
        &lock_text(vec![line]),
        &digests(chip_instance()),
    );
    assert_eq!(r.failures[0].name(), "not-registered");
    // the brick, but a module that is not the registered module of the parameter set
    let line = cite(&real_receipt(), "width=4", "ripple_adder_w2");
    let r = conform_chip(
        &bricks(),
        &real_ctx(),
        &lock_text(vec![line]),
        &digests(chip_instance()),
    );
    assert_eq!(r.failures[0].name(), "not-registered");
}

#[test]
fn a_hostile_lock_is_a_clean_refusal() {
    let good = String::from_utf8(lock_text(vec![cite(
        &real_receipt(),
        "width=4",
        "ripple_adder_w4",
    )]))
    .unwrap();
    let mut corpus: Vec<Vec<u8>> = vec![
        vec![],
        b"\n".to_vec(),
        b"garbage\n".to_vec(),
        good.trim_end().as_bytes().to_vec(), // no final newline
        vec![0xff, 0xfe, b'\n'],
        format!("{good}{good}").into_bytes(), // a line twice
        good.replace(' ', "  ").into_bytes(),
        good.replace("brick ", "brick-cite ").into_bytes(),
        vec![b'x'; 2 << 20],
    ];
    for n in 0..good.len() {
        corpus.push(good.as_bytes()[..n].to_vec()); // every prefix
    }
    for lock in corpus {
        let r = conform_chip(&bricks(), &real_ctx(), &lock, &digests(chip_instance()));
        assert_eq!(r.failures.len(), 1);
        assert_eq!(
            r.failures[0].name(),
            "lock-malformed",
            "{:?}",
            String::from_utf8_lossy(&lock[..lock.len().min(60)])
        );
    }
}

#[test]
fn a_brick_without_a_receipt_is_receipt_unavailable() {
    let dir = Scratch::new("norcpt");
    let ctx = Ctx::new(dir.path().to_path_buf());
    let lock = lock_text(vec![cite(&real_receipt(), "width=4", "ripple_adder_w4")]);
    let r = conform_chip(&bricks(), &ctx, &lock, &digests(chip_instance()));
    assert_eq!(r.failures[0].name(), "receipt-unavailable");
}

#[test]
fn a_cited_brick_that_is_not_validated_is_named() {
    let mut d = Dummy::good();
    d.sabotages.clear();
    let (_dir, ctx) = fixture(&d);
    let receipt = std::fs::read_to_string(ctx.receipt_path(d.name())).unwrap();
    let lock = lock_text(vec![cite(&receipt, "width=4", "ripple_adder_w4")]);
    let list: Vec<Box<dyn BrickProof>> = vec![Box::new(d)];
    let r = conform_chip(&list, &ctx, &lock, &digests(chip_instance()));
    assert_eq!(r.failures.len(), 1);
    assert_eq!(r.failures[0].name(), "brick-not-validated");
    assert!(
        r.failures[0].to_string().contains("control-missing"),
        "{}",
        r.failures[0]
    );
    assert!(r.cite_lines.is_empty());
}

#[test]
fn a_claim_that_is_not_what_the_registration_declares() {
    let good = Dummy::good();
    let (_dir, ctx) = fixture(&good);
    let receipt = std::fs::read_to_string(ctx.receipt_path(good.name())).unwrap();
    let lock = lock_text(vec![cite(&receipt, "width=4", "ripple_adder_w4")]);
    let mut seq = Dummy::good();
    seq.kind = hw_proof::BrickKind::Seq; // registered as sequential; the receipt says combinational
    let list: Vec<Box<dyn BrickProof>> = vec![Box::new(seq)];
    let r = conform_chip(&list, &ctx, &lock, &digests(chip_instance()));
    assert_eq!(
        r.failures[0].name(),
        "declared-mismatch",
        "{:?}",
        r.failures
    );
}

#[test]
fn two_bricks_with_one_module_name_cannot_be_registered_together() {
    // the dummy and the worked brick share module names, so the kit's registry refuses the pair
    let list: Vec<Box<dyn BrickProof>> = vec![Box::new(Brick), Box::new(Dummy::good())];
    let lock = lock_text(vec![cite(&real_receipt(), "width=4", "ripple_adder_w4")]);
    let r = conform_chip(&list, &real_ctx(), &lock, &digests(chip_instance()));
    assert_eq!(r.failures[0].name(), "not-registered");
}

#[test]
fn the_registered_modules_are_the_bricks_own() {
    let m = registered_modules(&bricks());
    assert_eq!(
        m.len(),
        28,
        "two modules each for cbus4, clock-enable-div, gpio, input-sync, mmio-decoder, port-decoder, port-latch, read-reg, reset-sync, ripple-adder, rom-image and timer, four for vga-timing"
    );
    assert!(m.iter().any(|(n, _)| n == "ripple_adder_w4"));
    // and are what the chip's instance form digests to
    let chip = digests(chip_instance());
    let (name, digest) = m.iter().find(|(n, _)| n == "ripple_adder_w4").unwrap();
    assert_eq!(chip(name).as_ref(), Some(digest));
    // the chip only instantiated the 4-bit adder
    assert_eq!(chip("ripple_adder_w2"), None);
    assert_eq!(chip("no_such_module"), None);
    // reasons display
    let r = ChipReason::ModuleMissing("x".into());
    assert_eq!(r.to_string(), "module-missing: x");
    for r in [
        ChipReason::LockMalformed(String::new()),
        ChipReason::NotRegistered(String::new()),
        ChipReason::ModuleChanged(String::new()),
        ChipReason::ReceiptUnavailable(String::new()),
        ChipReason::ClaimNotCurrent(String::new()),
        ChipReason::DeclaredMismatch(String::new()),
        ChipReason::BrickNotValidated(String::new()),
    ] {
        assert!(!r.name().is_empty());
    }
}

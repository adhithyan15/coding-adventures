//! Real netlists: two blob variants build as two distinct modules, and the
//! `brick-versions.lock` test sees a real netlist edit.
//!
//! The toy ROM below is a builder in miniature: it has a one-bit address and a one-bit data
//! word, and its module name is a pure function of its parameters, with the **blob digest in
//! the name** (ING05 2.3).
#![allow(clippy::unwrap_used)]

use brick_kit::blob::image;
use brick_kit::versions::{check_versions, render_versions};
use brick_kit::{check_module_names, Params, Registration, Registry, VersionsError};
use gate_netlist_format::Netlist;
use hnl_builder::NetlistBuilder;
use hnl_flat::{from_netlist, identity, write};
use hw_proof::BrickKind;

/// The ROM's params for a two-word, one-bit image.
fn rom_params(words: &[u64]) -> String {
    Params::new()
        .int("data_w", 1)
        .blob("image", &image(words, 1).unwrap())
        .canonical()
        .unwrap()
}

/// The module name: the blob's 12-digit tag is **in** the name.
fn rom_name(words: &[u64]) -> String {
    format!("rom_image_{}", image(words, 1).unwrap().name_tag())
}

/// `d = words[addr]`, built from two constants and a mux. Like every builder in the kit it
/// defines its module only if the netlist does not have one of that name yet, so a name that
/// does not say which image it holds would make the second request return the first image.
fn rom(b: &mut NetlistBuilder, name: &str, words: &[u64]) {
    if b.has_module(name) {
        return;
    }
    let words = words.to_vec();
    b.define_module(name, move |m| {
        let addr = m.input_bit("addr");
        let w0 = m.konst(words.first().copied().unwrap_or(0) & 1 == 1);
        let w1 = m.konst(words.get(1).copied().unwrap_or(0) & 1 == 1);
        let d = m.mux(w0, w1, addr);
        m.output_sig("d", d);
    });
}

/// The digest of `module` as the top of its netlist: what a lock pins.
fn module_sha(nl: &Netlist, module: &str) -> String {
    let mut copy = nl.clone();
    copy.top = module.to_string();
    let flat = from_netlist(&copy).expect("module as top converts");
    identity(&write(&flat).expect("flat netlist writes"))
}

#[test]
fn two_blob_variants_build_as_two_distinct_modules() {
    let (img_a, img_b) = ([0u64, 1], [1u64, 0]);
    let (name_a, name_b) = (rom_name(&img_a), rom_name(&img_b));
    assert_ne!(name_a, name_b, "different images, different module names");

    let mut b = NetlistBuilder::new("chip");
    rom(&mut b, &name_a, &img_a);
    rom(&mut b, &name_b, &img_b);
    let nl = b.finish().expect("both ROMs build");
    assert!(nl.modules.contains_key(&name_a));
    assert!(nl.modules.contains_key(&name_b));
    // Two ROMs, two modules (the root `chip` is the third).
    assert_eq!(nl.modules.len(), 3);
    // ... with two different netlists, so two different keys.
    assert_ne!(module_sha(&nl, &name_a), module_sha(&nl, &name_b));
}

#[test]
fn the_same_image_twice_shares_one_module() {
    let img = [0u64, 1];
    let mut b = NetlistBuilder::new("chip");
    rom(&mut b, &rom_name(&img), &img);
    rom(&mut b, &rom_name(&[0, 1, 0, 0, 0]), &img); // trailing zeros: the same image
    let nl = b.finish().unwrap();
    assert_eq!(nl.modules.len(), 2, "one ROM module and the root");
}

#[test]
fn a_name_that_leaves_the_image_out_would_share_the_first_definition() {
    // The control: the failure the rule exists to prevent. The name says only `data_w=1`, the
    // builder reuses the module of that name, and the second image silently *is* the first.
    let mut b = NetlistBuilder::new("chip");
    rom(&mut b, "rom_w1", &[0, 1]);
    rom(&mut b, "rom_w1", &[1, 0]);
    let nl = b.finish().unwrap();
    assert_eq!(nl.modules.len(), 2);
    let mut again = NetlistBuilder::new("chip");
    rom(&mut again, "rom_w1", &[0, 1]);
    let first = again.finish().unwrap();
    assert_eq!(
        module_sha(&nl, "rom_w1"),
        module_sha(&first, "rom_w1"),
        "the second request got the first image's netlist"
    );
    // And the harness refuses such a naming up front.
    let lossy = |p: &str| format!("rom_{}", p.split(';').next().unwrap().replace('=', ""));
    let params = [rom_params(&[0, 1]), rom_params(&[1, 0])];
    let refs: Vec<&str> = params.iter().map(String::as_str).collect();
    assert!(check_module_names(&refs, &lossy).is_err());
}

#[test]
fn the_digest_naming_passes_the_injectivity_harness_over_every_registered_image() {
    let images: Vec<Vec<u64>> = vec![vec![0, 0], vec![0, 1], vec![1, 0], vec![1, 1]];
    let params: Vec<String> = images.iter().map(|i| rom_params(i)).collect();
    let refs: Vec<&str> = params.iter().map(String::as_str).collect();
    // The namer reads the digest back out of the params string, as a real builder reads its
    // configuration.
    let namer = |p: &str| {
        let hex = p.split("sha256:").nth(1).unwrap();
        format!("rom_image_{}", &hex[..12])
    };
    // `[0,0]` trims to the empty image; so it is its own, distinct, key.
    let names = check_module_names(&refs, &namer).unwrap();
    assert_eq!(names.len(), 4);
    for (img, name) in images.iter().zip(&names) {
        assert_eq!(name, &rom_name(img));
    }
}

#[test]
fn a_registry_of_blob_bricks_registers_and_digests_real_modules() {
    let images = [[0u64, 1], [1, 0]];
    let mut reg = Registration::new("rom-image", 1, BrickKind::Comb);
    for img in &images {
        reg = reg.param_set(&rom_params(img), &rom_name(img));
    }
    let mut registry = Registry::new();
    registry.register(reg).unwrap();

    let mut b = NetlistBuilder::new("chip");
    for img in &images {
        rom(&mut b, &rom_name(img), img);
    }
    let nl = b.finish().unwrap();
    let digest = |m: &str| nl.modules.contains_key(m).then(|| module_sha(&nl, m));
    let rows = registry.version_rows(&digest).unwrap();
    assert_eq!(rows.len(), 2);
    assert_ne!(rows[0].module_sha, rows[1].module_sha);
}

/// `y = a ^ b` (or `a ~^ b`): the toy brick whose netlist the version test edits.
fn toy_xor(width: usize, flavour_xnor: bool) -> Netlist {
    let name = format!("toy_xor_w{width}");
    let mut b = NetlistBuilder::new("chip");
    b.define_module(&name, |m| {
        let a = m.input("a", width);
        let c = m.input("b", width);
        let y = if flavour_xnor {
            a.iter()
                .zip(&c)
                .map(|(&x, &z)| m.xnor(x, z))
                .collect::<Vec<_>>()
        } else {
            a.iter()
                .zip(&c)
                .map(|(&x, &z)| m.xor(x, z))
                .collect::<Vec<_>>()
        };
        m.output_bus("y", &y);
    });
    b.finish().unwrap()
}

#[test]
fn editing_a_real_netlist_without_a_bump_fails_the_versions_test() {
    let register = |version: u32| {
        let mut r = Registry::new();
        r.register(
            Registration::new("toy-xor", version, BrickKind::Comb)
                .param_set("width=4", "toy_xor_w4"),
        )
        .unwrap();
        r
    };
    let rows_for = |version: u32, xnor: bool| {
        let nl = toy_xor(4, xnor);
        register(version)
            .version_rows(&|m| nl.modules.contains_key(m).then(|| module_sha(&nl, m)))
            .unwrap()
    };
    // Day one: v1 is recorded.
    let committed = rows_for(1, false);
    assert!(check_versions(&committed, &rows_for(1, false)).is_ok());
    // Someone "fixes" the builder (xor becomes xnor): the netlist changed, the version did not.
    let err = check_versions(&committed, &rows_for(1, true)).unwrap_err();
    assert!(matches!(err, VersionsError::ShaChangedWithoutBump(_)));
    // They bump the version: still red until the table is rewritten ...
    assert!(matches!(
        check_versions(&committed, &rows_for(2, true)).unwrap_err(),
        VersionsError::Unrecorded(_)
    ));
    // ... and green once the table is.
    let rewritten = rows_for(2, true);
    let text = render_versions(&rewritten).unwrap();
    assert!(text.contains(" v2 "));
    assert!(check_versions(&rewritten, &rows_for(2, true)).is_ok());
}

#[test]
fn a_rebuilt_netlist_digests_the_same() {
    // The determinism the versions table relies on: building twice gives the same bytes.
    let a = module_sha(&toy_xor(4, false), "toy_xor_w4");
    let b = module_sha(&toy_xor(4, false), "toy_xor_w4");
    assert_eq!(a, b);
    assert_ne!(a, module_sha(&toy_xor(4, true), "toy_xor_w4"));
    assert_ne!(a, module_sha(&toy_xor(8, false), "toy_xor_w8"));
}

// ------------------------------------------------- real digests wired into check_lock --

mod common;

/// The 4-bit adder of the K1b fixture (`hw-proof`'s test design), as a **module** `adder` of a
/// chip netlist, instantiated by the chip's top so that it is reachable from it.
fn chip_with_adder(flip: bool) -> Netlist {
    use hnl_builder::Sig;
    fn full_adder(b: &mut NetlistBuilder, x: Sig, y: Sig, c: Sig) -> (Sig, Sig) {
        let s = b.cell("XOR3", &[x, y, c]);
        let xy = b.and(x, y);
        let xc = b.and(x, c);
        let yc = b.and(y, c);
        let cout = b.or_n(&[xy, xc, yc]);
        (s, cout)
    }
    let mut chip = NetlistBuilder::new("chip");
    chip.define_module("adder", |b| {
        let a = b.input("a", 4);
        let x = b.input("b", 4);
        let mut carry = b.input_bit("cin");
        let mut sum = Vec::new();
        for k in 0..4 {
            let (s, c) = full_adder(b, a[k], x[k], carry);
            sum.push(s);
            carry = c;
        }
        if flip {
            let inverted = b.not(sum[0]);
            sum[0] = inverted;
        }
        b.output_bus("sum", &sum);
        b.output_sig("cout", carry);
    });
    let a = chip.input("a", 4);
    let x = chip.input("b", 4);
    let cin = chip.input_bit("cin");
    let o = chip.instance(
        "u_adder",
        "adder",
        &[("a", &a), ("b", &x), ("cin", &vec![cin])],
    );
    let sum = chip.out_bus(&o, "sum");
    chip.output_bus("sum", &sum);
    chip.finish().expect("the chip builds")
}

#[test]
fn a_real_module_digest_passes_step_1_when_it_matches_and_fails_when_it_does_not() {
    use common::*;
    let lock = lock_of(vec![adder_cite()]);
    let modules_of =
        |nl: Netlist| move |m: &str| nl.modules.contains_key(m).then(|| module_sha(&nl, m));
    // The real adder module digests to exactly what the committed brick receipt pins.
    let good = chip_with_adder(false);
    assert_eq!(module_sha(&good, "adder"), claim_of(ADDER).module_sha);
    let checked = brick_kit::check_lock(&lock, &registry(), &modules_of(good), &[ADDER]).unwrap();
    assert_eq!(checked.len(), 1);
    // One inverter in the chip's adder: a different module digest, refused at step 1.
    let bad = chip_with_adder(true);
    let err = brick_kit::check_lock(&lock, &registry(), &modules_of(bad), &[ADDER]).unwrap_err();
    assert!(
        matches!(err, brick_kit::CheckError::ModuleSha { line: 1, .. }),
        "{err}"
    );
    // A chip with no such module.
    let none = |_: &str| None;
    assert!(matches!(
        brick_kit::check_lock(&lock, &registry(), &none, &[ADDER]).unwrap_err(),
        brick_kit::CheckError::ModuleMissing { .. }
    ));
}

//! The generated index: render, parse, check, and every way a directory and its index can differ.

mod common;
use brick_proofs::conform::check_indexes;
use brick_proofs::index::*;
use common::*;
use std::collections::BTreeSet;

fn set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|s| s.to_string()).collect()
}

#[test]
fn render_then_parse_round_trips() {
    for kind in [Kind::Models, Kind::Bricks] {
        for names in [set(&[]), set(&["a"]), set(&["zeta", "alpha", "mid_1"])] {
            let text = render(kind, &names);
            let (mods, regs) = parse(kind, &text).unwrap();
            assert_eq!(mods.iter().cloned().collect::<BTreeSet<_>>(), names);
            if kind == Kind::Bricks {
                assert_eq!(regs, mods);
            } else {
                assert!(regs.is_empty());
            }
            check(kind, &text, &names).unwrap();
        }
    }
    // sorted output
    let text = render(Kind::Bricks, &set(&["b", "a"]));
    assert!(text.find("pub mod a;").unwrap() < text.find("pub mod b;").unwrap());
}

#[test]
fn the_check_ignores_order_because_union_merges_do_not_sort() {
    let names = set(&["a", "b", "c"]);
    let text = render(Kind::Bricks, &names);
    // swap two lines of each kind
    let shuffled = text
        .replace("pub mod a;\npub mod b;", "pub mod b;\npub mod a;")
        .replace(
            "Box::new(a::Brick),\n        Box::new(b::Brick),",
            "Box::new(b::Brick),\n        Box::new(a::Brick),",
        );
    assert_ne!(shuffled, text);
    check(Kind::Bricks, &shuffled, &names).unwrap();
}

#[test]
fn every_way_a_directory_and_an_index_differ() {
    let names = set(&["a", "b"]);
    let text = render(Kind::Bricks, &names);
    // a file with no line
    assert_eq!(
        check(Kind::Bricks, &text, &set(&["a", "b", "c"])),
        Err(IndexError::Unlisted("c".into()))
    );
    // a line with no file
    assert_eq!(
        check(Kind::Bricks, &text, &set(&["a"])),
        Err(IndexError::Dangling("b".into()))
    );
    // a mod line without a registry line, and the other way round
    let no_reg = text.replace("        Box::new(b::Brick),\n", "");
    assert_eq!(
        check(Kind::Bricks, &no_reg, &names),
        Err(IndexError::HalfListed("b".into()))
    );
    let no_mod = text.replace("pub mod b;\n", "");
    assert_eq!(
        check(Kind::Bricks, &no_mod, &names),
        Err(IndexError::HalfListed("b".into()))
    );
    // a name twice
    let twice = text.replace("pub mod b;\n", "pub mod b;\npub mod b;\n");
    assert_eq!(
        check(Kind::Bricks, &twice, &names),
        Err(IndexError::Twice("b".into()))
    );
    let twice_reg = text.replace(
        "        Box::new(b::Brick),\n",
        "        Box::new(b::Brick),\n        Box::new(b::Brick),\n",
    );
    assert_eq!(
        check(Kind::Bricks, &twice_reg, &names),
        Err(IndexError::Twice("b".into()))
    );
    // a line the generator does not write
    let foreign = format!("{text}fn sneaky() {{}}\n");
    assert!(matches!(
        check(Kind::Bricks, &foreign, &names),
        Err(IndexError::Foreign(_))
    ));
    let foreign = text.replace("pub mod a;", "pub mod a; // hand edit");
    assert!(matches!(
        parse(Kind::Bricks, &foreign),
        Err(IndexError::Foreign(_))
    ));
    // a registry line in the models index is foreign there
    let m = render(Kind::Models, &names) + "        Box::new(a::Brick),\n";
    assert!(matches!(
        parse(Kind::Models, &m),
        Err(IndexError::Foreign(_))
    ));
    // a module name that is not a module name
    let bad = text.replace("pub mod a;", "pub mod A;");
    assert!(matches!(
        parse(Kind::Bricks, &bad),
        Err(IndexError::Foreign(_))
    ));
}

#[test]
fn directory_listings_are_refused_when_they_hold_anything_but_modules() {
    let f = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(
        modules_of(&f(&["mod.rs", "b.rs", "a.rs"])).unwrap(),
        set(&["a", "b"])
    );
    assert_eq!(modules_of(&[]).unwrap(), set(&[]));
    for bad in [
        "README.md",
        "A.rs",
        "1a.rs",
        "a-b.rs",
        ".rs",
        "a.rs.bak",
        "a b.rs",
        "é.rs",
    ] {
        assert_eq!(
            modules_of(&f(&[bad])),
            Err(IndexError::BadName(bad.into())),
            "{bad}"
        );
    }
    assert!(!module_name_ok(&"a".repeat(65)));
    assert!(module_name_ok(&"a".repeat(64)));
    assert!(!module_name_ok(""));
}

#[test]
fn errors_display() {
    for e in [
        IndexError::BadName("x".into()),
        IndexError::Unlisted("x".into()),
        IndexError::Dangling("x".into()),
        IndexError::HalfListed("x".into()),
        IndexError::Twice("x".into()),
        IndexError::Foreign(3),
    ] {
        assert!(!e.to_string().is_empty());
    }
}

#[test]
fn the_real_indexes_are_current() {
    assert_eq!(check_indexes(&real_ctx()), []);
    // the committed index files are exactly what the generator writes
    let bricks = std::fs::read_to_string(program_dir().join("src/bricks/mod.rs")).unwrap();
    assert_eq!(
        bricks,
        render(
            Kind::Bricks,
            &set(&[
                "decoder",
                "decrementer",
                "equal",
                "full_adder",
                "gpio",
                "incrementer",
                "input_sync",
                "is_zero",
                "mux_tree",
                "port_latch",
                "read_reg",
                "ripple_adder",
                "rom_image",
                "subtractor",
                "vga_timing",
            ])
        )
    );
    let models =
        std::fs::read_to_string(packages_root().join("brick-models/src/models/mod.rs")).unwrap();
    assert_eq!(
        models,
        render(
            Kind::Models,
            &set(&[
                "decoder",
                "decrementer",
                "equal",
                "full_adder",
                "gpio",
                "incrementer",
                "input_sync",
                "is_zero",
                "mux_tree",
                "port_latch",
                "read_reg",
                "ripple_adder",
                "rom_image",
                "rom_model",
                "subtractor",
                "vga_timing",
            ])
        )
    );
}

#[test]
fn a_stale_index_is_reported_with_the_directory() {
    let dir = Scratch::new("stale");
    let mut ctx = brick_proofs::conform::Ctx::new(dir.path().to_path_buf());
    std::fs::create_dir_all(dir.path().join("src/bricks")).unwrap();
    std::fs::write(
        dir.path().join("src/bricks/mod.rs"),
        render(Kind::Bricks, &set(&[])),
    )
    .unwrap();
    std::fs::write(dir.path().join("src/bricks/new_brick.rs"), "").unwrap();
    // the models directory of a temp packages root
    let models = dir.path().join("pk/brick-models/src/models");
    std::fs::create_dir_all(&models).unwrap();
    std::fs::write(models.join("mod.rs"), render(Kind::Models, &set(&[]))).unwrap();
    ctx.packages_root = dir.path().join("pk");
    let found = check_indexes(&ctx);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].name(), "index-stale");
    assert!(
        found[0].detail().contains("new_brick.rs has no line"),
        "{}",
        found[0]
    );
    // a directory that is not there is a finding too, never a panic
    ctx.packages_root = dir.path().join("elsewhere");
    assert_eq!(check_indexes(&ctx).len(), 2);
    // a stray file in the directory
    std::fs::write(dir.path().join("src/bricks/NOTES.txt"), "").unwrap();
    assert!(check_indexes(&ctx)[0].detail().contains("NOTES.txt"));
}

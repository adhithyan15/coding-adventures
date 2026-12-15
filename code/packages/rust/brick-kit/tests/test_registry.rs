//! The registration (ING05 2.2, 2.3): slug collisions, module-name injectivity, declared
//! invariants, and what a failed registration leaves behind.
#![allow(clippy::unwrap_used)]

use brick_kit::registry::{MAX_INVARIANTS, MAX_PARAM_SETS};
use brick_kit::{
    check_module_names, module_name_grammar, NameError, Registration, Registry, RegistryError,
};
use hw_proof::BrickKind;

fn comb(name: &str) -> Registration {
    Registration::new(name, 1, BrickKind::Comb)
}

#[test]
fn two_param_sets_with_equal_slugs_are_rejected() {
    // The punctuation that is dropped is what makes them equal.
    for (a, b) in [
        ("ab=1", "a=b1"),
        ("read_ports=1", "readports=1"),
        ("a_b=1", "ab=1"),
    ]
    .iter()
    {
        let mut r = Registry::new();
        let err = r
            .register(comb("toy").param_set(a, "toy_a").param_set(b, "toy_b"))
            .unwrap_err();
        match err {
            RegistryError::SlugCollision(brick, first, second, slug) => {
                assert_eq!(brick, "toy");
                assert_eq!(&first, a);
                assert_eq!(&second, b);
                assert_eq!(slug, hw_proof::brick::slug(a).unwrap());
            }
            e => panic!("{e}"),
        }
        assert!(
            r.get("toy").is_none(),
            "a refused registration leaves nothing behind"
        );
    }
}

#[test]
fn the_collision_message_names_both_parameter_sets() {
    let mut r = Registry::new();
    let err = r
        .register(comb("toy").param_set("ab=1", "x").param_set("a=b1", "y"))
        .unwrap_err();
    let msg = err.to_string();
    assert!(
        msg.contains("ab=1") && msg.contains("a=b1") && msg.contains("ab1"),
        "{msg}"
    );
}

#[test]
fn the_same_slug_in_two_bricks_is_fine() {
    // The brick name is part of every row id, so the ids differ.
    let mut r = Registry::new();
    r.register(comb("one").param_set("w=4", "one_w4")).unwrap();
    r.register(comb("two").param_set("w=4", "two_w4")).unwrap();
    assert_eq!(r.bricks().count(), 2);
}

#[test]
fn a_registration_has_to_make_sense() {
    let mut r = Registry::new();
    let expect = |r: &mut Registry, reg: Registration| r.register(reg).unwrap_err();
    // Grammar of the name and version.
    assert!(matches!(
        expect(
            &mut r,
            Registration::new("Bad", 1, BrickKind::Comb).param_set("w=1", "m")
        ),
        RegistryError::Brick(_)
    ));
    assert!(matches!(
        expect(
            &mut r,
            Registration::new("ok", 0, BrickKind::Comb).param_set("w=1", "m")
        ),
        RegistryError::Brick(_)
    ));
    // Grammar of the params and the module.
    assert!(matches!(
        expect(&mut r, comb("ok").param_set("W=1", "m")),
        RegistryError::Brick(_)
    ));
    assert!(matches!(
        expect(&mut r, comb("ok").param_set("w=1", "not/a/module")),
        RegistryError::Brick(_)
    ));
    // No parameter set, or too many.
    assert!(matches!(
        expect(&mut r, comb("ok")),
        RegistryError::ParamSetCount(_)
    ));
    let mut many = comb("ok");
    for i in 0..=MAX_PARAM_SETS {
        many = many.param_set(&format!("w={i}"), &format!("m{i}"));
    }
    assert!(matches!(
        expect(&mut r, many),
        RegistryError::ParamSetCount(_)
    ));
    // The same params twice.
    assert!(matches!(
        expect(
            &mut r,
            comb("ok").param_set("w=1", "a").param_set("w=1", "b")
        ),
        RegistryError::DuplicateParams(..)
    ));
    // The same brick twice.
    r.register(comb("ok").param_set("w=1", "m1")).unwrap();
    let err = expect(&mut r, comb("ok").param_set("w=2", "m2"));
    assert_eq!(err, RegistryError::DuplicateBrick("ok".to_string()));
    assert!(err.to_string().contains("registered twice"));
    // Nothing but the one good brick is in.
    assert_eq!(r.bricks().count(), 1);
}

#[test]
fn one_module_name_may_not_serve_two_parameter_sets() {
    let mut r = Registry::new();
    // Inside one brick.
    let err = r
        .register(
            comb("rom")
                .param_set("w=1", "rom_w")
                .param_set("w=2", "rom_w"),
        )
        .unwrap_err();
    assert!(matches!(err, RegistryError::DuplicateModule(ref m, _, _) if m == "rom_w"));
    assert!(err.to_string().contains("rom_w"));
    // Across two bricks.
    r.register(comb("one").param_set("w=1", "shared")).unwrap();
    let err = r
        .register(comb("two").param_set("w=1", "shared"))
        .unwrap_err();
    match err {
        RegistryError::DuplicateModule(m, first, second) => {
            assert_eq!(m, "shared");
            assert!(first.starts_with("one "));
            assert!(second.starts_with("two "));
        }
        e => panic!("{e}"),
    }
    assert!(r.get("two").is_none());
}

#[test]
fn invariants_are_declared_for_sequential_bricks_only_and_must_be_sound() {
    let seq = |inv: &[&str]| {
        let mut g = Registration::new("ctr", 1, BrickKind::Seq).param_set("n=3", "ctr_n3");
        for i in inv {
            g = g.invariant(i);
        }
        g
    };
    let mut r = Registry::new();
    // A combinational brick has none to declare.
    let err = r
        .register(comb("add").param_set("w=1", "m").invariant("inv"))
        .unwrap_err();
    assert_eq!(err, RegistryError::InvariantsOnComb("add".to_string()));
    assert!(err.to_string().contains("combinational"));
    // Malformed ones.
    for bad in [
        "",
        "Inv",
        "a//b",
        "a/",
        "/a",
        "1a",
        "a b",
        "a/b/c/d/e",
        "a/../b",
        "proved",
    ] {
        let err = r.register(seq(&[bad])).unwrap_err();
        assert!(
            matches!(err, RegistryError::Invariant(_) | RegistryError::Brick(_)),
            "{bad:?}: {err}"
        );
    }
    // Repeated.
    assert!(matches!(
        r.register(seq(&["inv", "inv"])).unwrap_err(),
        RegistryError::Invariant(_)
    ));
    // Too many.
    let names: Vec<String> = (0..=MAX_INVARIANTS).map(|i| format!("inv{i}")).collect();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    assert!(matches!(
        r.register(seq(&refs)).unwrap_err(),
        RegistryError::Invariant(_)
    ));
    // A sequential brick with none declared is allowed (reset and the step are the claim).
    r.register(seq(&[])).unwrap();
    assert_eq!(r.get("ctr").unwrap().invariants.len(), 0);
}

#[test]
fn lookup_distinguishes_unknown_brick_stale_version_and_unknown_params() {
    let mut r = Registry::new();
    r.register(comb("add").param_set("w=4", "add_w4")).unwrap();
    let (reg, set) = r.lookup("add", 1, "w=4").unwrap();
    assert_eq!((reg.version, set.module.as_str()), (1, "add_w4"));
    assert!(r.lookup("nope", 1, "w=4").is_err());
    let stale = r.lookup("add", 2, "w=4").unwrap_err();
    assert!(stale.to_string().contains("registered at v1"));
    let unknown = r.lookup("add", 1, "w=8").unwrap_err();
    assert!(unknown
        .to_string()
        .contains("not a registered parameter set"));
}

#[test]
fn specs_carry_the_registered_kind_to_the_generator() {
    let mut r = Registry::new();
    r.register(
        Registration::new("ctr", 3, BrickKind::Seq)
            .invariant("inv")
            .param_set("n=3", "a")
            .param_set("n=5", "b"),
    )
    .unwrap();
    let specs = r.specs("ctr");
    assert_eq!(specs.len(), 2);
    assert!(specs
        .iter()
        .all(|s| s.kind == BrickKind::Seq && s.version == 3));
    assert_eq!(specs[0].params, "n=3");
    assert!(r.specs("nope").is_empty());
}

#[test]
fn version_rows_come_from_the_callers_digests_and_are_sorted() {
    let mut r = Registry::new();
    r.register(comb("zed").param_set("w=1", "zed_w1")).unwrap();
    r.register(
        comb("add")
            .param_set("w=2", "add_w2")
            .param_set("w=1", "add_w1"),
    )
    .unwrap();
    let sha = |m: &str| {
        Some(format!(
            "hnlf-sha256:{}",
            format!("{:x}", m.len()).repeat(64)
        ))
    };
    let rows = r.version_rows(&sha).unwrap();
    let keys: Vec<(&str, &str)> = rows
        .iter()
        .map(|r| (r.name.as_str(), r.params.as_str()))
        .collect();
    assert_eq!(keys, [("add", "w=1"), ("add", "w=2"), ("zed", "w=1")]);
    // A module the caller cannot digest is an error, not a skipped row.
    let none = |m: &str| if m == "add_w2" { None } else { sha(m) };
    assert!(matches!(
        r.version_rows(&none).unwrap_err(),
        RegistryError::NoDigest(m) if m == "add_w2"
    ));
    // A digest that is not an HNLF identity is refused.
    let bad = |_: &str| Some("nope".to_string());
    assert!(matches!(
        r.version_rows(&bad).unwrap_err(),
        RegistryError::Brick(_)
    ));
}

#[test]
fn registry_errors_read_as_sentences() {
    for (e, word) in [
        (RegistryError::ParamSetCount("x".into()), "parameter sets"),
        (
            RegistryError::DuplicateParams("x".into(), "w=1".into()),
            "twice",
        ),
        (RegistryError::Invariant("why"), "why"),
        (RegistryError::NoDigest("m".into()), "no module digest"),
    ] {
        assert!(e.to_string().contains(word), "{e}");
    }
}

// ------------------------------------------------------------------- module names --

#[test]
fn module_names_are_checked_for_purity_grammar_and_injectivity() {
    let ok = |p: &str| format!("rom_{}", p.replace(['=', ';', ':'], "_"));
    let names = check_module_names(&["w=1", "w=2"], &ok).unwrap();
    assert_eq!(names, ["rom_w_1", "rom_w_2"]);

    // Collision: the data is not in the name.
    let lossy = |p: &str| {
        format!(
            "rom_{}",
            p.split(';').next().unwrap_or("").replace('=', "_")
        )
    };
    let err = check_module_names(&["w=1;d=a", "w=1;d=b"], &lossy).unwrap_err();
    assert!(matches!(err, NameError::Collision(ref a, ref b, ref m)
        if a == "w=1;d=a" && b == "w=1;d=b" && m == "rom_w_1"));

    // Grammar: the name is a netlist identifier.
    let slashy = |p: &str| format!("rom/{p}");
    assert!(matches!(
        check_module_names(&["w=1"], &slashy).unwrap_err(),
        NameError::Grammar(..)
    ));

    // Purity: a name that changes between calls.
    let counter = std::cell::Cell::new(0u32);
    let impure = |_: &str| {
        counter.set(counter.get() + 1);
        format!("m{}", counter.get())
    };
    assert!(matches!(
        check_module_names(&["w=1"], &impure).unwrap_err(),
        NameError::NotPure(_)
    ));

    // A parameter set listed twice is a mistake of the caller, not a collision.
    assert!(matches!(
        check_module_names(&["w=1", "w=1"], &ok).unwrap_err(),
        NameError::DuplicateParams(_)
    ));
}

#[test]
fn name_errors_read_as_sentences() {
    let ok = |p: &str| p.replace(['=', ';'], "_");
    for e in [
        check_module_names(&["w=1", "w=1"], &ok).unwrap_err(),
        check_module_names(&["w=1"], &|_: &str| "bad name".to_string()).unwrap_err(),
        check_module_names(&["a=1", "a_1"], &|p: &str| {
            p.chars().next().unwrap().to_string() + "m"
        })
        .unwrap_err(),
    ] {
        assert!(!e.to_string().is_empty());
    }
    assert!(NameError::NotPure("w=1".into())
        .to_string()
        .contains("differs"));
}

#[test]
fn the_module_name_grammar_is_a_netlist_identifier() {
    for good in ["a", "_a", "regfile_16x4_r1w2", "A1"] {
        assert!(module_name_grammar(good).is_ok(), "{good}");
    }
    for bad in [
        "",
        "1a",
        "a-b",
        "a.b",
        "a/b",
        "a b",
        "a\0",
        "\u{fc}",
        &"a".repeat(257),
        "proved",
    ] {
        assert!(module_name_grammar(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn a_collision_across_the_pair_separator_is_rejected() {
    // `a=x1;b=2` and `a=x1b2` both slug to `ax1b2`: the `;` is dropped like any punctuation.
    assert_eq!(
        hw_proof::brick::slug("a=x1;b=2").unwrap(),
        hw_proof::brick::slug("a=x1b2").unwrap()
    );
    let mut r = Registry::new();
    let err = r
        .register(
            comb("toy")
                .param_set("a=x1;b=2", "m1")
                .param_set("a=x1b2", "m2"),
        )
        .unwrap_err();
    assert!(matches!(err, RegistryError::SlugCollision(..)));
}

#[test]
fn a_hashed_slug_can_collide_with_a_literal_one() {
    // Search for a long params string whose 12-digit hash, read as `<letter><rest>`, is the
    // literal slug of another valid params string.
    let long_key = "k".repeat(41);
    let mut found = None;
    for n in 0..5000u32 {
        let long = format!("{long_key}={n}");
        let hashed = hw_proof::brick::slug(&long).unwrap();
        assert_eq!(hashed.len(), 12);
        let literal = format!("{}={}", &hashed[..1], &hashed[1..]);
        if hashed.as_bytes()[0].is_ascii_lowercase()
            && hw_proof::brick::params_grammar(&literal).is_ok()
            && hw_proof::brick::slug(&literal).unwrap() == hashed
        {
            found = Some((long, literal));
            break;
        }
    }
    let (long, literal) = found.expect("a collision exists in the first 5000 candidates");
    let mut r = Registry::new();
    let err = r
        .register(comb("toy").param_set(&long, "m1").param_set(&literal, "m2"))
        .unwrap_err();
    assert!(matches!(err, RegistryError::SlugCollision(..)), "{err}");
}

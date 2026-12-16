//! The independence tests (ING05 2.7): the source scan, the manifest scan and the file list, on
//! planted text; then on the real tree.

mod common;
use brick_models::models::ripple_adder::FILES;
use brick_proofs::independence::*;
use common::*;

#[test]
fn the_scan_sees_code_and_ignores_comments_and_literals() {
    // prose in comments and strings may name the builder
    assert!(builder_names("// NetlistBuilder\n/// hnl_builder\n//! hnl_bricks_comb").is_empty());
    assert!(
        builder_names("/* NetlistBuilder /* nested hnl_builder */ still comment */ fn f() {}")
            .is_empty()
    );
    assert!(builder_names("let s = \"hnl_builder::NetlistBuilder\";").is_empty());
    assert!(builder_names("let s = \"an escaped \\\" quote NetlistBuilder\";").is_empty());
    assert!(
        builder_names("let s = r#\"NetlistBuilder \" still raw\"#; let t = r\"hnl_builder\";")
            .is_empty()
    );
    assert!(builder_names("let c = '\\''; let d = 'x';").is_empty());
    // but code may not
    assert_eq!(
        builder_names("use hnl_builder::NetlistBuilder;"),
        ["NetlistBuilder", "hnl_builder"]
    );
    assert_eq!(
        builder_names("hnl_bricks_comb::ripple_adder(b)"),
        ["hnl_bricks_comb"]
    );
    assert_eq!(
        builder_names("hnl_bricks_io::x(); hnl_bricks_io::y();"),
        ["hnl_bricks_io"]
    );
    // a lifetime is not a character literal that swallows code
    assert_eq!(
        builder_names("fn f<'a>(x: &'a u8) { NetlistBuilder::new() }"),
        ["NetlistBuilder"]
    );
    // code after a comment on the same line
    assert_eq!(
        builder_names("let x = 1; // c\nNetlistBuilder"),
        ["NetlistBuilder"]
    );
    // an identifier that merely contains a name is not that name
    assert!(builder_names("let my_hnl_builder_x = 1; struct NetlistBuilderLike;").is_empty());
    // an unterminated comment or string is read to the end, never a panic
    assert!(builder_names("/* NetlistBuilder").is_empty());
    assert!(builder_names("\"NetlistBuilder").is_empty());
    assert!(builder_names("r#\"NetlistBuilder").is_empty());
    assert!(builder_names("").is_empty());
    assert!(builder_names("'").is_empty());
    assert!(builder_names("\"\\").is_empty());
    // `r` as the end of an identifier is not a raw string
    assert_eq!(
        builder_names("for\"x\"; NetlistBuilder"),
        ["NetlistBuilder"]
    );
}

#[test]
fn the_names_and_crates() {
    assert!(is_builder_crate("hnl-builder") && is_builder_crate("hnl-bricks-bus"));
    assert!(!is_builder_crate("hnl-flat") && !is_builder_crate("brick-models"));
    assert!(is_builder_ident("hnl_bricks_mem") && !is_builder_ident("hnl_flat"));
}

#[test]
fn imports_of_other_model_files() {
    let t = "use crate::models::common::pack;\nuse super::helper::x;\nuse crate::models::self_check;\n// use crate::models::ignored;\nuse super::super;\nuse crate::models::{d, e::f};";
    let got: Vec<String> = model_imports(t).into_iter().collect();
    assert_eq!(
        got,
        ["common.rs", "d.rs", "e.rs", "helper.rs", "self_check.rs"]
    );
    assert!(model_imports("").is_empty());
}

#[test]
fn the_file_list_must_be_the_import_set() {
    let own = "a.rs";
    let f = |n: &str, t: &str| (n.to_string(), t.to_string());
    assert_eq!(check_file_list(own, &[f("a.rs", "")]), Ok(()));
    assert_eq!(
        check_file_list(own, &[f("a.rs", "use crate::models::b::x;"), f("b.rs", "")]),
        Ok(())
    );
    assert_eq!(
        check_file_list(own, &[f("b.rs", "")]),
        Err(FileListError::OwnFileMissing("a.rs".into()))
    );
    assert_eq!(
        check_file_list(own, &[f("a.rs", "use crate::models::b::x;")]),
        Err(FileListError::NotCovered("b.rs".into()))
    );
    assert_eq!(
        check_file_list(own, &[f("a.rs", ""), f("b.rs", "")]),
        Err(FileListError::NotImported("b.rs".into()))
    );
}

#[test]
fn manifests_are_read_in_every_dependency_table() {
    let m = r#"
[package]
name = "x"
[dependencies]
a = { path = "../a" }   # a comment
"b" = "1"
[dev-dependencies]
c = { path = "../c" }
[build-dependencies]
d = "1"
[target.'cfg(unix)'.dependencies]
e = "1"
[dependencies.f]
path = "../f"
[features]
default = []
[[bin]]
name = "not-a-dep"
"#;
    let got: Vec<String> = manifest_deps(m).unwrap().into_iter().collect();
    assert_eq!(got, ["a", "b", "c", "d", "e", "f"]);
    assert!(manifest_deps("").unwrap().is_empty());
    // malformed text fails closed
    assert!(manifest_deps("[dependencies\na = 1").is_err());
    assert!(manifest_deps("[dependencies]\njust a line").is_err());
    assert!(manifest_deps("[dependencies]\n = 1").is_err());
}

#[test]
fn an_edge_either_way_is_found() {
    let ok = "[dependencies]\nhw-proof = { path = \"../hw-proof\" }\n";
    assert_eq!(check_edges(ok, &[]).unwrap(), []);
    let bad = format!(
        "{ok}hnl-bricks-comb = {{ path = \"../x\" }}\n[dev-dependencies]\nhnl-builder = \"1\"\n"
    );
    let e = check_edges(&bad, &[]).unwrap();
    assert_eq!(e.len(), 2);
    assert_eq!(e[0].from, "brick-models");
    let builders = vec![
        (
            "hnl-builder".to_string(),
            "[dependencies]\nbrick-models = \"1\"\n".to_string(),
        ),
        (
            "hnl-bricks-mem".to_string(),
            "[dependencies]\nhnl-builder = \"1\"\n".to_string(),
        ),
    ];
    let e = check_edges(ok, &builders).unwrap();
    assert_eq!(
        e,
        [Edge {
            from: "hnl-builder".into(),
            to: "brick-models".into()
        }]
    );
    assert!(check_edges("[dependencies\n", &[]).is_err());
    assert!(check_edges(ok, &[("x".to_string(), "[dependencies\n".to_string())]).is_err());
}

#[test]
fn the_real_tree_is_independent() {
    // the real manifests
    let ctx = real_ctx();
    assert_eq!(brick_proofs::conform::manifest_edges(&ctx).unwrap(), []);
    // the real model files name no builder, and import nothing else
    for (name, text) in FILES {
        assert!(builder_names(text).is_empty(), "{name}");
        assert!(model_imports(text).is_empty(), "{name}");
    }
    // every model file in the directory is listed by some brick (no orphan model)
    let dir = packages_root().join("brick-models/src/models");
    let mut on_disk: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n != "mod.rs")
        .collect();
    on_disk.sort();
    let mut listed: Vec<String> = FILES.iter().map(|(n, _)| n.to_string()).collect();
    listed.sort();
    assert_eq!(on_disk, listed);
}

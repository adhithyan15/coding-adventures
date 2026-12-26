//! The independence tests (ING05 2.7): the source scan, the manifest scan and the file list, on
//! planted text; then on the real tree.

mod common;
use brick_models::models::{
    cbus4, clock_enable_div, gpio, input_sync, mmio_decoder, port_decoder, port_latch, read_reg,
    reset_sync, ripple_adder, rom_image, timer, vga_timing,
};

/// Every model file of every registered brick.
fn model_files() -> Vec<(&'static str, &'static str)> {
    gpio::FILES
        .iter()
        .chain(cbus4::FILES.iter())
        .chain(input_sync::FILES.iter())
        .chain(port_latch::FILES.iter())
        // both decoders list table_decode.rs, which they import
        .chain(mmio_decoder::FILES.iter())
        .chain(port_decoder::FILES.iter().take(1))
        .chain(read_reg::FILES.iter())
        .chain(reset_sync::FILES.iter())
        .chain(clock_enable_div::FILES.iter())
        .chain(timer::FILES.iter())
        .chain(ripple_adder::FILES.iter())
        // rom_image lists rom_model.rs, which it imports
        .chain(rom_image::FILES.iter())
        .chain(vga_timing::FILES.iter())
        .copied()
        .collect()
}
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
    for (name, text) in model_files() {
        assert!(builder_names(text).is_empty(), "{name}");
        let imports: Vec<String> = model_imports(text).into_iter().collect();
        match name {
            "rom_image.rs" => assert_eq!(imports, ["rom_model.rs"]),
            "mmio_decoder.rs" | "port_decoder.rs" => assert_eq!(imports, ["table_decode.rs"]),
            _ => assert!(imports.is_empty(), "{name}: {imports:?}"),
        }
    }
    // every model file in the directory is listed by some brick (no orphan model)
    let dir = packages_root().join("brick-models/src/models");
    let mut on_disk: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n != "mod.rs")
        .collect();
    on_disk.sort();
    let mut listed: Vec<String> = model_files().iter().map(|(n, _)| n.to_string()).collect();
    listed.sort();
    assert_eq!(on_disk, listed);
}

// ============================================================ the review round (K3 fixes) ==

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn forward(manifest: &str) -> Vec<Edge> {
    check_edges(manifest, &[]).unwrap()
}

fn builders_of(manifest: &str) -> Vec<Edge> {
    check_edges(
        "[dependencies]\n",
        &[("hnl-bricks-x".to_string(), manifest.to_string())],
    )
    .unwrap()
}

// ------------------------------------------------------------------------ should-fix 4 --

#[test]
fn fix_4_a_renamed_dependency_is_known_by_its_package() {
    // inline table, detail table and dotted key: the key is innocent, the package is not
    for m in [
        "[dependencies]\nfoo = { package = \"hnl-builder\", version = \"1\" }\n",
        "[dependencies.foo]\npackage = \"hnl-bricks-comb\"\nversion = \"1\"\n",
        "[dependencies]\nfoo.package = \"hnl-builder\"\n",
        "[dev-dependencies]\nfoo = { version = \"1\", package = 'hnl-bricks-mem' }\n",
        "[target.'cfg(unix)'.dependencies]\nfoo = { package = \"hnl-builder\" }\n",
        "[target.'cfg(target_os = \"linux\")'.build-dependencies]\nfoo = { package = \"hnl-builder\" }\n",
        "[target.x86_64-unknown-linux-gnu.dev-dependencies.foo]\npackage = \"hnl-builder\"\n",
    ] {
        assert_eq!(forward(m).len(), 1, "{m}");
    }
    // and the reverse edge: a builder that depends on brick-models under another key
    assert_eq!(
        builders_of("[dependencies]\nm = { package = \"brick-models\" }\n").len(),
        1
    );
}

#[test]
fn fix_4_a_path_names_the_crate_whatever_the_key() {
    for m in [
        "[dependencies]\nfoo = { path = \"../hnl-builder\" }\n",
        "[dependencies]\nfoo = { path = \"../../packages/rust/hnl-bricks-bus/\" }\n",
        "[dependencies.foo]\npath = \"../hnl-bricks-io\"\n",
        "[dependencies]\nfoo.path = \"../hnl-builder\"\n",
    ] {
        assert_eq!(forward(m).len(), 1, "{m}");
    }
    assert_eq!(
        builders_of("[dependencies]\nm = { path = \"../brick-models\" }\n").len(),
        1
    );
}

#[test]
fn fix_4_dotted_and_top_level_forms_are_dependencies() {
    for m in [
        "dependencies.hnl-builder = \"1\"\n",
        "dependencies.foo = { package = \"hnl-builder\" }\n",
        "dependencies = { foo = { package = \"hnl-builder\" } }\n",
        "dev-dependencies.hnl-bricks-comb.path = \"../x\"\n",
        "[dependencies]\nhnl-builder.workspace = true\n",
        "build-dependencies.foo.package = \"hnl-builder\"\n",
        "target.'cfg(unix)'.dependencies.hnl-builder = \"1\"\n",
    ] {
        assert_eq!(forward(m).len(), 1, "{m}");
    }
    // not a dependency: a key that only looks like one
    assert!(forward("[package.metadata.dependencies]\nhnl-builder = \"1\"\n").is_empty());
    assert!(forward("[features]\nhnl-builder = []\n").is_empty());
    // a `#` inside a string is not a comment
    assert_eq!(
        forward("[dependencies]\nfoo = { package = \"hnl-builder\" } # c\n").len(),
        1
    );
    let m = parse_manifest("[package]\nname = \"x#y\"\n[dependencies]\na = \"1\"\n").unwrap();
    assert_eq!(m.name.as_deref(), Some("x#y"));
    // malformed text fails closed
    assert!(parse_manifest("dependencies = { foo }\n").is_err());
    assert!(parse_manifest("dependencies = nope\n").is_err());
    assert!(parse_manifest("[dependencies]\n\"\" = 1\n").is_err());
    assert!(parse_manifest("[a..b]\n").is_err());
}

fn memory(files: &[(&str, &str)]) -> impl Fn(&Path) -> Result<Option<String>, String> {
    let map: BTreeMap<PathBuf, String> = files
        .iter()
        .map(|(p, t)| (PathBuf::from(p), t.to_string()))
        .collect();
    move |p: &Path| Ok(map.get(p).cloned())
}

#[test]
fn fix_4_path_dependencies_are_followed_transitively() {
    let read = memory(&[
        (
            "p/brick-models/Cargo.toml",
            "[package]\nname = \"brick-models\"\n[dependencies]\nmid = { path = \"../mid\" }\n",
        ),
        (
            "p/mid/Cargo.toml",
            "[package]\nname = \"mid\"\n[dependencies]\ndeep = { path = \"../deep\" }\n[dev-dependencies]\nhnl-builder = \"1\"\n",
        ),
        (
            "p/deep/Cargo.toml",
            "[package]\nname = \"deep\"\n[dependencies]\nsneaky = { path = \"../hnl-bricks-comb\" }\n",
        ),
        ("p/hnl-bricks-comb/Cargo.toml", "[package]\nname = \"hnl-bricks-comb\"\n"),
    ]);
    let names = reachable(Path::new("p/brick-models"), Path::new("p"), &read).unwrap();
    assert!(names.contains("hnl-bricks-comb") && names.contains("deep") && names.contains("mid"));
    // the dev-dependency of a crate below the root is not built for a dependent: not reachable
    assert!(!names.contains("hnl-builder"));
    // the direct check, which does not follow paths, sees none of it
    assert!(forward("[dependencies]\nmid = { path = \"../mid\" }\n").is_empty());
    // a crate whose own package name is a builder is reached even if no key says so
    let read = memory(&[
        (
            "p/a/Cargo.toml",
            "[package]\nname = \"a\"\n[dependencies]\nz = { path = \"../z\" }\n",
        ),
        ("p/z/Cargo.toml", "[package]\nname = \"hnl-builder\"\n"),
    ]);
    assert!(reachable(Path::new("p/a"), Path::new("p"), &read)
        .unwrap()
        .contains("hnl-builder"));
    // a cycle terminates; `..` segments collapse so a cycle through them is one crate
    let read = memory(&[
        (
            "p/a/Cargo.toml",
            "[package]\nname = \"a\"\n[dependencies]\nb = { path = \"../b\" }\n",
        ),
        (
            "p/b/Cargo.toml",
            "[package]\nname = \"b\"\n[dependencies]\na = { path = \"../a/./\" }\n",
        ),
    ]);
    let both = reachable(Path::new("p/a"), Path::new("p"), &read).unwrap();
    assert_eq!(both.into_iter().collect::<Vec<_>>(), ["a", "b"]);
    // workspace = true resolves through [workspace.dependencies] of the workspace manifest
    let read = memory(&[
        (
            "p/Cargo.toml",
            "[workspace.dependencies]\nshared = { path = \"hnl-builder\" }\n",
        ),
        (
            "p/a/Cargo.toml",
            "[package]\nname = \"a\"\n[dependencies]\nshared.workspace = true\n",
        ),
        (
            "p/hnl-builder/Cargo.toml",
            "[package]\nname = \"hnl-builder\"\n",
        ),
    ]);
    assert!(reachable(Path::new("p/a"), Path::new("p"), &read)
        .unwrap()
        .contains("hnl-builder"));
    // an unreadable manifest is an error, never skipped
    let bad = |_: &Path| -> Result<Option<String>, String> { Err("unreadable".to_string()) };
    assert!(reachable(Path::new("p/a"), Path::new("p"), &bad).is_err());
    // too many crates
    let many = |p: &Path| -> Result<Option<String>, String> {
        let n: usize = p
            .parent()
            .and_then(|d| d.file_name())
            .and_then(|s| s.to_str())
            .and_then(|s| s.strip_prefix('c'))
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        Ok(Some(format!(
            "[dependencies]\nx = {{ path = \"../c{}\" }}\ny = {{ path = \"../c{}\" }}\n",
            n + 1,
            n + 2
        )))
    };
    assert!(reachable(Path::new("p/c0"), Path::new("p"), &many)
        .unwrap_err()
        .contains("more than"));
}

#[test]
fn fix_4_the_real_tree_walk_and_a_new_builder_family() {
    // Real tree: no edge either way, with path dependencies followed.
    let ctx = real_ctx();
    assert_eq!(brick_proofs::conform::manifest_edges(&ctx).unwrap(), []);
    // A scratch packages root: brick-models -> mid -> hnl-builder (two hops), and a builder family
    // the old fixed list did not know (`hnl-bricks-newfamily`) that depends on brick-models.
    let pk = Scratch::new("pk4");
    let w = |rel: &str, text: &str| {
        let p = pk.path().join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    };
    w(
        "brick-models/Cargo.toml",
        "[package]\nname = \"brick-models\"\n[dependencies]\nmid = { path = \"../mid\" }\n",
    );
    w(
        "mid/Cargo.toml",
        "[package]\nname = \"mid\"\n[dependencies]\nhnl-builder = { path = \"../hnl-builder\" }\n",
    );
    w(
        "hnl-builder/Cargo.toml",
        "[package]\nname = \"hnl-builder\"\n",
    );
    w(
        "hnl-bricks-newfamily/Cargo.toml",
        "[package]\nname = \"hnl-bricks-newfamily\"\n[dependencies]\nm = { package = \"brick-models\" }\n",
    );
    let mut ctx = real_ctx();
    ctx.packages_root = pk.path().to_path_buf();
    let edges = brick_proofs::conform::manifest_edges(&ctx).unwrap();
    let pairs: Vec<(&str, &str)> = edges
        .iter()
        .map(|e| (e.from.as_str(), e.to.as_str()))
        .collect();
    assert!(
        pairs.contains(&("brick-models", "hnl-builder")),
        "{pairs:?}"
    );
    assert!(
        pairs.contains(&("hnl-bricks-newfamily", "brick-models")),
        "{pairs:?}"
    );
}

// ------------------------------------------------------------------------ should-fix 5 --

#[test]
fn fix_5_every_way_to_hide_an_import_is_named() {
    let bad = |t: &str| {
        let h = hidden_imports("a.rs", t);
        assert!(!h.is_empty(), "not found: {t}");
    };
    bad("#[path = \"../../hnl-builder/src/lib.rs\"]\nmod b;");
    bad("#![path = \"x.rs\"]");
    bad("#[cfg_attr(unix, path = \"x.rs\")]\nmod b { }");
    bad("include!(\"x.rs\");");
    bad("const T: &str = include_str!(\"../../hnl-builder/src/lib.rs\");");
    bad("const T: &[u8] = include_bytes!(\"a.rs\");");
    bad("const T: &str = include_str!(concat!(\"a\", \".rs\"));");
    bad("const T: &str = include_str!(\"b.rs\");");
    bad("extern crate hnl_builder;");
    bad("mod other;");
    bad("pub mod other ;");
    bad("use crate as c;");
    bad("use crate::{models::b};");
    bad("use crate::models as m;");
    bad("use crate::models;");
    bad("use crate::models::*;");
    bad("use crate::models::{self};");
    bad("use crate::models::{b, *};");
    bad("use crate::models::{b::{c}};");
    bad("use crate::FILES;");
    bad("use crate :: other :: thing;");
    bad("use super::*;");
    bad("use super::super::x;");
    bad("use super as s;");
    bad("use super::{self};");
    // what is allowed
    let ok = |t: &str| {
        let h = hidden_imports("a.rs", t);
        assert!(h.is_empty(), "{t}: {h:?}");
    };
    ok("pub const FILES: &[(&str, &str)] = &[(\"a.rs\", include_str!(\"a.rs\"))];");
    ok("use crate::models::b::x;\nuse super::c::y;\nuse crate::models::{d, e::f};");
    ok("pub(crate) fn f() {}\npub(super) fn g() {}");
    ok("mod inline { fn h() {} }");
    ok("// use crate::models::*;\nlet s = \"extern crate x; #[path]\";");
    // the lexer lost track of nothing
    ok("");
    assert_eq!(hidden_imports("a.rs", "use super::*;").len(), 1);
}

#[test]
fn fix_5_byte_and_c_string_prefixes_are_lexed() {
    // `br#"..."#` holds a quote and then real code: the lexer must close the string at `"#`
    // and see the builder after it (before the fix the second quote opened a "string" that
    // swallowed the code, hiding the builder from the scan)
    assert_eq!(
        builder_names("let s = br#\"a \" x\"#; hnl_builder::run();"),
        ["hnl_builder"]
    );
    assert_eq!(
        builder_names("let s = br##\"a \"# NetlistBuilder\"##; hnl_bricks_comb::f();"),
        ["hnl_bricks_comb"]
    );
    // the name inside the byte string is not code
    assert!(builder_names("let s = br#\"hnl_builder\"#;").is_empty());
    assert!(builder_names("let s = b\"hnl_builder\";").is_empty());
    assert!(builder_names("let s = b\"a\\\" hnl_builder\";").is_empty());
    assert!(builder_names("let s = cr\"hnl_builder\"; let t = c\"NetlistBuilder\";").is_empty());
    // a byte char holding a quote is a char, not a string start
    assert_eq!(
        builder_names("let q = b'\"'; hnl_builder::x();"),
        ["hnl_builder"]
    );
    // `r` after another letter is still part of a name
    assert_eq!(
        builder_names("for\"x\"; NetlistBuilder"),
        ["NetlistBuilder"]
    );
    assert_eq!(
        builder_names("abr\"x\"; NetlistBuilder"),
        ["NetlistBuilder"]
    );
}

#[test]
fn fix_5_the_worked_models_hide_nothing_and_a_brick_file_defines_none() {
    for (name, text) in model_files() {
        assert!(hidden_imports(name, text).is_empty(), "{name}");
    }
    let brick = std::fs::read_to_string(program_dir().join("src/bricks/ripple_adder.rs")).unwrap();
    assert!(brick_source_problems("ripple_adder", &brick).is_empty());
}

// ============================================================ the second review round ==

#[test]
fn b1_a_builder_file_names_its_model_and_defines_none() {
    let uses = "use brick_models::models::adder::{native, AdderModel};\n";
    let problems = |t: &str| brick_source_problems("adder", &format!("{uses}{t}"));
    assert!(problems("fn f(c: C) { c.with_native(native(4)); }").is_empty());
    assert!(brick_source_problems("adder", "use brick_models::models::adder::native;").is_empty());
    for bad in [
        "impl hw_proof::Spec for Fake {}",
        "impl Spec for Fake {}",
        "fn f(c: C) { let nat = |io| g(io); c.with_native(nat); }",
        "fn f(c: C) { c.with_native(|io| g(io)); }",
        "fn f(c: C) { c.with_native(helper(4)); }",
        "fn f(c: C) { c.with_native(&native); }",
        "fn f(c: C) { c.with_native(); }",
        "fn f(x: SpecIo) {}",
        "fn f(x: SpecOut) {}",
        "fn f(x: NativeIo) {}",
        "fn f(x: NativeOut) {}",
        "fn f<D: BvDomain>() {}",
        "fn f<P: Pred>() {}",
        "macro_rules! m { () => {} }",
        "macro m() {}",
        "fn f() { let x = $y; }",
        "mod m {}",
        "mod m;",
        "extern crate x;",
        "#[path = \"x.rs\"] fn f() {}",
        "#![path = \"x.rs\"]",
        "include!(\"x\");",
        "const T: &str = include_str!(\"x\");",
        "const T: &[u8] = include_bytes!(\"x\");",
    ] {
        assert!(!problems(bad).is_empty(), "not refused: {bad}");
    }
    // the model must come from brick_models::models::<own>, not another module or crate
    assert!(!brick_source_problems("adder", "use brick_models::models::other::native;").is_empty());
    assert!(!brick_source_problems("adder", "use crate::models::adder::native;").is_empty());
    // a name inside a comment or a string is not a use
    assert!(problems("// impl Spec for X\nconst S: &str = \"mod x; macro_rules!\";").is_empty());
}

#[test]
fn s2_a_macro_can_not_hide_an_import() {
    for t in [
        "macro_rules! m { () => { use super::*; } }",
        "macro m() {}",
        "fn f() { m!($x); }",
    ] {
        let h = hidden_imports("a.rs", t);
        assert!(h.iter().any(|m| m.contains("macro")), "{t}: {h:?}");
    }
    // the carve-out stays: the one include_str! of the file's own name
    assert!(hidden_imports("a.rs", "const F: &str = include_str!(\"a.rs\");").is_empty());
}

#[test]
fn s3_a_manifest_this_reader_cannot_read_is_refused_not_guessed() {
    // a backslash escape can spell a key or a value; a multi-line string can hold a table header
    for m in [
        "[dependencies]\n\"hnl-b\\u0075ilder\" = \"1\"\n",
        "[dependencies]\nfoo = { package = \"hnl-b\\u0075ilder\" }\n",
        "[package]\ndescription = \"\"\"\n[dependencies]\nhnl-builder = \"1\"\n\"\"\"\n",
        "[package]\ndescription = '''\nx\n'''\n",
    ] {
        assert!(parse_manifest(m).is_err(), "{m}");
        assert!(check_edges(m, &[]).is_err(), "{m}");
    }
    // a backslash in a path is refused too (the review's Windows-separator evasion)
    assert!(parse_manifest("[dependencies]\nfoo = { path = '..\\\\hnl-builder' }\n").is_err());
}

#[test]
fn s3_a_path_dependency_without_a_manifest_is_an_error() {
    let read = memory(&[(
        "p/a/Cargo.toml",
        "[package]\nname = \"a\"\n[dependencies]\ngone = { path = \"../gone\" }\n",
    )]);
    let e = reachable(Path::new("p/a"), Path::new("p"), &read).unwrap_err();
    assert!(e.contains("has no Cargo.toml"), "{e}");
    // the root itself too
    assert!(reachable(Path::new("p/none"), Path::new("p"), &read).is_err());
}

#[test]
fn s3_workspace_dependencies_resolve_against_the_packages_root_only() {
    // a crate that declares its own [workspace] would make `workspace = true` mean something else
    let read = memory(&[
        (
            "p/a/Cargo.toml",
            "[package]\nname = \"a\"\n[workspace]\n[workspace.dependencies]\nshared = { path = \"../x\" }\n[dependencies]\nshared.workspace = true\n",
        ),
        ("p/x/Cargo.toml", "[package]\nname = \"x\"\n"),
    ]);
    let e = reachable(Path::new("p/a"), Path::new("p"), &read).unwrap_err();
    assert!(e.contains("declares a [workspace]"), "{e}");
    // two spellings of a workspace table
    for m in [
        "[workspace]\n",
        "workspace.members = []\n",
        "[workspace.dependencies]\n",
    ] {
        assert!(parse_manifest(m).unwrap().has_workspace, "{m}");
    }
    assert!(
        !parse_manifest("[dependencies]\nworkspace = { path = \"x\" }\n")
            .unwrap()
            .has_workspace
    );
    // the packages root itself may have one
    let read = memory(&[
        (
            "p/Cargo.toml",
            "[workspace]\nmembers = [\"a\"]\n[workspace.dependencies]\nshared = { path = \"x\" }\n",
        ),
        (
            "p/a/Cargo.toml",
            "[package]\nname = \"a\"\n[dependencies]\nshared.workspace = true\n",
        ),
        ("p/x/Cargo.toml", "[package]\nname = \"x\"\n"),
    ]);
    let names = reachable(Path::new("p/a"), Path::new("p"), &read).unwrap();
    assert!(names.contains("x") && names.contains("shared"));
}

#[test]
fn l2_a_path_that_leaves_the_packages_root_is_refused() {
    let dep = |p: &str| {
        memory(&[
            (
                "p/a/Cargo.toml",
                &format!("[package]\nname = \"a\"\n[dependencies]\nz = {{ path = \"{p}\" }}\n"),
            ),
            ("/etc/Cargo.toml", "[package]\nname = \"z\"\n"),
            ("q/z/Cargo.toml", "[package]\nname = \"z\"\n"),
        ])
    };
    for p in ["/etc", "../../q/z", "../../../../etc", "../.."] {
        let e = reachable(Path::new("p/a"), Path::new("p"), &dep(p)).unwrap_err();
        assert!(
            e.contains("absolute") || e.contains("not under the packages root"),
            "{p}: {e}"
        );
    }
    let e = reachable(Path::new("p/a"), Path::new("p"), &dep("/etc")).unwrap_err();
    assert!(e.contains("absolute"), "{e}");
    // a root outside the packages root is refused as well
    let e = reachable(Path::new("q/z"), Path::new("p"), &dep("../b")).unwrap_err();
    assert!(e.contains("not under"), "{e}");
}

#[test]
fn l1_the_queue_is_bounded_by_the_crate_limit() {
    // one crate with a thousand distinct path dependencies: refused once the limit is passed,
    // before a thousand entries are held, and a repeated dependency is queued once
    let mut m = String::from("[package]\nname = \"a\"\n[dependencies]\n");
    for i in 0..1000 {
        m.push_str(&format!("d{i} = {{ path = \"../d{i}\" }}\n"));
    }
    let big = m.clone();
    let read = move |p: &Path| -> Result<Option<String>, String> {
        if p == Path::new("p/a/Cargo.toml") {
            Ok(Some(big.clone()))
        } else {
            Ok(Some("[package]\nname = \"leaf\"\n".to_string()))
        }
    };
    let e = reachable(Path::new("p/a"), Path::new("p"), &read).unwrap_err();
    assert!(e.contains("more than"), "{e}");
    // the same dependency a thousand times is one crate
    let mut dup = String::from("[package]\nname = \"a\"\n[dependencies]\n");
    for i in 0..1000 {
        dup.push_str(&format!("k{i} = {{ path = \"../same\" }}\n"));
    }
    let read = move |p: &Path| -> Result<Option<String>, String> {
        if p == Path::new("p/a/Cargo.toml") {
            Ok(Some(dup.clone()))
        } else {
            Ok(Some("[package]\nname = \"same\"\n".to_string()))
        }
    };
    assert!(reachable(Path::new("p/a"), Path::new("p"), &read).is_ok());
}

#[test]
fn i6_unclosed_groups_are_not_scanned_to_the_end_each_time() {
    // Unclosed `crate::models::{` groups and unclosed `#[` attributes: each
    // must be reported once, and the scan must stay linear.  A rescan to the
    // end of the text from every opener is quadratic.  The cost is compared
    // with itself at two sizes (see `assert_scan_is_linear`), not against a
    // wall clock.
    for unit in ["use crate::models::{a ", "#[a "] {
        let h = hidden_imports("a.rs", &unit.repeat(100_000));
        assert!(
            h.iter().any(|m| m.contains("does not close")),
            "{unit}: {h:?}"
        );
        assert_scan_is_linear(unit, |text| {
            hidden_imports("a.rs", text);
        });
    }
    // a group that does close is still fine
    assert!(hidden_imports("a.rs", "use crate::models::{a, b};").is_empty());
}

#[test]
fn r4_an_inline_table_outside_the_dependencies_can_not_hide_a_key() {
    use brick_proofs::independence::manifest_layout_problems;
    let good = "[package]\nname = \"x\"\n[dependencies]\na = { path = \"../a\" }\n";
    assert!(manifest_layout_problems(good).is_empty());
    for bad in [
        "package = { name = \"x\", build = \"b.rs\" }\n",
        "[package]\nmetadata = { build = 1 }\n",
        "[lints]\nrust = { unsafe_code = \"allow\" }\n",
    ] {
        let p = manifest_layout_problems(bad);
        assert!(p.iter().any(|m| m.contains("inline table")), "{bad}: {p:?}");
    }
}

#[test]
fn r4_an_unterminated_use_is_one_finding_and_no_rescan() {
    // 1 000 000 `use` with no `;` anywhere: exactly one finding.
    let p = brick_source_problems("ripple_adder", &"use a ".repeat(1_000_000));
    assert_eq!(
        p.iter().filter(|m| m.contains("does not end")).count(),
        1,
        "{p:?}"
    );
    // ...and no rescan from each `use`, which would be quadratic.
    assert_scan_is_linear("use a ", |text| {
        brick_source_problems("ripple_adder", text);
    });
}

/// Assert that `scan` does work linear in its input, by comparing its cost
/// with itself at two sizes rather than against a wall clock.
///
/// ## Why not `elapsed() < 3 s`
///
/// A fixed bound measures the CI runner, not the algorithm.  In a debug build
/// on a busy macOS runner the linear scan of 1 000 000 `use a ` took 3.002 s
/// and failed a 3 s bound.  No single bound is both loose enough for the
/// slowest runner and tight enough to catch a quadratic scan (lesson
/// `a-wall-clock-bound-in-a-debug-build-test-cannot-separate-linear`).
///
/// ## What is measured instead
///
/// `unit` is repeated `SMALL` and `8 * SMALL` times.  Each size is timed
/// `RUNS` times and the fastest run is kept, which filters out a run that
/// happened to be descheduled.  Then:
///
/// | the scan is...         | big / small cost |
/// |------------------------|------------------|
/// | linear                 | about 8          |
/// | quadratic (a rescan)   | about 64         |
///
/// The bound of 32 sits between the two, and the runner's speed cancels out
/// of the ratio.  `SMALL` is large enough that the small run takes
/// milliseconds, not microseconds, so timer resolution does not dominate.
fn assert_scan_is_linear(unit: &str, scan: impl Fn(&str)) {
    const SMALL: usize = 20_000;
    const RUNS: usize = 5;
    let best = |text: &str| {
        (0..RUNS)
            .map(|_| {
                let start = std::time::Instant::now();
                scan(text);
                start.elapsed()
            })
            .min()
            .expect("RUNS > 0")
    };
    let small = best(&unit.repeat(SMALL));
    let big = best(&unit.repeat(8 * SMALL));
    let ratio = big.as_secs_f64() / small.as_secs_f64().max(1e-9);
    assert!(
        ratio < 32.0,
        "{unit:?}: 8x the input cost {ratio:.1}x the time ({small:?} -> {big:?}); \
         a linear scan is about 8x, a rescan from every opener about 64x"
    );
}

#[test]
fn r4_impls_of_a_specification_are_found_by_tokens_only() {
    use brick_proofs::independence::model_impls;
    for bad in [
        "impl Spec for X {}",
        "impl hw_proof::Spec for X {}",
        "impl<D: BvDomain> hw_proof::Pred for X<D> {}",
        "use hw_proof::Pred as P;",
    ] {
        assert!(!model_impls(bad).is_empty(), "{bad}");
    }
    for fine in [
        "// impl Spec for X",
        "/* impl Pred for X */",
        "const S: &str = \"impl Spec for X\";",
        "const R: &str = r#\"impl Spec for X\"#;",
        "impl<S: Spec> Wrapper for X<S> {}",
        "fn f(x: impl Fn(u8) -> u8) {}",
        "impl Clone for Spec2 {}",
    ] {
        assert!(
            model_impls(fine).is_empty(),
            "{fine}: {:?}",
            model_impls(fine)
        );
    }
}

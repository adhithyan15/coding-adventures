//! The vote program without Yosys: the hierarchical writer, the plans, the mutants, the record and the
//! three commands.  `check` on the committed `results/` is the CI line; the other tests build the
//! failure cases by editing copies of it.

use std::fs;
use std::path::{Path, PathBuf};

use gate_netlist_format::{Direction, Instance, Module, NetSlice, Netlist, Port};
use hnl_flat_votes::cli::{all_plans, check, gen, record, run, DEFAULT_RESULTS};
use hnl_flat_votes::corpus::corpus;
use hnl_flat_votes::hier::write_hier;
use hnl_flat_votes::plan::{mutants, plan, vars};
use hnl_flat_votes::record::{clean, fields, problems, Record};

fn scratch(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("hnl-flat-votes-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

fn args(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}

fn module(name: &str, ports: &[(&str, Direction, u32)], insts: Vec<Instance>) -> Module {
    let mut m = Module::new(name);
    for &(n, d, w) in ports {
        m.ports.push(Port::new(n, d, w));
    }
    m.instances = insts;
    m
}

fn one(m: Module) -> Netlist {
    let mut nl = Netlist::new(&m.name);
    nl.modules.insert(m.name.clone(), m);
    nl
}

fn cell(name: &str, ty: &str, pins: &[(&str, &str, u32)]) -> Instance {
    let mut i = Instance::new(name, ty);
    for &(p, n, b) in pins {
        i = i.connect(p, NetSlice::single(n, b));
    }
    i
}

use Direction::{Input as IN, Output as OUT};

// ---- the hierarchical writer ------------------------------------------------------------------

#[test]
fn every_cell_kind_has_a_template() {
    let v = write_hier(
        &hnl_flat_votes::corpus::corpus()
            .unwrap()
            .into_iter()
            .find(|e| e.name == "reference")
            .unwrap()
            .source,
    )
    .unwrap();
    for needle in [
        "& \\",
        "| \\",
        "~(",
        "^ \\",
        "? \\",
        "~\\",
        "module \\kinds ",
        "\\kinds \\uk__u (",
        "assign \\o [18]",
    ] {
        assert!(v.contains(needle), "{needle} missing");
    }
}

#[test]
fn flip_flop_templates_follow_the_writer() {
    let v = write_hier(
        &corpus()
            .unwrap()
            .into_iter()
            .find(|e| e.name == "reference")
            .unwrap()
            .source,
    )
    .unwrap();
    assert!(v.contains("always @(posedge \\clk or posedge \\rst )"));
    assert!(v.contains("assign \\r_dffrs__s = \\set & ~\\rst ;"));
    assert!(v.contains("else if (\\r_dffrs__s )"));
    assert!(v.contains("always @(posedge \\clk )\n    \\r_dff__q <= \\d [0];"));
    assert!(v.contains("\\r_dffs__q <= 1'b1;"));
}

#[test]
fn a_bus_connection_is_a_concatenation_most_significant_first() {
    let v = write_hier(
        &corpus()
            .unwrap()
            .into_iter()
            .find(|e| e.name == "wide")
            .unwrap()
            .source,
    )
    .unwrap();
    assert!(v.contains(".\\p ({\\d [0], \\d [2], \\d [1]})"), "{v}");
}

#[test]
fn constants_and_unconnected_pins_are_written() {
    let m = module(
        "t",
        &[("y", OUT, 1)],
        vec![
            cell("k", "CONST_1", &[("Y", "y", 0)]),
            cell("j", "CONST_0", &[]),
        ],
    );
    let v = write_hier(&one(m)).unwrap();
    assert!(v.contains("assign \\y = 1'b1;"));
    assert!(!v.contains("1'b0"));
}

#[test]
fn what_cannot_be_written_is_refused() {
    let unknown = one(module(
        "t",
        &[("a", IN, 1)],
        vec![cell("u", "FROB", &[("A", "a", 0)])],
    ));
    assert!(write_hier(&unknown)
        .unwrap_err()
        .contains("not in the netlist"));

    let inout = one(module("t", &[("a", Direction::Inout, 1)], vec![]));
    assert!(write_hier(&inout).unwrap_err().contains("inout"));

    let bad_name = one(module("t", &[("a b", IN, 1)], vec![]));
    assert!(write_hier(&bad_name)
        .unwrap_err()
        .contains("escaped identifier"));

    let undeclared = one(module(
        "t",
        &[("y", OUT, 1)],
        vec![cell("u", "NOT", &[("A", "ghost", 0), ("Y", "y", 0)])],
    ));
    assert!(write_hier(&undeclared)
        .unwrap_err()
        .contains("not declared"));

    let outside = one(module(
        "t",
        &[("a", IN, 2), ("y", OUT, 1)],
        vec![cell("u", "NOT", &[("A", "a", 5), ("Y", "y", 0)])],
    ));
    assert!(write_hier(&outside).unwrap_err().contains("outside"));

    let open_pin = one(module(
        "t",
        &[("a", IN, 1), ("y", OUT, 1)],
        vec![cell("u", "AND2", &[("A", "a", 0), ("Y", "y", 0)])],
    ));
    assert!(write_hier(&open_pin).unwrap_err().contains("not connected"));

    let mut wide_pin = cell("u", "NOT", &[("Y", "y", 0)]);
    wide_pin.connections.insert(
        "A".into(),
        NetSlice {
            net: "a".into(),
            bits: vec![0, 1],
        },
    );
    let wide = one(module("t", &[("a", IN, 2), ("y", OUT, 1)], vec![wide_pin]));
    assert!(write_hier(&wide).unwrap_err().contains("not one bit"));

    let no_q = one(module(
        "t",
        &[("a", IN, 1), ("c", IN, 1)],
        vec![cell("f", "DFF", &[("D", "a", 0), ("CLK", "c", 0)])],
    ));
    assert!(write_hier(&no_q).unwrap_err().contains("no Q net"));

    let clash = one(module(
        "t",
        &[("a", IN, 1), ("c", IN, 1), ("f__q", OUT, 1)],
        vec![cell(
            "f",
            "DFF",
            &[("D", "a", 0), ("CLK", "c", 0), ("Q", "f__q", 0)],
        )],
    ));
    assert!(write_hier(&clash)
        .unwrap_err()
        .contains("also a declared name"));

    let mut missing = Netlist::new("top");
    missing.modules.insert(
        "top".into(),
        module("top", &[], vec![Instance::new("i", "gone")]),
    );
    assert!(write_hier(&missing)
        .unwrap_err()
        .contains("not in the netlist"));

    let no_top = Netlist::new("nothing");
    assert!(write_hier(&no_top)
        .unwrap_err()
        .contains("not in the netlist"));
}

// ---- the corpus and the plans -----------------------------------------------------------------

#[test]
fn the_corpus_has_the_thirteen_cited_netlists_and_two_more() {
    let names: Vec<String> = corpus().unwrap().into_iter().map(|e| e.name).collect();
    assert_eq!(names.len(), 15);
    for n in [
        "alu",
        "decoder",
        "jcn",
        "pc8",
        "pc12",
        "acc",
        "stack8",
        "stack12",
        "stack3",
        "regs",
        "regs4x1",
        "cpu_w8",
        "cpu_w12",
        "reference",
        "wide",
    ] {
        assert!(names.iter().any(|x| x == n), "{n}");
    }
    for n in &names {
        assert!(
            n.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'),
            "{n}"
        );
    }
}

#[test]
fn a_plan_is_deterministic_and_complete() {
    let a = all_plans().unwrap();
    let b = all_plans().unwrap();
    assert_eq!(a.len(), 15);
    for (p, q) in a.iter().zip(&b) {
        assert_eq!(p.hier_v, q.hier_v);
        assert_eq!(p.variants, q.variants);
        assert_eq!(p.identity, q.identity);
        assert_eq!(p.variants[0].tag, "equiv");
        assert!(p.identity.starts_with("hnlf-sha256:"));
        let v = vars(p);
        assert!(v.starts_with(&format!("NAME={}\n", p.name)));
        assert!(v.contains(&format!("N_EQUIV={}\n", p.n_equiv)));
    }
    let cpu = a.iter().find(|p| p.name == "cpu_w8").unwrap();
    assert_eq!(cpu.n_flops, 113);
    assert_eq!(cpu.n_equiv, 113 + 15);
    // The script renames every flip-flop register, under the module.
    let script = &cpu.variants[0].script;
    assert_eq!(script.matches("\nrename \\").count(), 113);
    assert!(script.contains("equiv_induct\nequiv_status -assert"));
    assert!(script.contains("cd ingot4_top_w8\n"));
    // A combinational design has no rename block.
    let alu = a.iter().find(|p| p.name == "alu").unwrap();
    assert!(!alu.variants[0].script.contains("rename \\"));
    assert_eq!(alu.n_flops, 0);
}

#[test]
fn nested_flip_flop_names_carry_the_instance_path() {
    let p = plan(
        &corpus()
            .unwrap()
            .into_iter()
            .find(|e| e.name == "reference")
            .unwrap(),
    )
    .unwrap();
    let s = &p.variants[0].script;
    assert!(s.contains("rename \\u_r0__u.ff__q \\u_r0_qi#0\n"), "{s}");
    assert!(s.contains("rename \\r_dff__q \\st#0\n"), "{s}");
}

#[test]
fn each_mutant_edits_one_cell_of_the_flat_netlist() {
    for e in corpus().unwrap() {
        let flat = hnl_flat::from_netlist(&e.source).unwrap();
        let ms = mutants(&flat);
        assert!(!ms.is_empty(), "{} has no mutant", e.name);
        for (name, m) in ms {
            assert!(
                m.validate().is_ok(),
                "{}: {name} is not a valid netlist",
                e.name
            );
            assert_ne!(m, flat, "{}: {name} changed nothing", e.name);
            let changed = (0..flat.cells.len())
                .filter(|&j| flat.cells[j] != m.cells[j])
                .count();
            assert_eq!(changed, 1, "{}: {name} edits {changed} cells", e.name);
        }
    }
    // The three classes all occur on the CPU.
    let cpu = corpus()
        .unwrap()
        .into_iter()
        .find(|e| e.name == "cpu_w8")
        .unwrap();
    let names: Vec<&str> = mutants(&hnl_flat::from_netlist(&cpu.source).unwrap())
        .into_iter()
        .map(|(n, _)| n)
        .collect();
    assert_eq!(names, ["crossed_net", "swapped_binding", "dropped_cell"]);
}

#[test]
fn a_mutant_of_a_design_with_no_cell_is_empty() {
    let nl = one(module("t", &[("a", IN, 1), ("y", OUT, 1)], vec![]));
    assert!(
        hnl_flat::from_netlist(&nl).is_err(),
        "an undriven output is refused by the converter"
    );
    let flat = hnl_flat::FlatNetlist {
        top: "t".into(),
        inputs: vec![hnl_flat::InputPort {
            name: "a".into(),
            width: 1,
        }],
        outputs: vec![hnl_flat::OutputPort {
            name: "y".into(),
            bits: vec![2],
        }],
        ..hnl_flat::FlatNetlist::default()
    };
    assert!(mutants(&flat).is_empty());
}

// ---- the record -------------------------------------------------------------------------------

fn committed() -> PathBuf {
    PathBuf::from(DEFAULT_RESULTS)
}

#[test]
fn the_committed_record_matches_the_sources() {
    let (code, out, err) = run(&args(&["check"]));
    assert_eq!(code, 0, "{err:?}");
    assert!(out[0].starts_with("15 records match"));
}

#[test]
fn a_record_round_trips_and_clean_removes_quotes() {
    let text = fs::read_to_string(committed().join("alu.json")).unwrap();
    let rec = Record::parse(&text).unwrap();
    assert_eq!(rec.render(), text);
    assert_eq!(rec.votes.len(), 2);
    assert_eq!(clean("a\"b\\c\u{e9}"), "a'b/c");
    assert_eq!(fields(&all_plans().unwrap()[0]).len(), 10);
}

fn copy_results(tag: &str) -> PathBuf {
    let d = scratch(tag);
    for e in fs::read_dir(committed()).unwrap() {
        let e = e.unwrap();
        fs::copy(e.path(), d.join(e.file_name())).unwrap();
    }
    d
}

fn edit(dir: &Path, file: &str, from: &str, to: &str) {
    let p = dir.join(file);
    let t = fs::read_to_string(&p).unwrap();
    assert!(t.contains(from), "{from} not in {file}");
    fs::write(p, t.replacen(from, to, 1)).unwrap();
}

#[test]
fn a_stale_or_failed_or_missing_record_is_refused() {
    // A hash that no longer matches (the writer, the converter or a netlist changed).
    let d = copy_results("stale");
    let t = fs::read_to_string(d.join("alu.json")).unwrap();
    let sha = t
        .lines()
        .find(|l| l.contains("flat_verilog_sha256"))
        .unwrap()
        .split('"')
        .nth(3)
        .unwrap()
        .to_string();
    edit(&d, "alu.json", &sha, &"0".repeat(64));
    let Err(e) = check(&d) else {
        panic!("a stale hash was accepted")
    };
    assert!(
        format!("{e:?}").contains("flat_verilog_sha256 is 000"),
        "{e:?}"
    );

    // A vote that did not pass.
    let d = copy_results("fail");
    edit(
        &d,
        "cpu_w8.json",
        "\"yosys_mutants\": {\"outcome\": \"pass\"",
        "\"yosys_mutants\": {\"outcome\": \"fail\"",
    );
    let Err(e) = check(&d) else {
        panic!("a failed vote was accepted")
    };
    assert!(
        format!("{e:?}").contains("vote yosys_mutants is fail"),
        "{e:?}"
    );

    // A missing record, and a stray one.
    let d = copy_results("missing");
    fs::remove_file(d.join("wide.json")).unwrap();
    fs::write(d.join("extra.json"), "{\n}\n").unwrap();
    let Err(e) = check(&d) else {
        panic!("a missing record was accepted")
    };
    let text = format!("{e:?}");
    assert!(
        text.contains("the corpus needs") && text.contains("cannot read wide.json"),
        "{text}"
    );

    // Not a record at all.
    let d = copy_results("garbage");
    fs::write(d.join("alu.json"), "nope").unwrap();
    assert!(check(&d).is_err());
    let d2 = copy_results("garbage2");
    fs::write(d2.join("alu.json"), "{\nbad line\n}\n").unwrap();
    let Err(e) = check(&d2) else { panic!() };
    assert!(format!("{e:?}").contains("bad line"));

    // No Yosys version, no votes, a changed vote list, a missing field.
    let d = copy_results("novers");
    edit(&d, "jcn.json", "\"yosys\": \"Yosys", "\"other\": \"Yosys");
    assert!(format!("{:?}", check(&d).err().unwrap()).contains("names no Yosys version"));
    let d = copy_results("nofield");
    edit(&d, "jcn.json", "  \"role\"", "  \"rolex\"");
    assert!(format!("{:?}", check(&d).err().unwrap()).contains("has no role"));

    // A results directory that does not exist.
    assert!(check(&d.join("nowhere")).is_err());
}

#[test]
fn problems_name_the_field_that_differs() {
    let plans = all_plans().unwrap();
    let p = &plans[0];
    let rec =
        Record::parse(&fs::read_to_string(committed().join(format!("{}.json", p.name))).unwrap())
            .unwrap();
    assert!(problems(&rec, p).is_empty());
    let other = &plans[1];
    let bad = problems(&rec, other);
    assert!(bad.iter().any(|b| b.contains("name is")), "{bad:?}");
}

// ---- the commands -----------------------------------------------------------------------------

#[test]
fn gen_writes_every_file_and_record_turns_outcomes_into_records() {
    let work = scratch("work");
    let out = gen(&work).unwrap();
    assert_eq!(out, ["wrote 15 designs"]);
    let plans = all_plans().unwrap();
    for p in &plans {
        for suffix in ["hier.v", "vars", "flat.v", "equiv.ys"] {
            assert!(
                work.join(format!("{}.{suffix}", p.name)).exists(),
                "{}.{suffix}",
                p.name
            );
        }
        for v in &p.variants[1..] {
            assert!(work.join(format!("{}.{}.ys", p.name, v.tag)).exists());
        }
        // The files on disk are the plan's bytes.
        assert_eq!(
            fs::read_to_string(work.join(format!("{}.hier.v", p.name))).unwrap(),
            p.hier_v
        );
    }

    // The outcomes votes.sh would leave, all passing; record writes, check accepts.
    fs::write(work.join("tools.txt"), "yosys\tYosys 0.33 (test)\n").unwrap();
    for p in &plans {
        let mut text = String::from("yosys_equiv\tpass\tproven\n");
        if p.variants.len() > 1 {
            text.push_str("yosys_mutants\tpass\trejected\n");
        }
        fs::write(work.join(format!("{}.results", p.name)), text).unwrap();
    }
    let results = scratch("results");
    let lines = record(&work, &results).unwrap();
    assert_eq!(lines.len(), 15);
    assert!(
        lines
            .iter()
            .all(|l| l.ends_with("recorded, all votes pass")),
        "{lines:?}"
    );
    assert!(check(&results).is_ok());

    // A failing outcome is recorded as such and `check` then refuses it.
    fs::write(
        work.join("alu.results"),
        "yosys_equiv\tfail\tnot proven\nyosys_mutants\tpass\tok\n",
    )
    .unwrap();
    let lines = record(&work, &results).unwrap();
    assert!(
        lines.iter().any(|l| l.contains("vote yosys_equiv is fail")),
        "{lines:?}"
    );
    assert!(check(&results).is_err());
}

#[test]
fn gen_refuses_a_symlink() {
    #[cfg(unix)]
    {
        let d = scratch("link");
        let target = d.join("t");
        fs::create_dir_all(&target).unwrap();
        let link = d.join("l");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert!(gen(&link).is_err());
    }
}

#[test]
fn record_needs_the_files_votes_sh_writes() {
    let work = scratch("norec");
    let err = record(&work, &scratch("norec-out")).err().unwrap();
    assert!(format!("{err:?}").contains("cannot read tools.txt"));
}

#[test]
fn the_command_line() {
    let (code, out, _) = run(&args(&["list"]));
    assert_eq!(code, 0);
    assert_eq!(out.len(), 15);
    assert_eq!(run(&args(&[])).0, 2);
    assert_eq!(run(&args(&["gen"])).0, 2);
    assert_eq!(run(&args(&["record"])).0, 2);
    assert_eq!(run(&args(&["bogus"])).0, 2);
    let d = scratch("cli-gen");
    let (code, out, _) = run(&args(&["gen", "--out", d.to_str().unwrap()]));
    assert_eq!((code, out.len()), (0, 1));
    let (code, _, err) = run(&args(&["check", "--results", "no-such-dir"]));
    assert_eq!(code, 1);
    assert!(err[0].contains("cannot read"));
    let (code, _, err) = run(&args(&["record", "--work", "no-such-dir"]));
    assert_eq!(code, 1, "{err:?}");
}

//! The committed package is current, `gen` and `check` agree, and the
//! generated files say what the spec says (no external tool needed).

use std::fs;
use std::path::PathBuf;

use ingot4_tt_package::{check, default_golden, default_out, gen, package};

fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn text(name: &str) -> String {
    let files = package(&default_golden()).unwrap();
    let (_, b) = files
        .iter()
        .find(|(n, _)| n == name)
        .unwrap_or_else(|| panic!("{name}"));
    String::from_utf8(b.clone()).unwrap()
}

/// What CI runs: the committed `package/` equals what `gen` writes now.
#[test]
fn the_committed_package_is_current() {
    let lines = check(&default_golden(), &default_out()).unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(lines.len(), package(&default_golden()).unwrap().len());
}

#[test]
fn gen_then_check_round_trips_and_names_every_file() {
    let out = scratch("roundtrip");
    let names = gen(&default_golden(), &out).unwrap();
    assert_eq!(names.len(), 8 + 2 * 11);
    for n in &names {
        assert!(out.join(n).is_file(), "{n}");
    }
    assert_eq!(check(&default_golden(), &out).unwrap().len(), names.len());
}

#[test]
fn check_reports_a_changed_a_missing_and_a_stray_file() {
    let out = scratch("tamper");
    gen(&default_golden(), &out).unwrap();
    fs::write(out.join("test/G1.exp"), "00\n").unwrap();
    fs::remove_file(out.join("LICENSE")).unwrap();
    fs::write(out.join("test/requirements.txt"), "cocotb\n").unwrap();
    let err = check(&default_golden(), &out).unwrap_err().0;
    assert!(err.contains("test/G1.exp: differs"), "{err}");
    assert!(err.contains("LICENSE: missing"), "{err}");
    assert!(
        err.contains("test/requirements.txt: not a file of the package"),
        "{err}"
    );
}

#[test]
fn local_build_output_is_not_a_stray_file() {
    let out = scratch("buildout");
    gen(&default_golden(), &out).unwrap();
    fs::create_dir_all(out.join("test/sim_build")).unwrap();
    fs::write(out.join("test/sim_build/sim.vvp"), "x").unwrap();
    fs::write(out.join("test/results.xml"), "x").unwrap();
    check(&default_golden(), &out).unwrap();
}

#[cfg(unix)]
#[test]
fn a_symlink_is_refused_by_gen_and_check() {
    use std::os::unix::fs::symlink;
    let real = scratch("symreal");
    let link = scratch("symlinkdir").join("l");
    symlink(&real, &link).unwrap();
    assert!(gen(&default_golden(), &link).is_err());
    gen(&default_golden(), &real).unwrap();
    symlink(real.join("LICENSE"), real.join("test/evil")).unwrap();
    assert!(check(&default_golden(), &real).is_err());
}

#[test]
fn an_unreadable_golden_directory_is_an_error_not_a_panic() {
    let out = scratch("nogolden");
    assert!(gen(&out.join("missing"), &out).is_err());
    assert!(check(&out.join("missing"), &out).is_err());
}

/// The core is the committed `hnl-verilog` golden, byte for byte.
#[test]
fn the_core_is_the_committed_hnl_verilog_golden() {
    let golden =
        fs::read_to_string("../../../packages/rust/hnl-verilog/golden/ingot4_top_w8.v").unwrap();
    assert_eq!(text("src/ingot4_top_w8.v"), golden);
}

#[test]
fn the_wrapper_has_the_template_port_list_and_the_pin_map() {
    let w = text("src/tt_um_adhithyan15_ingot4.v");
    assert!(w.contains("module tt_um_adhithyan15_ingot4 ("));
    for p in [
        "input  wire [7:0] ui_in",
        "output wire [7:0] uo_out",
        "input  wire [7:0] uio_in",
        "output wire [7:0] uio_out",
        "output wire [7:0] uio_oe",
        "input  wire       ena",
        "input  wire       clk",
        "input  wire       rst_n",
    ] {
        assert!(w.contains(p), "{p}");
    }
    assert!(w.contains("assign uio_out = {1'b0, phase, halted, cy, dbg};"));
    assert!(w.contains("assign uio_oe  = 8'b0111_1111;"));
    assert!(w.contains(".test    (uio_in[7])"));
    assert!(w.contains(".rom_data(ui_in)"));
    assert!(w.contains(".rom_addr(uo_out)"));
    assert_eq!(ingot4_tt_package::wrapper::UIO_OE, 0b0111_1111);
    // two flops, asynchronous assert, D chain from constant 1, reset = NOT q2
    assert!(w.contains("always @(posedge clk or negedge rst_n)"));
    assert!(w.contains("sync_q1 <= 1'b1;"));
    assert!(w.contains("sync_q2 <= sync_q1;"));
    assert!(w.contains("wire core_rst = ~sync_q2;"));
    assert!(w.contains("wire _unused = &{ena, uio_in[6:0], 1'b0};"));
}

#[test]
fn info_yaml_is_version_6_with_all_24_pins_and_existing_sources() {
    let y = text("info.yaml");
    assert!(y.contains("yaml_version: 6"));
    assert!(y.contains("language: \"Verilog\""));
    assert!(y.contains("top_module: \"tt_um_adhithyan15_ingot4\""));
    assert_eq!(
        ingot4_tt_package::wrapper::TOP_MODULE,
        "tt_um_adhithyan15_ingot4"
    );
    assert!(y.contains("tiles: \"1x1\""));
    assert!(y.contains("clock_hz: 1000"));
    for bank in ["ui", "uo", "uio"] {
        for i in 0..8 {
            assert!(y.contains(&format!("  {bank}[{i}]: \"")), "{bank}[{i}]");
        }
    }
    let files = package(&default_golden()).unwrap();
    for src in ["ingot4_top_w8.v", "tt_um_adhithyan15_ingot4.v"] {
        assert!(y.contains(&format!("- \"{src}\"")));
        assert!(files.iter().any(|(n, _)| *n == format!("src/{src}")));
    }
    // every src/ file is listed
    for (n, _) in files.iter().filter(|(n, _)| n.starts_with("src/")) {
        assert!(y.contains(&format!("- \"{}\"", &n[4..])), "{n}");
    }
}

const AUTHOR_LINE: &str = "  author: \"Adhithya Rajasekaran\"";
const COPYRIGHT_LINE: &str = "Copyright (c) 2026 Adhithya Rajasekaran";

/// True when the owner's name occurs only on the exact author line, the exact
/// copyright line and inside the top module's name (the GitHub username).
fn names_the_owner_only_where_allowed(t: &str) -> bool {
    let rest = t
        .lines()
        .filter(|l| *l != AUTHOR_LINE && *l != COPYRIGHT_LINE)
        .collect::<Vec<_>>()
        .join("\n")
        .replace(ingot4_tt_package::wrapper::TOP_MODULE, "")
        .to_lowercase();
    !rest.contains("adhithya") && !rest.contains("rajasekaran")
}

#[test]
fn the_owner_is_named_only_as_author_and_copyright_holder() {
    for (n, b) in package(&default_golden()).unwrap() {
        let t = String::from_utf8(b).unwrap();
        assert!(!t.contains("@users.noreply"), "{n}");
        assert!(names_the_owner_only_where_allowed(&t), "{n}");
    }
    for n in ["info.yaml", "LICENSE"] {
        assert_eq!(text(n).matches("Adhithya Rajasekaran").count(), 1, "{n}");
    }
    let y = text("info.yaml");
    assert!(y.contains(&format!("\n{AUTHOR_LINE}\n")));
    assert!(y.contains("\n  discord: \"\"\n"));
    assert!(text("LICENSE").starts_with("MIT License"));
    assert!(text("LICENSE").contains(&format!("\n{COPYRIGHT_LINE}\n")));
}

#[test]
fn a_stray_copy_of_the_owners_name_is_rejected() {
    let y = text("info.yaml");
    assert!(names_the_owner_only_where_allowed(&y));
    let tampered = format!("{y}# Adhithya Rajasekaran\n");
    assert!(!names_the_owner_only_where_allowed(&tampered));
}

#[test]
fn no_placeholder_remains_for_author_discord_or_copyright_holder() {
    let y = text("info.yaml");
    for field in ["author:", "discord:"] {
        let lines: Vec<_> = y
            .lines()
            .filter(|l| l.trim_start().starts_with(field))
            .collect();
        assert_eq!(lines.len(), 1, "{field}");
        assert!(!lines[0].contains("OWNER-TODO"), "{field}");
    }
    assert!(!text("LICENSE").contains("OWNER-TODO"));
}

/// The gate-level action installs cocotb when `test/requirements.txt` exists
/// and a Python workflow would need Python: neither may appear.
#[test]
fn there_is_no_python_and_no_requirements_file() {
    let files = package(&default_golden()).unwrap();
    assert!(!files
        .iter()
        .any(|(n, _)| n.ends_with("requirements.txt") || n.ends_with(".py")));
    let wf = text(".github/workflows/test.yaml");
    for bad in ["cocotb", "python", "pip", "pytest"] {
        assert!(!wf.to_lowercase().contains(bad), "{bad}");
    }
    assert!(wf.contains("make clean"));
    assert!(wf.contains("results.xml"));
}

#[test]
fn the_makefile_has_tabs_writes_a_failing_result_first_and_supports_gates() {
    let m = text("test/Makefile");
    assert!(!m.contains(">>"));
    assert!(m.contains("\n\techo '<?xml"));
    let first_echo = m.find("failures=\"1\"").unwrap();
    let first_sim = m.find("iverilog $(IVFLAGS)").unwrap();
    assert!(
        first_echo < first_sim,
        "the failing results.xml comes before the simulation"
    );
    for flag in [
        "-DGL_TEST",
        "-DFUNCTIONAL",
        "-DUSE_POWER_PINS",
        "-DSIM",
        "-DUNIT_DELAY=\\#1",
    ] {
        assert!(m.contains(flag), "{flag}");
    }
    assert!(m.contains("primitives.v") && m.contains("sky130_fd_sc_hd.v"));
    assert!(m.contains("gate_level_netlist.v"));
    assert!(m.contains("clean:"));
}

#[test]
fn the_testbench_runs_every_program_and_connects_power_pins_under_gl_test() {
    let t = text("test/tb.v");
    assert!(t.contains("`ifdef GL_TEST"));
    assert!(t.contains(".VPWR   (VPWR)"));
    assert!(t.contains("wire VGND = 1'b0;"));
    for (i, n) in ["G1", "G2", "G3", "G4", "G5", "G5e", "G6", "G7", "U1"]
        .iter()
        .enumerate()
    {
        assert!(
            t.contains(&format!("$readmemh(\"{n}.hex\", rom, 0, ")),
            "{n}"
        );
        assert!(t.contains(&format!("run_program({}, ", i + 1)), "{n}");
        assert!(t.contains(&format!("name=\\\"{n}\\\"")), "{n}");
    }
    assert!(!t.contains('@'), "an unfilled template mark");
    assert!(t.contains("localparam NPROG  = 11;"));
}

#[test]
fn hex_and_exp_files_are_the_golden_corpus() {
    // G1 = 500301d5b2d7b3f1a283b4c0; R2=5, R3=7, R4=12, pc 3.
    let hex = text("test/G1.hex");
    assert_eq!(
        hex.lines().collect::<Vec<_>>().join(""),
        "500301d5b2d7b3f1a283b4c0"
    );
    let exp: Vec<_> = text("test/G1.exp")
        .lines()
        .filter(|l| !l.starts_with("//"))
        .map(str::to_string)
        .collect();
    assert!(text("test/G1.exp").starts_with("// expected final state of G1"));
    assert!(text("test/G1.exp").contains("source: code/specs/data/ingot4/golden/G1.expect.json"));
    assert_eq!(exp.len(), 19);
    assert_eq!(exp[2], "05");
    assert_eq!(exp[3], "07");
    assert_eq!(exp[4], "0c");
    assert_eq!(exp[16], "00"); // ACC
    assert_eq!(exp[17], "00"); // CY
    assert_eq!(exp[18], "03"); // PC
}

#[test]
fn the_docs_state_the_conditions_and_do_not_say_proved() {
    let d = text("docs/info.md");
    assert!(d.contains("gate.rom.latency-zero"));
    assert!(d.contains("provisional"));
    assert!(
        !d.contains("OWNER-TODO"),
        "owner actions live in the README, not the public datasheet"
    );
    assert!(!d.contains("Owner actions"));
    assert!(d.is_ascii(), "no box-drawing characters");
    assert!(d.contains("at least one clock period"));
    assert!(d.contains("The board drives the clock"));
    assert!(d.contains("Not the chosen set-up"));
    assert!(!d.to_lowercase().contains("verified"));
    assert!(d.contains("Nothing here is called proved"));
    assert!(!d.contains(" proved "));
}

#[test]
fn the_title_does_not_claim_more_than_the_evidence() {
    let y = text("info.yaml");
    assert!(y.contains("title: \"Ingot-4: a 4-bit CPU built from gate-level netlists\""));
    assert!(!y.to_lowercase().contains("verified"));
}

#[test]
fn the_workflow_uses_the_current_template_versions() {
    let wf = text(".github/workflows/test.yaml");
    for v in [
        "runs-on: ubuntu-26.04",
        "actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1",
        "test-summary/action@37b508cfee6d4d080eedd00b5bb240a6a784a6a5 # v2.6",
        "actions/upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9 # v7.0.2",
    ] {
        assert!(wf.contains(v), "{v}");
    }
}

/// The workflow's token can only read the repository, and the one third-party
/// action is pinned to a commit, so a moved tag cannot change what runs.
#[test]
fn the_workflow_is_read_only_and_pins_the_third_party_action() {
    let wf = text(".github/workflows/test.yaml");
    assert!(wf.contains("permissions:\n  contents: read\n"));
    assert!(wf.contains("persist-credentials: false"));
    assert!(!wf.contains("test-summary/action@v"));
    assert!(!wf.contains("pull_request_target"));
}

/// The two `TEST`-pin programs differ, are driven by `uio_in[7]` only, and say where
/// their expectation comes from.
#[test]
fn the_test_pin_programs_are_in_the_package() {
    let a = text("test/T1a.exp");
    let b = text("test/T1b.exp");
    assert_ne!(a, b);
    assert!(a.contains("ingot4-isa model") && a.contains("TEST"));
    assert!(a.contains("4004 oracles tie TEST low"));
    let tb = text("test/tb.v");
    assert!(tb.contains("uio_in = 8'h80;"));
    assert!(tb.contains("uio_in = 8'h7f;"));
    assert_eq!(text("test/T1a.hex").lines().count(), 10);
}

#[test]
fn the_testbench_checks_the_fixed_pins_phase_and_a_halted_chip() {
    let tb = text("test/tb.v");
    for needle in [
        "uio_oe !== 8'h7F",
        "uio_out[7] !== 1'b0",
        "phase_cycles !== cycles - 2 - steps",
        "expv[k] = 8'hxx",
        "check_halted_state(idx, 200)",
        "peek_hi = 4'h5;",
        "#SETTLE;\n      if (uio_out[6] !== 1'b0) fail(idx, 22",
    ] {
        assert!(tb.contains(needle), "{needle}");
    }
}

#[cfg(unix)]
#[test]
fn gen_refuses_a_symlinked_subdirectory() {
    use std::os::unix::fs::symlink;
    let real = scratch("symsub_real");
    let out = scratch("symsub_out");
    symlink(&real, out.join("test")).unwrap();
    let e = gen(&default_golden(), &out).unwrap_err().0;
    assert!(e.contains("refusing a symlink"), "{e}");
    assert!(!real.join("tb.v").exists());
}

/// A tag can be moved; a commit id cannot.  Every action of every generated
/// workflow is named by its full commit id, with the version as a comment.
#[test]
fn every_action_is_pinned_to_a_full_commit_id() {
    let mut seen = 0;
    for (name, bytes) in package(&default_golden()).unwrap() {
        if !name.starts_with(".github/") {
            continue;
        }
        for line in String::from_utf8(bytes).unwrap().lines() {
            let Some((_, action)) = line.split_once("uses: ") else {
                continue;
            };
            let (_, at) = action.split_once('@').unwrap();
            let (commit, version) = at.split_once(" # v").expect(line);
            assert_eq!(commit.len(), 40, "{name}: {line}");
            assert!(commit.bytes().all(|b| b.is_ascii_hexdigit()), "{line}");
            assert!(!version.is_empty(), "{line}");
            seen += 1;
        }
    }
    assert!(seen >= 3, "{seen}");
}

#[test]
fn check_refuses_an_oversize_file_and_a_directory_under_a_generated_name() {
    use ingot4_tt_package::safe_fs::MAX_FILE_BYTES;
    let out = scratch("oversize");
    gen(&default_golden(), &out).unwrap();
    fs::File::create(out.join("info.yaml"))
        .unwrap()
        .set_len(MAX_FILE_BYTES + 1)
        .unwrap();
    fs::remove_file(out.join("LICENSE")).unwrap();
    fs::create_dir(out.join("LICENSE")).unwrap();
    let e = check(&default_golden(), &out).unwrap_err().0;
    assert!(e.contains("info.yaml: cannot read: larger than"), "{e}");
    assert!(
        e.contains("LICENSE: cannot read: not a regular file"),
        "{e}"
    );
}

#[test]
fn an_oversize_golden_file_is_refused_before_it_is_read() {
    let golden = scratch("biggolden");
    fs::File::create(golden.join("G1.expect.json"))
        .unwrap()
        .set_len(ingot4_tt_package::safe_fs::MAX_FILE_BYTES + 1)
        .unwrap();
    let e = gen(&golden, &scratch("biggolden_out")).unwrap_err().0;
    assert!(e.contains("larger than"), "{e}");
}

#[cfg(unix)]
#[test]
fn gen_refuses_a_symlinked_file_and_leaves_its_target_alone() {
    use std::os::unix::fs::symlink;
    let out = scratch("symfile_out");
    let victim = scratch("symfile_victim").join("v");
    fs::write(&victim, "keep").unwrap();
    symlink(&victim, out.join("info.yaml")).unwrap();
    let e = gen(&default_golden(), &out).unwrap_err().0;
    assert!(e.contains("refusing a symlink"), "{e}");
    assert_eq!(fs::read_to_string(&victim).unwrap(), "keep");
}

#[test]
fn gen_reports_what_it_cannot_create_or_write() {
    let out = scratch("cannot_create");
    fs::write(out.join("test"), "a file where a directory belongs").unwrap();
    let e = gen(&default_golden(), &out).unwrap_err().0;
    assert!(e.contains("cannot create"), "{e}");
    let out = scratch("cannot_write");
    fs::create_dir_all(out.join("info.yaml")).unwrap();
    let e = gen(&default_golden(), &out).unwrap_err().0;
    assert!(e.contains("cannot write info.yaml"), "{e}");
}

//! The corpus reader refuses anything that is not a clean golden record.

use ingot4_tt_package::corpus::{intel_hex_bytes, load, parse, PROGRAMS};

const G1: &str = r#"{
  "name": "G1",
  "bytes": 12,
  "steps": 11,
  "halted": true,
  "acc": 0,
  "carry": 0,
  "pc": 3,
  "registers": [0, 0, 5, 7, 12, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
  "image": "500301d5b2d7b3f1a283b4c0"
}
"#;

#[test]
fn parses_a_golden_record() {
    let p = parse("G1", G1).unwrap();
    assert_eq!(p.image.len(), 12);
    assert_eq!(p.steps, 11);
    assert_eq!(p.regs[4], 12);
    assert_eq!((p.acc, p.carry, p.pc), (0, 0, 3));
    assert_eq!(p.cycle_budget(), 26);
    assert_eq!(
        p.exp_text()
            .lines()
            .filter(|l| !l.starts_with("//"))
            .count(),
        19
    );
    assert_eq!(p.hex_text().lines().count(), 12);
}

#[test]
fn refuses_malformed_records() {
    let bad = |from: &str, to: &str| parse("G1", &G1.replace(from, to)).is_err();
    assert!(parse("G2", G1).is_err(), "names another program");
    assert!(bad("\"halted\": true", "\"halted\": false"));
    assert!(bad("\"halted\": true", "\"halting\": true"));
    assert!(bad("[0, 0, 5", "[0, 5"), "not 16 registers");
    assert!(bad("[0, 0, 5", "[0, 0, x"), "not a number");
    assert!(bad("12, 0", "16, 0"), "not a nibble");
    assert!(bad("\"bytes\": 12", "\"bytes\": 11"));
    assert!(bad("\"image\": \"5003", "\"image\": \"500"));
    assert!(bad("\"image\": \"5003", "\"image\": \"zz03"));
    assert!(bad("\"acc\": 0", "\"acc\": 16"));
    assert!(bad("\"carry\": 0", "\"carry\": 2"));
    assert!(bad("\"steps\": 11", "\"steps\": x"));
    assert!(bad("\"registers\": [", "\"registers\": "), "no [");
    assert!(bad("0, 0, 0]", "0, 0, 0"), "no ]");
    assert!(bad("\"acc\": 0,", "\"acc\": 999,"), "does not fit a byte");
}

#[test]
fn the_pc_is_reduced_to_eight_bits() {
    let p = parse("G1", &G1.replace("\"pc\": 3", "\"pc\": 259")).unwrap();
    assert_eq!(p.pc, 3);
}

#[test]
fn intel_hex_is_checked() {
    assert_eq!(
        intel_hex_bytes(":0C000000500301D5B2D7B3F1A283B4C005\n:00000001FF\n")
            .unwrap()
            .len(),
        12
    );
    for bad in [
        "0C000000500301D5B2D7B3F1A283B4C005\n:00000001FF\n", // no ':'
        ":0C000000500301D5B2D7B3F1A283B4C006\n:00000001FF\n", // checksum
        ":0C000000500301D5B2D7B3F1A283B4C005\n",             // no EOF record
        ":0C0001\n:00000001FF\n",                            // short record
        ":0C000000500301D5B2D7B3F1A283B4C0\n:00000001FF\n",  // missing checksum byte
        ":02000400000AF0\n:00000001FF\n",                    // unsupported record type
        ":01000500AB50\n:00000001FF\n",                      // gap: not contiguous from 0
        ":0G000000500301D5B2D7B3F1A283B4C005\n:00000001FF\n", // not hex
    ] {
        assert!(intel_hex_bytes(bad).is_err(), "{bad}");
    }
}

#[test]
fn loads_the_whole_committed_corpus_and_cross_checks_the_hex_files() {
    let ps = load(&ingot4_tt_package::default_golden()).unwrap();
    assert_eq!(ps.len(), PROGRAMS.len());
    for p in &ps {
        assert!(p.image.len() <= 256, "{}", p.name);
        assert!(p.steps > 0);
    }
}

#[test]
fn a_missing_file_is_an_error() {
    assert!(load(std::path::Path::new("/nonexistent-golden-dir")).is_err());
}

//! The sweep over fetched files, with a fake reference: listing, archives,
//! twins, the structure gate, known rows, limits and hostile names. Also the
//! committed third-party fixtures, which need no external tool.

// Test code may relax the BR10 no-panic and numeric sets (section 3.9).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::string_slice,
    clippy::integer_division_remainder_used,
    clippy::let_underscore_must_use
)]

mod support;

use std::collections::BTreeSet;
use std::io::Write;

use coding_adventures_sha256::sha256_hex;
use gallery_corpus::structure::inspect;
use gallery_corpus::{check_name, Case, Format, ManifestLimits, MemoryStore};
use image_oracle::{KnownList, Reference, ReferenceDecoder, ReferenceError};
use support::{gif, picture, FakeHost, Fixed};
use toy_gallery::cli::{run, EXIT_FAILED, EXIT_OK, EXIT_UNUSABLE};
use toy_gallery::codecs::{Gif, Jpeg, Png};
use toy_gallery::sweep::{case_id, required_keys, Sweep, SweepLimits};
use zip::ZipWriter;

/// Says every file is the picture its header declares, filled with grey 200.
struct Grey;

impl ReferenceDecoder for Grey {
    fn reference(&self, case: &Case, _: &[u8]) -> Result<Reference, ReferenceError> {
        Ok(Reference::Image(picture(case.width, case.height)))
    }
}

/// Accepts every file and every prefix as the same grey picture.
fn codec() -> Fixed {
    Fixed::new(|| {
        Ok(image_oracle::Decoded {
            image: picture(2, 2),
            damaged: false,
        })
    })
}

struct Setup {
    store: MemoryStore,
    codec: Fixed,
    known: KnownList,
    required: BTreeSet<String>,
    limits: SweepLimits,
}

impl Setup {
    fn new(files: &[(&str, Vec<u8>)]) -> Self {
        let mut store = MemoryStore::new();
        for (name, bytes) in files {
            store.insert(name, bytes.clone());
        }
        Self {
            store,
            codec: codec(),
            known: KnownList::default(),
            required: BTreeSet::new(),
            limits: SweepLimits::default(),
        }
    }

    fn run(&self, list: &str) -> (bool, String) {
        let mut out = Vec::new();
        let passed = Sweep {
            store: &self.store,
            codecs: &[&self.codec],
            reference: &Grey,
            known: &self.known,
            required: self.required.clone(),
            limits: self.limits,
        }
        .run(list, &mut out)
        .unwrap();
        (passed, String::from_utf8(out).unwrap())
    }
}

fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut writer = ZipWriter::new();
    for (name, data) in files {
        writer.add_file(name, data, false);
    }
    writer.finish()
}

#[test]
fn loose_files_archives_and_twins_are_checked_and_counted() {
    let small = gif(2, 2, 200);
    let zip = zip_of(&[("in/a.gif", &small), ("notes.txt", b"hello")]);
    let mut setup = Setup::new(&[
        ("corpus/a.gif", small.clone()),
        ("corpus/b.gif", small.clone()),
        ("corpus/readme", b"text".to_vec()),
        ("other/z.zip", zip.clone()),
        ("other/w.zipwindow", zip),
    ]);
    setup.required = required_keys(b"# c\n\ngif.frames=1\n").unwrap();
    let list = "# comment\n\ncorpus/a.gif\ncorpus/b.gif\tcorpus/a.gif\ncorpus/readme\nother/z.zip\nother/w.zipwindow\n";
    let (passed, out) = setup.run(list);
    assert!(passed, "{out}");
    // a, b (with its twin check), one member of each archive.
    assert!(
        out.ends_with("files=4 ignored=3 checks=13 unexpected=0 known=0 rejected=0 unread=0 missing=0 stale=0 result=pass\n"),
        "{out}"
    );
    assert!(out.contains("gif.frames=1\t4\tcorpus other"), "{out}");
    assert!(out.contains(&format!(
        "file\t{}\t{}\t2x2\t",
        case_id("other/z.zip!in/a.gif"),
        &sha256_hex(&small)[..16]
    )));
}

#[test]
fn failures_are_reported_and_known_rows_excuse_only_their_own_verdict() {
    let mut setup = Setup::new(&[("c/big.gif", gif(3, 2, 200))]);
    let (passed, out) = setup.run("c/big.gif\n");
    let id = case_id("c/big.gif");
    assert!(!passed);
    assert!(
        out.contains(&format!("{id}\tpixels\tmismatch\tSize\tFAIL")),
        "{out}"
    );

    let row = format!("{id}\tpixels\tmismatch\tSize\thttps://x\n");
    setup.known = KnownList::parse(row.as_bytes()).unwrap();
    let (passed, out) = setup.run("c/big.gif\n");
    assert!(passed, "{out}");
    assert!(out.contains("known https://x") && out.contains("known=1"));

    // The same row is stale when its file is not there to fail.
    let (passed, out) = setup.run("");
    assert!(!passed);
    assert!(out.contains("stale known row") && out.contains("files=0"));
}

#[test]
fn a_required_structure_that_never_occurs_fails_the_run() {
    let mut setup = Setup::new(&[("c/a.gif", gif(2, 2, 200))]);
    setup.required = required_keys(b"jpeg.progressive\ngif.frames=1").unwrap();
    let (passed, out) = setup.run("c/a.gif\n");
    assert!(!passed);
    assert!(out.contains("missing required structure\tjpeg.progressive\tFAIL"));
    assert!(out.contains("missing=1"));
    assert_eq!(required_keys(b"\xff"), None);
}

#[test]
fn nothing_is_skipped_quietly() {
    let mut setup = Setup::new(&[
        ("c/a.gif", gif(2, 2, 200)),
        ("c/broken.zip", b"PK nothing".to_vec()),
        ("c/broken.zipwindow", b"nothing".to_vec()),
        ("c/long.gif", [gif(2, 2, 200), vec![0; 100]].concat()),
    ]);
    setup.limits.max_input_bytes = 64 + setup.store_len("c/a.gif");
    for line in [
        "c/missing.gif",
        "../etc/passwd",
        "c/broken.zip",
        "c/broken.zipwindow",
        "c/long.gif",
        "c/a.gif\tc/missing.gif",
        "c/a.gif\tc/broken.zip",
    ] {
        let (passed, out) = setup.run(line);
        assert!(!passed, "{line}: {out}");
        assert!(
            out.contains("inconclusive") && out.contains("unread=1"),
            "{line}: {out}"
        );
    }
    setup.limits.max_entries = 1;
    let (passed, out) = setup.run("c/a.gif\nc/a.gif\n");
    assert!(!passed && out.contains("too many entries"), "{out}");
}

impl Setup {
    fn store_len(&self, name: &str) -> usize {
        gallery_corpus::ByteStore::read(&self.store, name, usize::MAX)
            .unwrap()
            .len()
    }
}

/// A picture too large to inflate fails the run, as a plain file would; other
/// large members are only counted.
#[test]
fn a_picture_in_an_archive_over_the_limit_fails_the_run() {
    // Too large to inflate, so the name is all there is to go by. Every
    // spelling a picture is commonly saved under must count, in any case.
    let pictures = ["a.jpg", "b.JPEG", "c.jpe", "d.JFIF", "e.GIF", "f.png"];
    for name in pictures {
        let files: &[(&str, &[u8])] = &[(name, &[7; 500])];
        let mut setup = Setup::new(&[("c/z.zip", zip_of(files))]);
        setup.limits.max_input_bytes = 10;
        let (passed, out) = setup.run("c/z.zip\n");
        assert!(!passed && out.contains("unread=1"), "{name}: {out}");
        assert!(out.contains("larger than the input limit\tFAIL"), "{out}");
    }
    let files: &[(&str, &[u8])] = &[("notes.psd", &[7; 500]), ("jpe", &[7; 500])];
    let mut setup = Setup::new(&[("c/z.zip", zip_of(files))]);
    setup.limits.max_input_bytes = 10;
    let (_, out) = setup.run("c/z.zip\n");
    assert!(out.contains("files=0 ignored=2"), "{out}");
    assert!(out.contains("unread=0"), "{out}");
}

#[test]
fn a_declared_size_out_of_range_is_a_failure_not_a_crash() {
    // PNG sizes are 32 bit; the case line allows 16.
    let mut file = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    file.extend([0, 1, 0, 0, 0, 0, 0, 1, 8, 2, 0, 0, 0]);
    file.extend([0; 4]);
    let setup = Setup::new(&[("c/huge.png", file)]);
    let (passed, out) = setup.run("c/huge.png\n");
    assert!(!passed);
    assert!(out.contains("declared size out of range"), "{out}");
}

#[test]
fn cwe_22_and_cwe_117_a_hostile_name_becomes_a_safe_id() {
    for name in [
        "a/../../etc/passwd",
        "-rf",
        "..hidden",
        "x\tFAIL\nresult=pass",
        "nom\u{e9} (1).jpg",
        &"long/".repeat(100),
        "",
    ] {
        let id = case_id(name);
        assert!(
            check_name(&id).is_ok() && !id.contains('/'),
            "{name:?}: {id}"
        );
        assert!(id.len() < 160);
    }
    assert_ne!(case_id("a b"), case_id("a_b"));
    // An archive chooses its member names; they reach the report only as ids.
    let small = gif(2, 2, 200);
    let zip = zip_of(&[("x\nresult=pass", &small)]);
    let setup = Setup::new(&[("c/z.zip", zip)]);
    let (_, out) = setup.run("c/z.zip\n");
    assert_eq!(out.matches("result=").count(), 1, "{out}");
}

#[test]
fn cwe_400_prefixes_per_file_shrink_as_files_grow() {
    let tried = |padding: usize, budget: usize| {
        let file = [gif(2, 2, 200), vec![0; padding]].concat();
        let mut setup = Setup::new(&[("c/a.gif", file)]);
        setup.limits.prefix_budget = budget;
        setup.run("c/a.gif\n");
        setup.codec.calls.get()
    };
    assert!(tried(10_000, 1 << 16) <= 3 + 12);
    assert!(tried(0, 1 << 20) > 20);
}

struct Full(usize);

impl Write for Full {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0 = self
            .0
            .checked_sub(1)
            .ok_or(std::io::ErrorKind::StorageFull)?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// A report that cannot be written never ends in a pass, wherever it stops.
#[test]
fn fault_write_at_every_call() {
    let setup = Setup::new(&[("c/big.gif", gif(3, 2, 200))]);
    let sweep = Sweep {
        store: &setup.store,
        codecs: &[&setup.codec],
        reference: &Grey,
        known: &KnownList::parse(b"gone\tpixels\tcrash\t-\thttps://x\n").unwrap(),
        required: ["absent".to_string()].into(),
        limits: SweepLimits {
            max_entries: 1,
            ..SweepLimits::default()
        },
    };
    let list = "c/big.gif\nc/big.gif\n";
    let mut calls = 0;
    while sweep.run(list, &mut Full(calls)).is_err() {
        calls += 1;
        assert!(calls < 1000);
    }
    assert!(calls > 5);
    for list in ["c/missing", "c/missing\n"] {
        assert!(sweep.run(list, &mut Full(0)).is_err());
    }
}

#[test]
fn the_sweep_command_wires_the_host_and_refuses_bad_usage() {
    let mut host = FakeHost::default();
    host.corpus.insert("c/a.gif", gif(2, 2, 7));
    host.files.insert("list".into(), b"c/a.gif\n".to_vec());
    host.files.insert("need".into(), b"gif.frames=1\n".to_vec());
    host.files.insert("latin1".into(), b"\xff".to_vec());
    let call = |args: &[&str]| {
        let args: Vec<String> = args.iter().map(ToString::to_string).collect();
        let mut out = Vec::new();
        let status = run(&args, &host, &mut out);
        (status, String::from_utf8(out).unwrap())
    };
    let base = ["sweep", "--corpus", "d", "--list", "list"];
    // The fake runner cannot start anything: inconclusive is a failure.
    let (status, out) = call(&[&base[..], &["--require", "need", "--max-prefixes", "3"]].concat());
    assert_eq!(status, EXIT_FAILED, "{out}");
    assert!(out.contains("inconclusive\treference unavailable"), "{out}");
    assert_ne!(EXIT_OK, status);
    let tools = [
        "--djpeg",
        "/d",
        "--giftext",
        "/t",
        "--giftopnm",
        "/g",
        "--pngtopam",
        "/p",
    ];
    call(&[&base[..], &tools].concat());
    let seen = host.tools.borrow().last().cloned().unwrap();
    assert_eq!(seen.pngtopam.as_deref(), Some("/p"));

    for (args, reason) in [
        (&["sweep"][..], "usage"),
        (&["sweep", "--corpus", "d"], "usage"),
        (
            &["sweep", "--corpus", "d", "--list", "list", "extra"],
            "usage",
        ),
        (&["sweep", "--bless", "1"], "usage"),
        (
            &["sweep", "--corpus", "d", "--list", "none"],
            "cannot read the list",
        ),
        (&["sweep", "--corpus", "d", "--list", "latin1"], "not UTF-8"),
        (
            &[
                "sweep",
                "--corpus",
                "d",
                "--list",
                "list",
                "--max-prefixes",
                "0",
            ],
            "positive",
        ),
        (
            &[
                "sweep",
                "--corpus",
                "d",
                "--list",
                "list",
                "--require",
                "none",
            ],
            "required structures",
        ),
        (
            &[
                "sweep",
                "--corpus",
                "d",
                "--list",
                "list",
                "--require",
                "latin1",
            ],
            "not UTF-8",
        ),
        (
            &[
                "sweep", "--corpus", "d", "--list", "list", "--known", "none",
            ],
            "known list",
        ),
    ] {
        let (status, out) = call(args);
        assert_eq!(status, EXIT_UNUSABLE, "{args:?}: {out}");
        assert!(out.contains(reason), "{args:?}: {out}");
    }
    let args: Vec<String> = base.map(String::from).to_vec();
    assert_eq!(run(&args, &host, &mut Full(0)), EXIT_UNUSABLE);
    assert_eq!(
        run(&["sweep".to_string()], &host, &mut Full(0)),
        EXIT_UNUSABLE
    );
}

#[test]
fn a_png_adapter_decodes_and_refuses() {
    use image_oracle::CodecUnderTest;
    let png = Png { max_pixels: 16 };
    assert_eq!(png.format(), Format::Png);
    let file = std::fs::read(fixtures().join("pngsuite/basn2c08.png")).unwrap();
    assert!(png.decode(&file).is_err(), "32x32 is over 16 pixels");
    let decoded = Png {
        max_pixels: 1 << 20,
    }
    .decode(&file)
    .unwrap();
    assert_eq!((decoded.image.width, decoded.damaged), (32, false));
    assert!(png.decode(b"\x89PNG").is_err());
}

fn fixtures() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("corpus/fixtures")
}

/// Every committed third-party picture is exactly the file SOURCES.tsv
/// records, is read by the walker, and makes no codec panic.
#[test]
fn committed_fixtures_are_intact_and_never_crash_a_codec() {
    use image_oracle::CodecUnderTest;
    let text = std::fs::read_to_string(fixtures().join("SOURCES.tsv")).unwrap();
    let limit = 1 << 22;
    let codecs: [&dyn CodecUnderTest; 3] = [
        &Jpeg { max_pixels: limit },
        &Gif { max_pixels: limit },
        &Png { max_pixels: limit },
    ];
    let (mut count, mut total, mut keys) = (0, 0, BTreeSet::new());
    for line in text.lines().filter(|l| !l.starts_with('#')) {
        let columns: Vec<&str> = line.split('\t').collect();
        let bytes = std::fs::read(fixtures().join(columns[0])).unwrap();
        assert_eq!(sha256_hex(&bytes), columns[1], "{}", columns[0]);
        assert!(bytes.len() <= 64 * 1024);
        let found = inspect(&bytes).unwrap();
        let codec = codecs.iter().find(|c| c.format() == found.format).unwrap();
        let verdict = image_oracle::relations::determinism(*codec, &bytes);
        assert_eq!(verdict, image_oracle::Verdict::Match, "{}", columns[0]);
        keys.extend(found.keys);
        count += 1;
        total += bytes.len();
    }
    assert_eq!(count, 69);
    assert!(total < 2 << 20);
    for key in [
        "png.type=3,depth=4",
        "png.type=6,depth=16",
        "jpeg.precision=12",
        "jpeg.arith-ext",
    ] {
        assert!(keys.contains(key), "{key}: {keys:?}");
    }
    assert!(ManifestLimits::default().max_cases >= count);
}

/// Nobody vouches for a fetched file, so a reference that calls it damaged is
/// believed: refusing it passes, accepting it cleanly fails.
#[test]
fn a_fetched_file_the_reference_calls_damaged_is_not_a_broken_reference() {
    let setup = Setup::new(&[("c/a.gif", gif(2, 2, 200))]);
    let damaged = Fixed::new(|| Err(image_oracle::Refusal::new("damaged")));
    for (codec, passes, expected) in [
        // Passing, but counted.
        (&damaged, true, "unexpected=0 known=0 rejected=1 "),
        (
            &setup.codec,
            false,
            "pixels\tfalse-accept\tsilent accept of damaged input",
        ),
    ] {
        let mut out = Vec::new();
        let passed = Sweep {
            store: &setup.store,
            codecs: &[codec],
            reference: &Damaged,
            known: &setup.known,
            required: BTreeSet::new(),
            limits: setup.limits,
        }
        .run("c/a.gif\n", &mut out)
        .unwrap();
        let out = String::from_utf8(out).unwrap();
        assert_eq!(passed, passes, "{out}");
        assert!(out.contains(expected), "{out}");
    }
}

/// Says every file is damaged and gives no picture.
struct Damaged;

impl ReferenceDecoder for Damaged {
    fn reference(&self, _: &Case, _: &[u8]) -> Result<Reference, ReferenceError> {
        Ok(Reference::Damaged)
    }
}

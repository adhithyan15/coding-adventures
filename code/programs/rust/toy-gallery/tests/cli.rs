//! The commands over a host made of memory.

// Test code may relax the BR10 no-panic and numeric sets (section 3.9).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unreachable,
    clippy::indexing_slicing,
    clippy::string_slice,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::integer_division_remainder_used,
    clippy::let_underscore_must_use,
    clippy::panic_in_result_fn
)]

mod support;

use std::cell::RefCell;
use std::io::Write;

use gallery_corpus::{ByteStore, Manifest, StoreError};
use image_oracle_process::{ProcessOutput, ProcessRunner, RunError};
use support::{gif, FakeHost, Rng, Runner};
use toy_gallery::app::{Clock, GalleryStore};
use toy_gallery::cli::{run, Host, ToolPaths, EXIT_FAILED, EXIT_OK, EXIT_UNUSABLE};

fn call(host: &FakeHost, args: &[&str]) -> (u8, String) {
    let args: Vec<String> = args.iter().map(ToString::to_string).collect();
    let mut out = Vec::new();
    let status = run(&args, host, &mut out);
    (status, String::from_utf8(out).unwrap())
}

/// A host holding one committed case and one upload.
fn host() -> FakeHost {
    let root = support::corpus_dir();
    let manifest = std::fs::read_to_string(root.join("manifest.tsv")).unwrap();
    let line = manifest
        .lines()
        .find(|l| l.starts_with("gif-solid-2c-1x1\t"))
        .unwrap();
    let parsed = Manifest::parse(line.as_bytes(), &Default::default()).unwrap();
    let case = &parsed.cases()[0];
    let mut host = FakeHost::default();
    host.corpus.insert("manifest.tsv", line.as_bytes().to_vec());
    for name in [&case.input, &case.reference] {
        host.corpus
            .insert(name, std::fs::read(root.join(name)).unwrap());
    }
    host.files.insert("dir/cat.gif".into(), gif(4, 3, 1));
    host
}

#[test]
fn check_reports_pass_and_failure() {
    let mut host = host();
    let (status, out) = call(&host, &["check", "--corpus", "c"]);
    assert_eq!(status, EXIT_OK, "{out}");
    assert_eq!(out, "checks=3 unexpected=0 known=0 stale=0 result=pass\n");

    let row = "gif-solid-2c-1x1\tpixels\tmismatch\t-\thttps://x\n";
    host.files.insert("known".into(), row.into());
    let (status, out) = call(&host, &["check", "--corpus", "c", "--known", "known"]);
    assert_eq!(status, EXIT_FAILED);
    assert!(out.contains("stale known row"));

    // Asking for external decoders that cannot run is a failed run.
    let args = [
        "check",
        "--corpus",
        "c",
        "--djpeg",
        "/d",
        "--giftext",
        "/t",
        "--giftopnm",
        "/g",
        "--prefix-step",
        "9",
    ];
    let (status, out) = call(&host, &args);
    assert_eq!(status, EXIT_FAILED);
    assert!(out.contains("inconclusive\treference unavailable"), "{out}");
    let expected = ToolPaths {
        djpeg: Some("/d".into()),
        giftext: Some("/t".into()),
        giftopnm: Some("/g".into()),
        pngtopam: None,
    };
    assert_eq!(host.tools.borrow().as_slice(), [expected]);
}

#[test]
fn ingest_posts_and_refuses() {
    let mut host = host();
    let (status, out) = call(
        &host,
        &["ingest", "--gallery", "g", "--caption", "hi", "dir/cat.gif"],
    );
    assert_eq!(status, EXIT_OK, "{out}");
    assert!(
        out.starts_with("posted ") && out.ends_with(" 4x3\n"),
        "{out}"
    );
    let record = host
        .shelf
        .items
        .borrow()
        .iter()
        .find(|(k, _)| k.ends_with(".post"))
        .unwrap()
        .1
        .clone();
    assert_eq!(record, b"v1\t4\t3\t1234\tcat.gif\thi\n");

    host.files.insert("x.png".into(), b"\x89PNG".to_vec());
    let (status, out) = call(&host, &["ingest", "--gallery", "g", "--", "x.png"]);
    assert_eq!(
        (status, out.as_str()),
        (EXIT_FAILED, "not posted: not a JPEG or GIF\n")
    );
}

#[test]
fn unusable_commands_exit_two_with_a_reason() {
    let mut host = host();
    host.files.insert("bad".into(), b"nope".to_vec());
    let cases: [(&[&str], &str); 16] = [
        (&[], "usage"),
        (&["serve"], "usage"),
        (&["ingest"], "usage"),
        (&["ingest", "--gallery", "g"], "usage"),
        (&["ingest", "--gallery", "g", "a", "b"], "usage"),
        (&["ingest", "--gallery"], "usage"),
        (
            &["ingest", "--gallery", "g", "--gallery", "h", "f"],
            "usage",
        ),
        (
            &["ingest", "--gallery", "g", "missing"],
            "cannot read the upload",
        ),
        (&["check"], "usage"),
        (&["check", "--corpus", "c", "extra"], "usage"),
        (&["check", "--bless", "1"], "usage"),
        (
            &["check", "--corpus", "c", "--prefix-step", "0"],
            "--prefix-step",
        ),
        (
            &["check", "--corpus", "c", "--prefix-step", "x"],
            "--prefix-step",
        ),
        (
            &["check", "--corpus", "c", "--known", "missing"],
            "cannot read the known list",
        ),
        (
            &["check", "--corpus", "c", "--known", "bad"],
            "known list line 1",
        ),
        (&["check", "--corpus", "c", "--prefix-step"], "usage"),
    ];
    for (args, reason) in cases {
        let (status, out) = call(&host, args);
        assert_eq!(status, EXIT_UNUSABLE, "{args:?}");
        assert!(out.contains(reason), "{args:?}: {out}");
    }
    host.corpus = Default::default();
    let (status, out) = call(&host, &["check", "--corpus", "c"]);
    assert_eq!(
        (status, out.as_str()),
        (EXIT_UNUSABLE, "corpus store: not found\n")
    );
    host.gallery_fails = true;
    let (status, out) = call(&host, &["ingest", "--gallery", "g", "dir/cat.gif"]);
    assert_eq!(status, EXIT_UNUSABLE);
    assert!(out.contains("cannot open the gallery"));
}

struct Broken(bool);

impl Write for Broken {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        if self.0 {
            Ok(b.len())
        } else {
            Err(std::io::ErrorKind::BrokenPipe.into())
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Err(std::io::ErrorKind::BrokenPipe.into())
    }
}

#[test]
fn fault_write_every_call_site() {
    // A report that cannot be delivered is never a pass: fail the write, then
    // the flush.
    let args: Vec<String> = ["check", "--corpus", "c"].map(String::from).to_vec();
    for write_ok in [false, true] {
        assert_eq!(run(&args, &host(), &mut Broken(write_ok)), EXIT_UNUSABLE);
    }
}

#[test]
fn fault_write_seeded_schedules() {
    for seed in 0..32 {
        let mut rng = Rng::new(seed);
        let ok = rng.below(2) == 0;
        let args = vec!["nonsense".to_string()];
        assert_eq!(
            run(&args, &host(), &mut Broken(ok)),
            EXIT_UNUSABLE,
            "seed {seed}"
        );
    }
}

/// A host whose chosen calls fail, over a healthy one.
struct Flaky {
    inner: FakeHost,
    calls: RefCell<Vec<&'static str>>,
    fail: Box<dyn Fn(usize) -> Option<StoreError>>,
}

impl Flaky {
    fn new(fail: impl Fn(usize) -> Option<StoreError> + 'static) -> Self {
        let mut inner = host();
        inner.files.insert("known".into(), b"# none\n".to_vec());
        Self {
            inner,
            calls: RefCell::new(Vec::new()),
            fail: Box::new(fail),
        }
    }

    fn next(&self, what: &'static str) -> Option<StoreError> {
        let index = self.calls.borrow().len();
        self.calls.borrow_mut().push(what);
        (self.fail)(index)
    }
}

impl Clock for Flaky {
    fn now_ms(&self) -> u64 {
        // A clock cannot fail; its fault is an extreme value.
        self.next("clock").map_or(1, |_| u64::MAX)
    }
}

/// A store that fails every read with one error.
struct Dead(StoreError);

impl ByteStore for Dead {
    fn read(&self, _: &str, _: usize) -> Result<Vec<u8>, StoreError> {
        Err(self.0)
    }
}

impl Host for Flaky {
    fn corpus(&self, dir: &str) -> Box<dyn ByteStore> {
        match self.next("corpus") {
            Some(error) => Box::new(Dead(error)),
            None => self.inner.corpus(dir),
        }
    }

    fn gallery(&self, dir: &str) -> Result<Box<dyn GalleryStore>, StoreError> {
        match self.next("gallery") {
            Some(error) => Err(error),
            None => self.inner.gallery(dir),
        }
    }

    fn file(&self, path: &str, max: usize) -> Result<Vec<u8>, StoreError> {
        match self.next("file") {
            Some(error) => Err(error),
            None => self.inner.file(path, max),
        }
    }

    fn runner(&self, tools: &ToolPaths) -> Box<dyn ProcessRunner> {
        match self.next("runner") {
            Some(_) => Box::new(Runner(Err(RunError::Io))),
            None => self.inner.runner(tools),
        }
    }
}

const CHECK: [&str; 5] = ["check", "--corpus", "c", "--known", "known"];
const INGEST: [&str; 4] = ["ingest", "--gallery", "g", "dir/cat.gif"];

fn flaky_call(host: &Flaky, args: &[&str]) -> (u8, String) {
    let args: Vec<String> = args.iter().map(ToString::to_string).collect();
    let mut out = Vec::new();
    let status = run(&args, host, &mut out);
    (status, String::from_utf8(out).unwrap())
}

#[test]
fn fault_host_every_call_site() {
    for (args, sites) in [
        (CHECK.as_slice(), vec!["file", "corpus"]),
        (INGEST.as_slice(), vec!["file", "gallery", "clock"]),
    ] {
        let clean = Flaky::new(|_| None);
        assert_eq!(flaky_call(&clean, args).0, EXIT_OK);
        assert_eq!(*clean.calls.borrow(), sites);
        for (at, site) in sites.iter().enumerate() {
            for error in [StoreError::Io, StoreError::NotFound, StoreError::BadName] {
                let host = Flaky::new(move |call| (call == at).then_some(error));
                let (status, out) = flaky_call(&host, args);
                let expected = if *site == "clock" {
                    EXIT_OK
                } else {
                    EXIT_UNUSABLE
                };
                assert_eq!(status, expected, "{site} {error:?} {out}");
            }
        }
    }
}

#[test]
fn fault_host_seeded_schedules() {
    for seed in 0..32u64 {
        for args in [CHECK.as_slice(), INGEST.as_slice()] {
            let host = Flaky::new(move |call| {
                (Rng::new(seed * 8 + call as u64).below(3) == 0).then_some(StoreError::Io)
            });
            let (status, out) = flaky_call(&host, args);
            assert!(!out.is_empty(), "seed {seed}");
            let calls = host.calls.borrow();
            let failed = calls
                .iter()
                .enumerate()
                .any(|(i, site)| *site != "clock" && Rng::new(seed * 8 + i as u64).below(3) == 0);
            assert_eq!(status == EXIT_OK, !failed, "seed {seed} {out}");
        }
    }
}

#[test]
fn fault_bytestore_every_call_site() {
    // The corpus store fails for the manifest; per-file faults are exercised
    // against the same trait in image-oracle.
    for error in [
        StoreError::Io,
        StoreError::BadName,
        StoreError::TooLarge { limit: 0 },
    ] {
        let host = Flaky::new(move |call| (call == 1).then_some(error));
        let (status, out) = flaky_call(&host, &CHECK);
        assert_eq!(
            (status, out),
            (EXIT_UNUSABLE, format!("corpus store: {error}\n"))
        );
    }
}

#[test]
fn fault_bytestore_seeded_schedules() {
    for seed in 0..32 {
        let mut host = host();
        let names = ["gif/gif-solid-2c-1x1.gif", "gif/gif-solid-2c-1x1.ppm"];
        let mut rng = Rng::new(seed);
        // Replace one of the two files with seeded bytes.
        let bytes: Vec<u8> = (0..rng.below(60)).map(|_| rng.next() as u8).collect();
        host.corpus.insert(names[rng.below(2)], bytes);
        let (status, out) = call(&host, &["check", "--corpus", "c"]);
        assert_eq!(status, EXIT_FAILED, "seed {seed}");
        assert!(out.contains("inconclusive"), "{out}");
    }
}

fn answer(seed: u64) -> Result<ProcessOutput, RunError> {
    match seed % 6 {
        0 => Err(RunError::Spawn),
        1 => Err(RunError::Timeout),
        2 => Err(RunError::OutputTooLarge),
        3 => Err(RunError::Io),
        4 => Ok(ProcessOutput {
            status: None,
            stdout: Vec::new(),
            stderr: Vec::new(),
        }),
        _ => Ok(ProcessOutput {
            status: Some(0),
            stdout: b"short".to_vec(),
            stderr: Vec::new(),
        }),
    }
}

/// `check` with a tool, the runner giving `answer(seed)`.
fn check_with_runner(seed: u64) -> (u8, String) {
    let host = Answering {
        inner: host(),
        seed,
    };
    let args: Vec<String> = ["check", "--corpus", "c", "--giftopnm", "/g"]
        .map(String::from)
        .to_vec();
    let mut out = Vec::new();
    let status = run(&args, &host, &mut out);
    (status, String::from_utf8(out).unwrap())
}

struct Answering {
    inner: FakeHost,
    seed: u64,
}

impl Clock for Answering {
    fn now_ms(&self) -> u64 {
        0
    }
}

impl Host for Answering {
    fn corpus(&self, dir: &str) -> Box<dyn ByteStore> {
        self.inner.corpus(dir)
    }

    fn gallery(&self, dir: &str) -> Result<Box<dyn GalleryStore>, StoreError> {
        self.inner.gallery(dir)
    }

    fn file(&self, path: &str, max: usize) -> Result<Vec<u8>, StoreError> {
        self.inner.file(path, max)
    }

    fn runner(&self, _: &ToolPaths) -> Box<dyn ProcessRunner> {
        Box::new(Runner(answer(self.seed)))
    }
}

#[test]
fn fault_processrunner_every_call_site() {
    for fault in 0..6 {
        let (status, out) = check_with_runner(fault);
        assert_eq!(status, EXIT_FAILED, "{fault}");
        assert!(out.contains("pixels\tinconclusive"), "{out}");
    }
}

#[test]
fn fault_processrunner_seeded_schedules() {
    for seed in 0..32 {
        assert_eq!(
            check_with_runner(seed),
            check_with_runner(seed % 6),
            "seed {seed}"
        );
        assert_eq!(check_with_runner(seed).0, EXIT_FAILED);
    }
}

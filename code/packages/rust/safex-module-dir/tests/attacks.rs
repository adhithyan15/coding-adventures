//! SAFEX23 §11.6 against the directory loader, on real files.

#![cfg(unix)]

use safex_lang::{compile_with, Code, Lock, Modules, Options, Parameters};
use safex_module_dir::{DirectoryLoader, LoadError, ModuleId, ModuleLoader};
use std::fs;
use std::os::unix::fs::symlink;
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};

/// Run `work` on a helper thread and fail if it has not ended. No test here
/// judges how fast the machine is: this is only a backstop against an open or
/// a read that would never return.
fn ends<R: Send + 'static>(what: &str, work: impl FnOnce() -> R + Send + 'static) -> R {
    let (ended, wait) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = ended.send(work());
    });
    // A panic in `work` drops the sender, and is reported here too.
    wait.recv_timeout(std::time::Duration::from_secs(60))
        .unwrap_or_else(|e| panic!("{what}: {e}"))
}

/// Sets the flag when dropped, so that a racing writer also stops if the
/// reading side fails; otherwise the scope would wait for it for ever.
struct Stop<'a>(&'a AtomicBool);

impl Drop for Stop<'_> {
    fn drop(&mut self) {
        self.0.store(true, SeqCst);
    }
}

/// A directory of this test's own, removed when dropped.
struct Temp(PathBuf);

impl Temp {
    fn new() -> Temp {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let path = std::env::temp_dir().join(format!(
            "smd-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, SeqCst)
        ));
        fs::create_dir(&path).expect("a fresh directory");
        Temp(path)
    }

    fn write(&self, name: &str, text: &str) -> PathBuf {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().expect("parent")).expect("directories");
        fs::write(&path, text).expect("write");
        path
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn id(name: &str) -> ModuleId {
    ModuleId::parse(name).expect("a module name")
}

/// A root, and beside it a file the loader must never read.
fn world() -> (Temp, Temp, DirectoryLoader) {
    let root = Temp::new();
    let outside = Temp::new();
    outside.write("secret.safex", "SECRET");
    root.write("good.safex", "snippet g:\n    \"good\"\n");
    let loader = DirectoryLoader::open(&root.0).expect("opens");
    (root, outside, loader)
}

fn refused(loader: &DirectoryLoader, name: &str) -> String {
    match loader.load(&id(name), 1000) {
        Err(LoadError::Refused(why)) => why,
        other => panic!("{name}: {other:?}"),
    }
}

#[test]
fn a_module_is_the_file_of_its_name() {
    let (root, _outside, loader) = world();
    root.write("acme/time/clock.safex", "c");
    assert_eq!(loader.load(&id("acme/time/clock"), 10), Ok(b"c".to_vec()));
    assert_eq!(loader.load(&id("missing"), 10), Err(LoadError::NotFound));
    assert_eq!(loader.load(&id("acme/none"), 10), Err(LoadError::NotFound));
    assert_eq!(loader.load(&id("none/none"), 10), Err(LoadError::NotFound));
    // Only `.safex` files are modules.
    root.write("plain", "p");
    assert_eq!(loader.load(&id("plain"), 10), Err(LoadError::NotFound));
    // A file is not a directory.
    refused(&loader, "plain/x");
}

#[test]
fn names_cannot_climb_out() {
    for name in ["..", "../secret", "a/../secret", "/etc/passwd", "a\0b", "."] {
        assert!(ModuleId::parse(name).is_err(), "{name:?}");
    }
}

#[test]
fn every_symbolic_link_is_refused() {
    let (root, outside, loader) = world();
    // Inside the root, to a file inside the root.
    symlink(root.0.join("good.safex"), root.0.join("inside.safex")).unwrap();
    // To a file outside, absolutely and relatively.
    symlink(outside.0.join("secret.safex"), root.0.join("out.safex")).unwrap();
    let relative = Path::new("..")
        .join(outside.0.file_name().unwrap())
        .join("secret.safex");
    symlink(relative, root.0.join("rel.safex")).unwrap();
    // A directory that is a link, inside and outside.
    root.write("real/m.safex", "m");
    symlink(root.0.join("real"), root.0.join("alias")).unwrap();
    symlink(&outside.0, root.0.join("away")).unwrap();
    // A device, reachable only through a link without privileges.
    symlink("/dev/zero", root.0.join("zero.safex")).unwrap();
    // A link to nothing is refused, not reported missing.
    symlink("/nonexistent", root.0.join("dangling.safex")).unwrap();
    for name in [
        "inside",
        "out",
        "rel",
        "alias/m",
        "away/secret",
        "zero",
        "dangling",
    ] {
        let why = refused(&loader, name);
        assert!(why.contains("link"), "{name}: {why}");
    }
    assert_eq!(loader.load(&id("real/m"), 10), Ok(b"m".to_vec()));
}

/// A second name for a file outside the root reads as that file.
#[test]
fn a_hard_link_is_refused() {
    let (root, outside, loader) = world();
    fs::hard_link(outside.0.join("secret.safex"), root.0.join("hard.safex")).unwrap();
    assert_eq!(loader.load(&id("hard"), 1000), Err(LoadError::HardLinked));

    // The diagnostic holds nothing of the file.
    let source = "use x from \"hard\"\npattern p:\n    whole text\n    x\n";
    let e = compile_with(
        source,
        None,
        &Parameters::new(),
        &Options::default(),
        &Modules::from_loader(&loader),
    )
    .map(|_| ())
    .expect_err("refused");
    assert_eq!(e.codes(), [Code::Loader]);
    assert!(!e.render(source).contains("SECRET"), "{e}");

    let trusting = DirectoryLoader::open(&root.0)
        .expect("opens")
        .allowing_hard_links();
    assert_eq!(trusting.load(&id("hard"), 1000), Ok(b"SECRET".to_vec()));
    // Links are still refused by the loader that trusts hard links.
    symlink(outside.0.join("secret.safex"), root.0.join("soft.safex")).unwrap();
    assert!(trusting.load(&id("soft"), 1000).is_err());
}

#[test]
fn only_regular_files_and_no_open_blocks() {
    let (root, _outside, loader) = world();
    let fifo = root.0.join("pipe.safex");
    let made = std::process::Command::new("mkfifo")
        .arg(&fifo)
        .status()
        .expect("mkfifo runs");
    assert!(made.success());
    let _socket = UnixListener::bind(root.0.join("sock.safex")).expect("binds");
    fs::create_dir(root.0.join("dir.safex")).unwrap();
    ends("an open blocked", move || {
        assert_eq!(refused(&loader, "pipe"), "it is not a regular file");
        refused(&loader, "sock");
        assert_eq!(refused(&loader, "dir"), "it is not a regular file");
    });
}

#[test]
fn reads_are_capped() {
    let (root, _outside, loader) = world();
    root.write("ten.safex", "0123456789");
    assert_eq!(loader.load(&id("ten"), 10).map(|b| b.len()), Ok(10));
    assert_eq!(loader.load(&id("ten"), 9), Err(LoadError::TooLarge));
    assert_eq!(loader.load(&id("ten"), 0), Err(LoadError::TooLarge));
    // A sparse 8 GiB file is refused by its size, without being read.
    let huge = fs::File::create(root.0.join("huge.safex")).unwrap();
    huge.set_len(8 << 30).unwrap();
    assert_eq!(
        ends("a huge file was read", move || loader
            .load(&id("huge"), 1000)),
        Err(LoadError::TooLarge)
    );
}

#[test]
fn the_root_is_a_handle_and_not_a_path() {
    let (root, _outside, loader) = world();
    let elsewhere = Temp::new();
    let moved = elsewhere.0.join("moved");
    fs::rename(&root.0, &moved).unwrap();
    // The path now names a different directory with different content.
    fs::create_dir(&root.0).unwrap();
    fs::write(root.0.join("good.safex"), "other").unwrap();
    assert_eq!(
        loader.load(&id("good"), 100),
        Ok(b"snippet g:\n    \"good\"\n".to_vec())
    );
    assert!(DirectoryLoader::open(root.0.join("good.safex")).is_err());
    assert!(DirectoryLoader::open(root.0.join("none")).is_err());
}

/// How many times a race is tried: at least, and at most while one of the two
/// outcomes has not been seen. A count and not a time, so a slow machine runs
/// the same race as a fast one.
const RACE_AT_LEAST: u32 = 4_000;
const RACE_AT_MOST: u32 = 2_000_000;

/// Swap a file, and a directory, with links to outside while loading.
/// Whatever the timing, nothing outside is returned.
#[test]
fn swapping_names_for_links_cannot_leak() {
    let (root, outside, loader) = world();
    outside.write("sub/m.safex", "SECRET");
    root.write("race.safex", "ours");
    root.write("d/m.safex", "ours");
    let stop = AtomicBool::new(false);
    let mut seen = [0_u32; 2];
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let at = |n: &str| root.0.join(n);
            while !stop.load(SeqCst) {
                symlink(outside.0.join("secret.safex"), at("tmp")).unwrap();
                fs::rename(at("tmp"), at("race.safex")).unwrap();
                fs::write(at("tmp"), "ours").unwrap();
                fs::rename(at("tmp"), at("race.safex")).unwrap();
                fs::rename(at("d"), at("d_real")).unwrap();
                symlink(outside.0.join("sub"), at("d")).unwrap();
                fs::remove_file(at("d")).unwrap();
                fs::rename(at("d_real"), at("d")).unwrap();
            }
        });
        let _stop = Stop(&stop);
        let mut tries = 0;
        while tries < RACE_AT_LEAST || (tries < RACE_AT_MOST && seen.contains(&0)) {
            tries += 1;
            for name in ["race", "d/m"] {
                match loader.load(&id(name), 100) {
                    Ok(bytes) => {
                        assert_eq!(bytes, b"ours", "{name}");
                        seen[0] += 1;
                    }
                    Err(LoadError::Refused(_) | LoadError::NotFound) => seen[1] += 1,
                    Err(other) => panic!("{other:?}"),
                }
            }
        }
    });
    println!("race: {} read, {} refused", seen[0], seen[1]);
    assert!(seen[0] > 0 && seen[1] > 0);
}

/// A **known limitation**, pinned so that it stays visible (CWE-62, CWE-200).
///
/// The loader can only ask how many names a file has *now*. A link into the
/// root is refused while the outside name exists. When the owner of the
/// outside file removes or replaces that name (an atomic save, a deletion,
/// log rotation), the link in the root is the only name left. Nothing tells it
/// apart from an ordinary module, so it loads, with the old contents. No race
/// is involved. If this test ever fails because the load is refused, the
/// limitation has been closed: update the README, the crate documentation and
/// SAFEX23 §7.3.
#[test]
fn a_link_outlives_the_outside_name_and_then_loads() {
    type Retire = fn(&Path, &Temp);
    let atomic_save: Retire = |secret, outside| {
        let new = outside.write("new.tmp", "NEW");
        fs::rename(new, secret).unwrap();
    };
    let deletion: Retire = |secret, _| fs::remove_file(secret).unwrap();
    for retire in [atomic_save, deletion] {
        let (root, outside, loader) = world();
        let secret = outside.0.join("secret.safex");
        fs::hard_link(&secret, root.0.join("x.safex")).unwrap();
        assert_eq!(loader.load(&id("x"), 1000), Err(LoadError::HardLinked));
        retire(&secret, &outside);
        assert_eq!(loader.load(&id("x"), 1000), Ok(b"SECRET".to_vec()));
    }
}

/// What the loads saw while a writer swapped a hard link in and out.
#[derive(Debug, Default)]
struct Swapped {
    /// The module's own text.
    ours: u32,
    /// Any refusal.
    refused: u32,
    /// Anything else, which can only be the outside file.
    outside: u32,
}

/// How many loads each hard-link race is given at least. At 4000 a loader
/// without its first wait passed about one run in five; at this count it
/// failed 18 to 20 runs of 20, by machine. One green run proves little: run
/// it many times.
const HARD_LINK_RACE_AT_LEAST: u32 = 30_000;

/// One round of a writer below the root: the directory and the outside file.
type Writer = fn(&Path, &Path);

/// Links the outside file in under the module's name by a rename, and at once
/// renames an ordinary file over it.
fn rename_over(root: &Path, secret: &Path) {
    fs::hard_link(secret, root.join("tmp")).unwrap();
    fs::rename(root.join("tmp"), root.join("race.safex")).unwrap();
    fs::write(root.join("tmp"), "ours").unwrap();
    fs::rename(root.join("tmp"), root.join("race.safex")).unwrap();
}

/// Removes the name and links the outside file in **again** under it, twice,
/// before an ordinary file is renamed over it: the file's names change
/// between the loader's looks, which only its change time shows.
fn link_again(root: &Path, secret: &Path) {
    for _ in 0..2 {
        fs::remove_file(root.join("race.safex")).unwrap();
        fs::hard_link(secret, root.join("race.safex")).unwrap();
    }
    fs::write(root.join("tmp"), "ours").unwrap();
    fs::rename(root.join("tmp"), root.join("race.safex")).unwrap();
}

/// LOW-B, the race itself. The outside file keeps its outside name
/// throughout, so it is never a file with one name below the root. `enough`
/// says when the loads have seen enough; they are tried at least
/// `HARD_LINK_RACE_AT_LEAST` and at most `RACE_AT_MOST` times.
fn swap_a_hard_link(writer: Writer, trusting: bool, enough: fn(&Swapped) -> bool) -> Swapped {
    let (root, outside, loader) = world();
    let loader = if trusting {
        loader.allowing_hard_links()
    } else {
        loader
    };
    root.write("race.safex", "ours");
    let stop = AtomicBool::new(false);
    let mut seen = Swapped::default();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let secret = outside.0.join("secret.safex");
            while !stop.load(SeqCst) {
                writer(&root.0, &secret);
            }
        });
        let _stop = Stop(&stop);
        let mut tries = 0;
        while tries < HARD_LINK_RACE_AT_LEAST || (tries < RACE_AT_MOST && !enough(&seen)) {
            tries += 1;
            match loader.load(&id("race"), 100) {
                Ok(bytes) if bytes == b"ours" => seen.ours += 1,
                Ok(_) => seen.outside += 1,
                Err(LoadError::HardLinked | LoadError::Refused(_) | LoadError::NotFound) => {
                    seen.refused += 1
                }
                Err(other) => panic!("{other:?}"),
            }
        }
    });
    seen
}

/// The loads of the guarded loader against `writer`: the outside file is
/// never among them, and both other outcomes are.
fn never_the_outside_file(writer: Writer) {
    let seen = swap_a_hard_link(writer, false, |seen| {
        seen.outside > 0 || (seen.ours > 0 && seen.refused > 0)
    });
    println!("hard link race: {seen:?}");
    assert_eq!(seen.outside, 0);
    assert!(seen.ours > 0 && seen.refused > 0);
}

/// LOW-B: however the swap is timed, the outside file is not returned.
///
/// This writer once got it some 1 to 14 times in 4000 loads on Linux 6.18
/// (ext4): a rename over the name takes the old file's count down *before*
/// the name means the new file, and both looks of the loader fitted in
/// between. The loader now waits for the directory before it asks the name
/// (the first `settle` in `unix.rs`).
///
/// **What this test can and cannot show** (measured by breaking the loader on
/// purpose, 20 runs each; the figures are in the changelog). It is the canary
/// for the *first* `settle`: without it this test failed 18 to 20 runs of 20. It does
/// not notice a loader without the second `settle`, or one that judges its
/// first look twice: those windows are argued from how ext4 orders a rename,
/// were never hit, and are held by the deterministic tests in `unix.rs`
/// (`a_load_takes_its_looks_in_order`, `a_load_judges_the_answer_of_each_look`).
#[test]
fn swapping_in_a_hard_link_cannot_leak() {
    never_the_outside_file(rename_over);
}

/// The same for a writer that links the file in again between the looks.
#[test]
fn linking_a_file_in_again_cannot_leak() {
    never_the_outside_file(link_again);
}

/// The control for the two tests above: the same races against the loader
/// that trusts hard links **do** return the outside file. So each writer
/// really puts that file under the name while loads are made, and a zero
/// above is the loader's doing and not a writer that never got there.
#[test]
fn the_hard_link_race_reaches_a_loader_that_trusts_links() {
    for (name, writer) in [
        ("rename over", rename_over as Writer),
        ("link again", link_again),
    ] {
        let seen = swap_a_hard_link(writer, true, |seen| seen.outside > 0);
        println!("hard link race, {name}, links trusted: {seen:?}");
        assert!(seen.outside > 0, "{name}");
    }
}

#[test]
fn a_compilation_reads_from_the_directory() {
    let (root, outside, loader) = world();
    let source = "use g from \"good\"\npattern p:\n    whole text\n    g\n";
    let compile = |source: &str, modules: &Modules<'_>| {
        compile_with(
            source,
            None,
            &Parameters::new(),
            &Options::default(),
            modules,
        )
        .map_err(|e| e.codes())
    };
    let modules = Modules::from_loader(&loader);
    let p = compile(source, &modules).expect("compiles");
    assert_eq!(p.is_match("good"), Ok(true));

    let mut lock = Lock::current();
    lock.pin("good", b"snippet g:\n    \"good\"\n").unwrap();
    assert!(compile(source, &modules.pinned(&lock)).is_ok());
    root.write("good.safex", "snippet g:\n    \"evil\"\n");
    assert_eq!(
        compile(source, &modules.pinned(&lock)).err(),
        Some(vec![Code::LockMismatch])
    );

    symlink(outside.0.join("secret.safex"), root.0.join("link.safex")).unwrap();
    for (import, code) in [
        ("link", Code::Loader),
        ("missing", Code::Loader),
        ("../secret", Code::ModuleName),
    ] {
        let source = source.replace("\"good\"", &format!("\"{import}\""));
        assert_eq!(
            compile(&source, &modules).err(),
            Some(vec![code]),
            "{import}"
        );
    }
}

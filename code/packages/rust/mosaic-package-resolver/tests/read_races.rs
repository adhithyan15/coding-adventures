#![allow(clippy::result_large_err)] // The public `LayoutResolveError` is what these tests examine.
//! # A file swapped while it is being read (#22496 review)
//!
//! The resolver checks a package file, then opens it. Between the two, the
//! package's author can swap the file for something else:
//!
//! | swapped for                  | before the review's fix        | test |
//! |------------------------------|--------------------------------|------|
//! | a link to a file outside     | read: 24 of 53,395 resolutions | `a_file_swapped_for_a_link_out_is_never_read` |
//! |                              | returned the outside file      |      |
//! | a FIFO                       | the open blocked for ever, on  | `a_file_swapped_for_a_fifo_never_blocks` |
//! |                              | the first try                  |      |
//!
//! (CWE-367, then CWE-59 and CWE-835.) The fix opens the file with
//! `O_NOFOLLOW | O_NONBLOCK` and checks the open handle is the very file
//! that was checked; the deterministic halves of that are unit tests in
//! `src/lib.rs`. These run the real race for a few seconds each. A race
//! test can only fail when it catches the bug, never when the code is
//! right, so a pass here is evidence, not proof: the deterministic tests
//! are what pin each check. The reviewer's 40 s and 60 s runs of the same
//! races (47,807 and 28,097 resolutions) passed on the fixed code.
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use mosaic_package_resolver::LayoutPackageResolver;
use tempfile::TempDir;

const PKG: &str = "mosaic-pkg-race";
/// How long each race runs.
const RACE: Duration = Duration::from_secs(4);

/// `root/packages/PKG`, exporting `C`. Returns (search root, `src`).
fn write_package(root: &Path) -> (PathBuf, PathBuf) {
    let search = root.join("packages");
    let src = search.join(PKG).join("src");
    fs::create_dir_all(&src).unwrap();
    fs::write(
        search.join(PKG).join("mosaic-package.toml"),
        format!(
            "[package]\nname = \"{PKG}\"\nversion = \"0.1.0\"\ndescription = \"t\"\n\
             license = \"MIT\"\n\n[components]\nexports = [\"C\"]\n\n\
             [dependencies]\n\n[kernel]\nversion = \"1\"\n"
        ),
    )
    .unwrap();
    fs::write(src.join("C.mil"), "component C { }").unwrap();
    (search, src)
}

/// The resolved layout, printed, or the error, printed.
fn resolve(search: &Path) -> Result<String, String> {
    let ast = moslayout_compiler::parse_layout(&format!("layout Demo {{ pkg::{PKG}::C {{ }} }}"))
        .expect("consumer parses");
    let mut layout = moslayout_compiler::analyze(&ast).expect("consumer analyzes");
    LayoutPackageResolver::new(vec![search.to_path_buf()])
        .resolve(&mut layout)
        .map_err(|e| e.to_string())?;
    Ok(format!("{layout:?}"))
}

/// Run `swap` on its own thread until `body` has run for [`RACE`].
fn racing(swap: impl Fn() + Send + 'static, mut body: impl FnMut() -> bool) -> usize {
    let stop = Arc::new(AtomicBool::new(false));
    let stopping = stop.clone();
    let swapper = std::thread::spawn(move || {
        while !stopping.load(Ordering::Relaxed) {
            swap();
        }
    });
    let start = Instant::now();
    let mut tries = 0;
    while start.elapsed() < RACE {
        tries += 1;
        if !body() {
            break;
        }
    }
    stop.store(true, Ordering::Relaxed);
    swapper.join().unwrap();
    tries
}

#[test]
fn a_file_swapped_for_a_link_out_is_never_read() {
    let tmp = TempDir::new().unwrap();
    let (search, src) = write_package(tmp.path());
    let inside = "layout C { Column { Text ( content: \"INSIDE\" ) } }";
    fs::write(src.join("C.mll"), inside).unwrap();
    let outside = tmp.path().join("elsewhere.mll");
    fs::write(
        &outside,
        "layout C { Column { Text ( content: \"LEAKED\" ) } }",
    )
    .unwrap();

    let swap_src = src.clone();
    let mut leaked = 0;
    let mut read_inside = 0;
    let tries = racing(
        move || {
            // Each swap is an atomic rename, so the name always exists.
            let _ = fs::remove_file(swap_src.join("next"));
            symlink(&outside, swap_src.join("next")).unwrap();
            fs::rename(swap_src.join("next"), swap_src.join("C.mll")).unwrap();
            fs::write(swap_src.join("next"), inside).unwrap();
            fs::rename(swap_src.join("next"), swap_src.join("C.mll")).unwrap();
        },
        || {
            match resolve(&search) {
                Ok(layout) if layout.contains("LEAKED") => leaked += 1,
                Ok(_) => read_inside += 1,
                Err(error) => assert!(!error.contains("LEAKED"), "{error}"),
            }
            true
        },
    );
    eprintln!("{tries} resolutions, {read_inside} read the package's own file");
    assert_eq!(
        leaked, 0,
        "the outside file was read in {leaked} of {tries}"
    );
}

#[test]
fn a_file_swapped_for_a_fifo_never_blocks() {
    let tmp = TempDir::new().unwrap();
    let (search, src) = write_package(tmp.path());
    fs::write(src.join("C.mll"), "layout C { Column { } }").unwrap();
    fs::write(src.join("regular"), "layout C { Column { } }").unwrap();
    let made = std::process::Command::new("mkfifo")
        .arg(src.join("fifo"))
        .status()
        .expect("mkfifo is part of every Unix this repository builds on");
    assert!(made.success());

    let swap_src = src.clone();
    let mut blocked = false;
    let tries = racing(
        move || {
            // Hard links, so the FIFO itself (not a link to it) is swapped in.
            for which in ["fifo", "regular"] {
                let _ = fs::remove_file(swap_src.join("next"));
                fs::hard_link(swap_src.join(which), swap_src.join("next")).unwrap();
                fs::rename(swap_src.join("next"), swap_src.join("C.mll")).unwrap();
            }
        },
        || {
            let (done, outcome) = mpsc::channel();
            let search = search.clone();
            std::thread::spawn(move || {
                let _ = done.send(resolve(&search));
            });
            // A blocked open never returns; a slow machine is still far
            // under 5 s for one resolution of a two-file package.
            blocked = outcome.recv_timeout(Duration::from_secs(5)).is_err();
            !blocked
        },
    );
    if blocked {
        // Unblock the stuck open so the process can exit: a writer opens
        // the FIFO, the reader sees end of file.
        let _ = fs::OpenOptions::new().write(true).open(src.join("fifo"));
    }
    eprintln!("{tries} resolutions");
    assert!(!blocked, "a resolution blocked opening a swapped-in FIFO");
}

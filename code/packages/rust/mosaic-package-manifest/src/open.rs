//! Opening a manifest without waiting on it.
//!
//! Opening a file sounds instant, and for a regular file it is. A **named
//! pipe** (FIFO) is different: opening one for reading waits until some
//! other process opens it for writing. If nobody ever does, the call never
//! returns, and neither does the build that made it (CWE-400). A package is
//! someone else's directory, so what sits at `mosaic-package.toml` is not
//! ours to assume.
//!
//! [`parse_path`](crate::parse_path) defends in three steps:
//!
//! ```text
//!   stat the path ──not a regular file──▶ refuse, nothing was opened
//!        │
//!   open with O_NONBLOCK ──▶ returns at once, even if the path was
//!        │                   swapped for a FIFO since the stat
//!   stat the handle ──not a regular file──▶ refuse, nothing was read
//! ```
//!
//! The first step handles every FIFO that is simply *there*. The other two
//! handle one that arrives between the question and the open (CWE-367).
//!
//! ## Where the flag numbers come from
//!
//! std can pass open flags to the kernel but does not name them, and this
//! crate takes no `libc`. So the numbers are typed here, the way
//! `mosaic-package-resolver` does it: its source records the header file
//! and line each was read from. Linux and Android use `O_NONBLOCK = 0o4000`
//! and `O_NOCTTY = 0o400` on every architecture listed below; Apple's
//! systems use `0x4` and `0x20000`.
//!
//! A target the table does not name (the BSDs, illumos, Windows, mips,
//! sparc, ...) is opened plainly. A wrong number would silently set some
//! other flag, so no number is better than a guessed one. What such a target
//! keeps is the first and third steps; what it loses is the second, so a
//! FIFO swapped in during the gap would still block the open.

use std::fs::{File, OpenOptions};
use std::io;
use std::path::Path;

/// The two flags used, as this platform numbers them.
///
/// | flag         | effect on the open                                    |
/// |--------------|-------------------------------------------------------|
/// | `O_NONBLOCK` | a FIFO opens at once instead of waiting for a writer; |
/// |              | a regular file ignores it                             |
/// | `O_NOCTTY`   | a terminal never becomes the process's terminal       |
///
/// `O_NOFOLLOW` is absent on purpose: a link to a regular file is a
/// documented, accepted manifest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct OpenFlags {
    nonblock: i32,
    noctty: i32,
}

#[allow(dead_code)] // a build for one target uses at most one of these
const LINUX: OpenFlags = OpenFlags {
    nonblock: 0o4000,
    noctty: 0o400,
};

#[allow(dead_code)]
const APPLE: OpenFlags = OpenFlags {
    nonblock: 0x4,
    noctty: 0x2_0000,
};

/// Declare which targets use which flags, once. The same rows make
/// `OPEN_FLAGS` for the target being compiled and, in tests,
/// `OPEN_FLAG_ROWS`, so that any host can check every platform's numbers.
macro_rules! open_flag_table {
    ($($os:literal, [$($arch:literal),+] => $flags:ident;)+) => {
        #[cfg(test)]
        const OPEN_FLAG_ROWS: &[(&str, &[&str], OpenFlags)] =
            &[$(($os, &[$($arch),+], $flags)),+];

        $(
            #[cfg(all(target_os = $os, any($(target_arch = $arch),+)))]
            pub(crate) const OPEN_FLAGS: Option<OpenFlags> = Some($flags);
        )+

        /// Every target no row names: no flag values are known here.
        #[cfg(not(any($(all(target_os = $os, any($(target_arch = $arch),+))),+)))]
        pub(crate) const OPEN_FLAGS: Option<OpenFlags> = None;
    };
}

open_flag_table! {
    "linux", ["x86_64", "x86", "riscv64", "s390x", "loongarch64"] => LINUX;
    "linux", ["aarch64", "arm", "powerpc", "powerpc64"] => LINUX;
    "android", ["x86_64", "x86", "riscv64", "aarch64", "arm"] => LINUX;
    "macos", ["x86_64", "aarch64"] => APPLE;
    "ios", ["x86_64", "x86", "aarch64", "arm"] => APPLE;
    "tvos", ["x86_64", "aarch64"] => APPLE;
    "watchos", ["x86_64", "x86", "aarch64", "arm"] => APPLE;
    "visionos", ["aarch64"] => APPLE;
}

/// Open `path` read-only with `flags`, or plainly when there are none.
/// The flags are a parameter so the plain open can be tested on a platform
/// that has some.
pub(crate) fn open_with(path: &Path, flags: Option<OpenFlags>) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    if let Some(flags) = flags {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(flags.nonblock | flags.noctty);
    }
    // Only Unix takes open flags through std.
    #[cfg(not(unix))]
    let _ = flags.map(|f| (f.nonblock, f.noctty));
    options.open(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every supported target's `(os, arch, O_NONBLOCK, O_NOCTTY)`, written
    /// a second time, independently of the table. The host can try only its
    /// own numbers against a kernel; a slip in any other shows up here as a
    /// disagreement.
    fn pinned(os: &str, arch: &str) -> Option<(i32, i32)> {
        let linux = [
            "x86_64",
            "x86",
            "riscv64",
            "s390x",
            "loongarch64",
            "aarch64",
            "arm",
            "powerpc",
            "powerpc64",
        ];
        let arches: &[&str] = match os {
            "linux" => &linux,
            "android" => &["x86_64", "x86", "riscv64", "aarch64", "arm"],
            "macos" | "tvos" => &["x86_64", "aarch64"],
            "ios" | "watchos" => &["x86_64", "x86", "aarch64", "arm"],
            "visionos" => &["aarch64"],
            _ => &[],
        };
        let numbers = match os {
            "linux" | "android" => (0x800, 0x100),
            _ => (0x4, 0x20000),
        };
        arches.contains(&arch).then_some(numbers)
    }

    fn row_for(os: &str, arch: &str) -> Option<OpenFlags> {
        OPEN_FLAG_ROWS
            .iter()
            .find(|(row_os, arches, _)| *row_os == os && arches.contains(&arch))
            .map(|(_, _, flags)| *flags)
    }

    #[test]
    fn every_targets_open_flags_are_the_pinned_ones() {
        let oses = [
            "linux", "android", "macos", "ios", "tvos", "watchos", "visionos", "windows",
            "freebsd", "netbsd", "openbsd", "illumos", "solaris", "wasi", "none",
        ];
        let arches = [
            "x86_64",
            "x86",
            "aarch64",
            "arm",
            "riscv64",
            "riscv32",
            "powerpc",
            "powerpc64",
            "s390x",
            "loongarch64",
            "mips",
            "mips64",
            "sparc64",
            "wasm32",
        ];
        for os in oses {
            for arch in arches {
                let table = row_for(os, arch).map(|f| (f.nonblock, f.noctty));
                assert_eq!(table, pinned(os, arch), "{os}/{arch}");
            }
        }
    }

    /// `OPEN_FLAGS` is chosen by `cfg`; std describes the host separately,
    /// in `env::consts`. The arm compiled here is the table's entry for it.
    #[test]
    fn the_hosts_open_flags_are_its_table_entry() {
        use std::env::consts::{ARCH, OS};
        assert_eq!(OPEN_FLAGS, row_for(OS, ARCH), "{OS}/{ARCH}");
    }

    /// The race the path check cannot see: the FIFO is opened directly, as
    /// if it had been swapped in after the check. A wrong `nonblock` number
    /// makes this open wait for ever, so it runs on another thread and the
    /// wait here is bounded.
    #[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
    #[test]
    fn a_fifo_opens_at_once_and_its_handle_is_not_a_regular_file() {
        if OPEN_FLAGS.is_none() {
            eprintln!("not run: no open flags are known for this target");
            return;
        }
        let fifo =
            std::env::temp_dir().join(format!("mosaic-manifest-open-{}.fifo", std::process::id()));
        let _ = std::fs::remove_file(&fifo);
        match std::process::Command::new("mkfifo").arg(&fifo).status() {
            Ok(status) if status.success() => {}
            _ => {
                eprintln!("not run: mkfifo is not available");
                return;
            }
        }
        let (done, outcome) = std::sync::mpsc::channel();
        let opening = fifo.clone();
        std::thread::spawn(move || {
            let _ = done.send(open_with(&opening, OPEN_FLAGS).and_then(|file| file.metadata()));
        });
        let outcome = outcome.recv_timeout(std::time::Duration::from_secs(20));
        let _ = std::fs::remove_file(&fifo);
        let metadata = outcome
            .expect("opening a FIFO blocked")
            .expect("a FIFO opens without blocking");
        assert!(!metadata.is_file());
    }
}

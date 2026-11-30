//! Verify the shipped Nat mode name cannot be mistaken for a one-file path.

use std::fs;
use std::hash::{BuildHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const VALID_PIF: &[u8] = include_bytes!("../../../../specs/data/pif/prelude.pif");
static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

struct PrivateTempDir(PathBuf);

impl PrivateTempDir {
    fn new() -> Self {
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system time is after the Unix epoch")
            .as_nanos();
        let random = std::collections::hash_map::RandomState::new();
        let root = std::env::temp_dir();

        for _ in 0..64 {
            let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
            let mut hasher = random.build_hasher();
            timestamp.hash(&mut hasher);
            std::process::id().hash(&mut hasher);
            sequence.hash(&mut hasher);
            let nonce = hasher.finish();
            let path = root.join(format!(
                "adl-nat-mode-arity-{}-{timestamp}-{sequence}-{nonce:016x}",
                std::process::id(),
            ));

            match create_private_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("create {}: {error}", path.display()),
            }
        }

        panic!("could not claim a unique private CLI test directory")
    }

    fn write(&self, name: &str, bytes: &[u8]) {
        let path = self.0.join(name);
        fs::write(&path, bytes).unwrap_or_else(|error| panic!("write {}: {error}", path.display()));
    }

    fn run(&self, argument: &str) -> Output {
        Command::new(env!("CARGO_BIN_EXE_adl-prelude"))
            .current_dir(&self.0)
            .arg(argument)
            .output()
            .expect("run adl-prelude")
    }
}

impl Drop for PrivateTempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn create_private_dir(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;

        let mut builder = fs::DirBuilder::new();
        builder.mode(0o700);
        builder.create(path)
    }
    #[cfg(not(unix))]
    {
        fs::DirBuilder::new().create(path)
    }
}

#[cfg(unix)]
#[test]
fn temporary_directory_is_owner_only() {
    use std::os::unix::fs::PermissionsExt;

    let directory = PrivateTempDir::new();
    let mode = fs::metadata(&directory.0).unwrap().permissions().mode();
    assert_eq!(mode & 0o077, 0, "group and other access must be absent");
}

#[test]
fn bare_nat_mode_refuses_even_when_same_named_valid_pif_exists() {
    let directory = PrivateTempDir::new();
    directory.write("--nat", VALID_PIF);

    let output = directory.run("--nat");
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8(output.stderr).expect("usage is UTF-8");
    assert!(stderr.starts_with("usage: adl-prelude"), "{stderr}");
}

#[test]
fn explicit_nat_path_and_unimplemented_mode_names_remain_legacy_filenames() {
    let directory = PrivateTempDir::new();
    let expected = adl_prelude::generate(VALID_PIF);

    for (filename, argument) in [
        ("--nat", "./--nat"),
        ("input.pif", "input.pif"),
        ("--int", "--int"),
        ("--unknown", "--unknown"),
    ] {
        directory.write(filename, VALID_PIF);
        let output = directory.run(argument);

        assert!(output.status.success(), "{argument}: {:?}", output.stderr);
        assert!(output.stderr.is_empty(), "{argument} wrote stderr");
        assert_eq!(output.stdout, expected.as_bytes(), "{argument}");
    }
}

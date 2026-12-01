//! Exercise the shipped Int mode and protect the legacy one-path CLI boundary.

use coding_adventures_sha256::sha256_hex;
use std::fs;
use std::hash::{BuildHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const PRELUDE: &[u8] = include_bytes!("../../../../specs/data/pif/prelude.pif");
const ADL_CORE: &[u8] = include_bytes!("../../../../specs/data/pif/adl-core.pif");
const ADL_NAT: &[u8] = include_bytes!("../../../../specs/data/pif/adl-nat.pif");
const ADL_INT: &[u8] = include_bytes!("../../../../specs/data/pif/adl-int.pif");
const ADL_INT_ADDITIVE: &[u8] = include_bytes!("../../../../specs/data/pif/adl-int-additive.pif");
const ACCEPTED_SHA256: &str = "683109a417d22ad78d2eb41244db44441d62128cff8c633df2cc304a68748fac";
static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

struct PrivateTempDir(PathBuf);

impl PrivateTempDir {
    fn new() -> Self {
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system time is after the Unix epoch")
            .as_nanos();
        let random = std::collections::hash_map::RandomState::new();
        for _ in 0..64 {
            let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
            let mut hasher = random.build_hasher();
            timestamp.hash(&mut hasher);
            std::process::id().hash(&mut hasher);
            sequence.hash(&mut hasher);
            let nonce = hasher.finish();
            let path = std::env::temp_dir().join(format!(
                "adl-int-mode-{}-{timestamp}-{sequence}-{nonce:016x}",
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

    fn write(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, bytes).unwrap_or_else(|error| panic!("write {}: {error}", path.display()));
        path
    }

    fn run<I, S>(&self, args: I) -> Output
    where
        I: IntoIterator<Item = S>,
        S: AsRef<std::ffi::OsStr>,
    {
        Command::new(env!("CARGO_BIN_EXE_adl-prelude"))
            .current_dir(&self.0)
            .args(args)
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
fn bare_int_mode_is_reserved_and_rejects_before_opening_paths() {
    let directory = PrivateTempDir::new();
    directory.write("--int", PRELUDE);

    let output = directory.run(["--int"]);
    assert_usage(&output);

    for count in [0, 1, 2, 4] {
        let mut args = vec!["--int"];
        args.extend(std::iter::repeat_n("missing.pif", count));
        let output = directory.run(args);
        assert_usage(&output);
    }
}

fn assert_usage(output: &Output) {
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8(output.stderr.clone()).expect("usage is UTF-8");
    assert!(stderr.starts_with("usage: adl-prelude"), "{stderr}");
}

#[test]
fn int_mode_reads_three_files_and_matches_fixture_known_answer() {
    assert_eq!(sha256_hex(ADL_INT), ACCEPTED_SHA256);
    let directory = PrivateTempDir::new();
    let prelude = directory.write("prelude.pif", PRELUDE);
    let core = directory.write("adl-core.pif", ADL_CORE);
    let nat = directory.write("adl-nat.pif", ADL_NAT);

    let output = directory.run([
        std::ffi::OsString::from("--int"),
        prelude.into_os_string(),
        core.into_os_string(),
        nat.into_os_string(),
    ]);
    assert!(output.status.success(), "{:?}", output.stderr);
    assert!(output.stderr.is_empty());
    assert_eq!(output.stdout, ADL_INT);
    assert_eq!(
        output.stdout,
        adl_prelude::generate_int(&[PRELUDE, ADL_CORE, ADL_NAT])
            .unwrap()
            .as_bytes()
    );
}

#[test]
fn int_mode_reports_an_empty_prefix_file_without_panicking() {
    let directory = PrivateTempDir::new();
    let prelude = directory.write("prelude.pif", PRELUDE);
    let core = directory.write("adl-core.pif", ADL_CORE);
    let nat = directory.write("adl-nat.pif", b"");
    let output = directory.run([
        std::ffi::OsString::from("--int"),
        prelude.into_os_string(),
        core.into_os_string(),
        nat.into_os_string(),
    ]);
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert_eq!(
        String::from_utf8(output.stderr).unwrap().trim(),
        "Int prefix files must be nonempty"
    );
}

#[test]
fn explicit_int_path_and_unshipped_mode_names_remain_legacy_inputs() {
    let directory = PrivateTempDir::new();
    let expected = adl_prelude::generate(PRELUDE);
    directory.write("--int", PRELUDE);
    directory.write("--order", PRELUDE);
    directory.write("--unknown", PRELUDE);

    for path in ["./--int", "--order", "--unknown"] {
        let output = directory.run([path]);
        assert!(output.status.success(), "{path}: {:?}", output.stderr);
        assert!(output.stderr.is_empty());
        assert_eq!(output.stdout, expected.as_bytes());
    }
}

#[test]
fn additive_mode_reserves_its_name_and_rejects_wrong_arities_before_opening() {
    let directory = PrivateTempDir::new();
    directory.write("--int-additive", PRELUDE);

    for count in [0, 1, 2, 3, 5] {
        let mut args = vec![std::ffi::OsString::from("--int-additive")];
        args.extend((0..count).map(|index| format!("missing-{index}.pif").into()));
        assert_usage(&directory.run(args));
    }
}

#[test]
fn additive_mode_reads_four_files_and_matches_the_committed_candidate() {
    let fixture = include_bytes!("../../../../specs/data/pif/adl-int-additive.pif");
    assert_eq!(
        sha256_hex(fixture),
        "2c49e1c1387167ade71a6ec9a6cc86db38e42124f7ffb0d46da6ef2be52b36ee"
    );
    let directory = PrivateTempDir::new();
    let prelude = directory.write("prelude.pif", PRELUDE);
    let core = directory.write("adl-core.pif", ADL_CORE);
    let nat = directory.write("adl-nat.pif", ADL_NAT);
    let int = directory.write("adl-int.pif", ADL_INT);

    let output = directory.run([
        std::ffi::OsString::from("--int-additive"),
        prelude.into_os_string(),
        core.into_os_string(),
        nat.into_os_string(),
        int.into_os_string(),
    ]);
    assert!(output.status.success(), "{:?}", output.stderr);
    assert!(output.stderr.is_empty());
    assert_eq!(output.stdout, fixture);
    assert_eq!(
        output.stdout,
        adl_prelude::generate_int_additive(&[PRELUDE, ADL_CORE, ADL_NAT, ADL_INT])
            .unwrap()
            .as_bytes()
    );
}

#[test]
fn additive_mode_reports_empty_prefix_without_panicking() {
    let directory = PrivateTempDir::new();
    let prelude = directory.write("prelude.pif", PRELUDE);
    let core = directory.write("adl-core.pif", ADL_CORE);
    let nat = directory.write("adl-nat.pif", ADL_NAT);
    let int = directory.write("adl-int.pif", b"");
    let output = directory.run([
        std::ffi::OsString::from("--int-additive"),
        prelude.into_os_string(),
        core.into_os_string(),
        nat.into_os_string(),
        int.into_os_string(),
    ]);
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert_eq!(
        String::from_utf8(output.stderr).unwrap().trim(),
        "Int additive prefix files must be nonempty"
    );
}

#[test]
fn explicit_additive_path_and_unshipped_mode_remain_legacy_inputs() {
    let directory = PrivateTempDir::new();
    let expected = adl_prelude::generate(PRELUDE);
    directory.write("--int-additive", PRELUDE);
    directory.write("--order", PRELUDE);

    for path in ["./--int-additive", "--order"] {
        let output = directory.run([path]);
        assert!(output.status.success(), "{path}: {:?}", output.stderr);
        assert!(output.stderr.is_empty());
        assert_eq!(output.stdout, expected.as_bytes());
    }
}

#[test]
fn multiplicative_mode_reserves_its_name_and_rejects_wrong_arities_before_opening() {
    let directory = PrivateTempDir::new();
    directory.write("--int-multiplicative", PRELUDE);

    for count in [0, 1, 2, 3, 4, 6] {
        let mut args = vec![std::ffi::OsString::from("--int-multiplicative")];
        args.extend((0..count).map(|index| format!("missing-{index}.pif").into()));
        assert_usage(&directory.run(args));
    }
}

#[test]
fn multiplicative_mode_reads_five_files_and_matches_the_committed_candidate() {
    let fixture = include_bytes!("../../../../specs/data/pif/adl-int-multiplicative.pif");
    assert_eq!(
        sha256_hex(fixture),
        "0b7f6af17d5289c4b7aacd1c129168268f89d67f60e81e7364efb997ed0c5ab0"
    );
    let directory = PrivateTempDir::new();
    let prelude = directory.write("prelude.pif", PRELUDE);
    let core = directory.write("adl-core.pif", ADL_CORE);
    let nat = directory.write("adl-nat.pif", ADL_NAT);
    let int = directory.write("adl-int.pif", ADL_INT);
    let additive = directory.write("adl-int-additive.pif", ADL_INT_ADDITIVE);

    let output = directory.run([
        std::ffi::OsString::from("--int-multiplicative"),
        prelude.into_os_string(),
        core.into_os_string(),
        nat.into_os_string(),
        int.into_os_string(),
        additive.into_os_string(),
    ]);
    assert!(output.status.success(), "{:?}", output.stderr);
    assert!(output.stderr.is_empty());
    assert_eq!(output.stdout, fixture);
    assert_eq!(
        output.stdout,
        adl_prelude::generate_int_multiplicative(&[
            PRELUDE,
            ADL_CORE,
            ADL_NAT,
            ADL_INT,
            ADL_INT_ADDITIVE,
        ])
        .unwrap()
        .as_bytes()
    );
}

#[test]
fn multiplicative_mode_reports_empty_prefix_without_panicking() {
    let directory = PrivateTempDir::new();
    let prelude = directory.write("prelude.pif", PRELUDE);
    let core = directory.write("adl-core.pif", ADL_CORE);
    let nat = directory.write("adl-nat.pif", ADL_NAT);
    let int = directory.write("adl-int.pif", ADL_INT);
    let additive = directory.write("adl-int-additive.pif", b"");
    let output = directory.run([
        std::ffi::OsString::from("--int-multiplicative"),
        prelude.into_os_string(),
        core.into_os_string(),
        nat.into_os_string(),
        int.into_os_string(),
        additive.into_os_string(),
    ]);
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert_eq!(
        String::from_utf8(output.stderr).unwrap().trim(),
        "Int multiplicative prefix files must be nonempty"
    );
}

#[test]
fn explicit_multiplicative_path_and_unshipped_order_mode_remain_legacy_inputs() {
    let directory = PrivateTempDir::new();
    let expected = adl_prelude::generate(PRELUDE);
    directory.write("--int-multiplicative", PRELUDE);
    directory.write("--order", PRELUDE);
    directory.write("--unknown", PRELUDE);

    for path in ["./--int-multiplicative", "--order", "--unknown"] {
        let output = directory.run([path]);
        assert!(output.status.success(), "{path}: {:?}", output.stderr);
        assert!(output.stderr.is_empty());
        assert_eq!(output.stdout, expected.as_bytes());
    }
}

//! `corpus/fetch.sh` against a stubbed `curl` (CWE-601, CWE-494).
//!
//! The manifest may name a few hosts only. Hugging Face answers its pinned URL
//! with a redirect to a storage CDN, and `curl --location` follows redirects,
//! so the script also checks `url_effective`: the address the bytes finally
//! came from. The network cannot be asked to redirect somewhere hostile on
//! demand, so `curl` here is a two-line script put first on the child's `PATH`.
//! It writes the expected bytes and reports whatever address the test chooses.
//!
//! The bytes are always right, on purpose: size and digest pass, so the only
//! thing that can refuse the file is the address check.
//!
//! Linux only, like the nightly job that runs the script (GNU `stat`).
#![cfg(target_os = "linux")]
// Test code may relax the BR10 no-panic and numeric sets (section 3.9).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use coding_adventures_sha256::sha256_hex;

const URL: &str = "https://huggingface.co/datasets/nyuuzyou/OpenGameArt-CC0/resolve/\
0123456789abcdef0123456789abcdef01234567/a.zip";
const BYTES: &str = "corpus bytes";

/// A fresh directory holding the stub, the manifest and the destination.
fn stage(case: usize, effective: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("fetch-{case}"));
    if dir.exists() {
        std::fs::remove_dir_all(&dir).unwrap();
    }
    std::fs::create_dir_all(dir.join("bin")).unwrap();
    // The address is read from a file, never pasted into the script.
    std::fs::write(dir.join("bin/effective"), effective).unwrap();
    let stub = dir.join("bin/curl");
    std::fs::write(
        &stub,
        format!(
            "#!/bin/sh\n\
             while [ $# -gt 1 ]; do [ \"$1\" = --output ] && out=$2; shift; done\n\
             printf '%s' '{BYTES}' > \"$out\"\n\
             cat \"$(dirname \"$0\")/effective\"\n"
        ),
    )
    .unwrap();
    std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap();
    let digest = sha256_hex(BYTES.as_bytes());
    let row = format!(
        "oga\ta.zip\t{}\t-\t{digest}\t-\tCC0-1.0\t{URL}\n",
        BYTES.len()
    );
    std::fs::write(dir.join("corpora.tsv"), row).unwrap();
    dir
}

fn script() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("corpus/fetch.sh")
}

fn fetch(script: &Path, dir: &Path) -> Output {
    let inherited = std::env::var("PATH").unwrap();
    Command::new("bash")
        .arg(script)
        .arg(dir.join("corpora.tsv"))
        .arg(dir.join("dest"))
        .env("PATH", format!("{}:{inherited}", dir.join("bin").display()))
        .output()
        .unwrap()
}

#[test]
fn cwe_601_bytes_are_kept_only_from_an_allowed_final_address() {
    let allowed = [
        // No redirect at all.
        URL,
        "https://us.aws.cdn.hf.co/repos/a.zip?token=SECRET",
        "https://cas-bridge.xethub.hf.co/xet/a.zip?token=SECRET",
    ];
    let refused = [
        "https://evil.example/a.zip?token=SECRET",
        // Plain HTTP, a look-alike suffix, an allowed name in the path or the
        // user part, and another path of the first host.
        "http://us.aws.cdn.hf.co/a.zip",
        "https://us.aws.cdn.hf.co.evil.example/a.zip",
        "https://evil.example/https://us.aws.cdn.hf.co/a.zip",
        "https://us.aws.cdn.hf.co@evil.example/a.zip",
        "https://huggingface.co/datasets/someone-else/a.zip",
        "",
    ];
    for (case, effective) in allowed.iter().chain(&refused).enumerate() {
        let dir = stage(case, effective);
        let output = fetch(&script(), &dir);
        let out = String::from_utf8_lossy(&output.stdout);
        let err = String::from_utf8_lossy(&output.stderr);
        let kept = dir.join("dest/oga/a.zip").exists();
        if case < allowed.len() {
            assert!(output.status.success(), "{effective}: {err}");
            assert!(out.contains("1 file(s) verified"), "{out}");
            assert!(kept, "{effective}");
        } else {
            assert!(!output.status.success(), "{effective}: {out}");
            assert!(err.contains("redirected to a host not allowed"), "{err}");
            assert!(!kept, "{effective}");
        }
        // A CDN address carries a signed token.
        assert!(!out.contains("SECRET") && !err.contains("SECRET"), "{err}");
    }
    without_the_address_check_a_hostile_redirect_is_kept();
}

// One `#[test]` for the attack and its twin: two tests would write and run
// their stubs at once, and a child forked by one can hold the other's script
// open for writing ("text file busy").

/// The unguarded twin: the script itself with the one line that looks at the
/// final address taken out. It keeps the bytes a hostile host sent.
fn without_the_address_check_a_hostile_redirect_is_kept() {
    let text = std::fs::read_to_string(script()).unwrap();
    let guard = "[[ $from == \"$url\" || $from =~ $redirected ]] ||";
    assert_eq!(text.matches(guard).count(), 1, "the guard line has moved");
    let dir = stage(100, "https://evil.example/a.zip");
    let twin = dir.join("unguarded.sh");
    std::fs::write(&twin, text.replace(guard, "true ||")).unwrap();
    let output = fetch(&twin, &dir);
    assert!(output.status.success());
    assert!(dir.join("dest/oga/a.zip").exists());
}

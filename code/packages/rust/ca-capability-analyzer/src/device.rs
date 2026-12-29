//! # Device Capability Detection (Spec 13, "Device categories"; slice S3)
//!
//! `rules.rs` answers "what OS authority does this path name?".  This module
//! answers a second, newer question: "does this code reach a *device*?"  A
//! speaker, the clipboard, a GPU, a serial line, a Bluetooth radio, a security
//! key, or the notification area.
//!
//! The two are kept apart on purpose.  Device findings start **report-only**
//! (Spec 13, "Device category rollout"): they are printed as *not passed*, but
//! they do not change the exit status until slice S5.  Keeping them in their
//! own list means the enforced rules cannot be disturbed by this table.
//!
//! ```text
//!   resolved path ──► classify_path ──► audio:write, gpu:exec, ...
//!   #[link(..)] / rustc-link-lib ──► linked_library ──► same pairs
//!   Command::new("pbcopy") ──► helper_program ──► clipboard:write
//!   Command::new(name)     ──► UNRESOLVED   (never a clean pass)
//! ```
//!
//! A lexical analyzer cannot see the type of a method receiver, so it cannot
//! tell `get_text` from `set_text` on a clipboard handle.  Spec 13 says that
//! where the action cannot be established, **both** actions are required.

/// What happens to a device finding that the manifest does not declare.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DeviceMode {
    /// Print it as *not passed*, leave the exit status alone (S3 default).
    #[default]
    ReportOnly,
    /// Treat it as a violation (what S5 will switch on).
    Enforce,
}

impl DeviceMode {
    /// Parse the value of `--device-mode`.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "report" => Some(Self::ReportOnly),
            "enforce" => Some(Self::Enforce),
            _ => None,
        }
    }
}

/// Longest evidence string, in characters.
pub const MAX_EVIDENCE: usize = 120;

/// One printable line of at most [`MAX_EVIDENCE`] characters.
///
/// Evidence quotes the analysed source, which must not be able to forge a line
/// of the report.  Only a bounded prefix is examined, so the cost does not grow
/// with the length of a hostile string.
pub fn printable_evidence(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    for c in chars.by_ref().take(MAX_EVIDENCE + 1) {
        let hidden = c.is_control()
            || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
        if hidden {
            out.extend(c.escape_default());
        } else {
            out.push(c);
        }
    }
    if chars.next().is_some() || out.chars().count() > MAX_EVIDENCE {
        out = out.chars().take(MAX_EVIDENCE - 3).collect();
        out.push_str("...");
    }
    out
}

/// One device finding: either a pair, or something that could be any pair.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct DeviceFinding {
    pub file: String,
    pub line: usize,
    pub col: usize,
    /// `Some((category, action))`, or `None` for UNRESOLVED.
    pub pair: Option<(&'static str, &'static str)>,
    pub evidence: String,
}

impl DeviceFinding {
    /// The line printed for this finding.
    pub fn format_line(&self) -> String {
        let Self { file, line, col, pair, evidence } = self;
        match pair {
            Some((c, a)) => format!(
                "CAP001: Undeclared capability '{c}:{a}:*' detected at {file}:{line}:{col} ('{evidence}')"
            ),
            None => format!("UNRESOLVED: device access cannot be ruled out at {file}:{line}:{col} ('{evidence}')"),
        }
    }
}

type Pairs = &'static [(&'static str, &'static str)];

const AUDIO: Pairs = &[("audio", "write")];
const CLIP_READ: Pairs = &[("clipboard", "read")];
const CLIP_WRITE: Pairs = &[("clipboard", "write")];
const CLIP_BOTH: Pairs = &[("clipboard", "read"), ("clipboard", "write")];
const GPU: Pairs = &[("gpu", "exec")];
const SERIAL: Pairs = &[("serial", "read"), ("serial", "write")];
const BLUETOOTH: Pairs = &[("bluetooth", "list"), ("bluetooth", "connect")];
const HID: Pairs = &[("hid", "list"), ("hid", "connect")];
const NOTIFY: Pairs = &[("notification", "write")];

/// The Spec 13 crate list, by crate root name.
pub fn device_crate(name: &str) -> Option<Pairs> {
    match name {
        "cpal" | "rodio" => Some(AUDIO),
        "arboard" => Some(CLIP_BOTH),
        "wgpu" => Some(GPU),
        "serialport" => Some(SERIAL),
        "hidapi" | "ctap_hid_fido2" => Some(HID),
        _ => None,
    }
}

/// The Spec 13 linked-framework list.
pub fn linked_library(name: &str) -> Option<Pairs> {
    match name {
        "AudioToolbox" => Some(AUDIO),
        "Metal" => Some(GPU),
        "CoreBluetooth" => Some(BLUETOOTH),
        _ => None,
    }
}

/// A resolved path headed by a device crate.  Two segments are required, so
/// that a local variable called `serialport` is not mistaken for the crate
/// (`use cpal;` on its own is handled where `use` leaves are walked).
pub fn classify_path(segs: &[&str]) -> Option<Pairs> {
    if segs.len() < 2 {
        return None;
    }
    device_crate(segs[0])
}

/// Is this resolved path the constructor of a child process?
pub fn is_command_new(segs: &[&str]) -> bool {
    matches!(
        segs,
        ["std" | "tokio" | "async_std", "process", "Command", "new"]
            | ["async_process", "Command", "new"]
            | ["process", "Command", "new"]
    )
}

/// Programs whose argument is a script: whatever they run is inside a string
/// this analyzer does not parse.  `env` launches a program named in its
/// arguments, so it is treated the same way (a conservative choice).
const SHELLS: &[&str] = &[
    "sh", "bash", "dash", "zsh", "ksh", "fish", "csh", "tcsh", "cmd", "powershell", "pwsh", "env",
    "busybox",
];

/// The verdict for a literal program name: the pairs it reaches and whether it
/// can also do something this analyzer cannot see.
///
/// `args` holds the literal arguments that could be read from the call chain;
/// `args_known` is false when any argument was not a literal.
pub fn helper_program(path: &str, args: &[String], args_known: bool) -> (Pairs, bool) {
    // Path-qualified names are matched by basename, on either separator.
    let base = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let lower = base.to_ascii_lowercase();
    let name = lower.strip_suffix(".exe").unwrap_or(&lower);
    let has = |flags: &[&str]| args.iter().any(|a| flags.contains(&a.as_str()));
    let pairs = match name {
        "pbcopy" | "wl-copy" => CLIP_WRITE,
        "pbpaste" | "wl-paste" => CLIP_READ,
        // The arguments choose; only explicit literal flags narrow the answer.
        "xclip" | "xsel" => {
            let out = has(&["-o", "-out", "--output"]);
            let inp = has(&["-i", "-in", "--input"]);
            match (args_known, out, inp) {
                (true, true, false) => CLIP_READ,
                (true, false, true) => CLIP_WRITE,
                _ => CLIP_BOTH,
            }
        }
        "afplay" | "aplay" | "say" => AUDIO,
        "notify-send" => NOTIFY,
        "osascript" => return (NOTIFY, true),
        _ if SHELLS.contains(&name) => return (&[], true),
        _ => &[],
    };
    (pairs, false)
}

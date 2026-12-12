//! The machine-readable report, `install_sandbox_report.v1`.
//!
//! Shaped like `capability_runtime_evidence.v1` from
//! `capability-runtime-conformance` (`schema`, `package`, `live`, `overall`
//! at the top) so one consumer can read both. The JSON writer is a tiny
//! write-only emitter, the same choice that crate made: the schema is small
//! and a parser dependency buys nothing here.

use std::fmt::Write as _;

/// A JSON value (write-only).
#[derive(Debug, Clone, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Int(i64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    /// String value.
    pub fn str(s: impl Into<String>) -> Json {
        Json::Str(s.into())
    }

    /// Array of strings.
    pub fn strings<I, S>(items: I) -> Json
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Json::Arr(items.into_iter().map(|s| Json::Str(s.into())).collect())
    }

    /// Object from ordered pairs.
    pub fn obj<const N: usize>(pairs: [(&str, Json); N]) -> Json {
        Json::Obj(pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
    }

    /// Pretty-print with two-space indentation and a trailing newline.
    pub fn pretty(&self) -> String {
        let mut out = String::new();
        self.write(&mut out, 0);
        out.push('\n');
        out
    }

    fn write(&self, out: &mut String, depth: usize) {
        let pad = |out: &mut String, d: usize| out.push_str(&"  ".repeat(d));
        match self {
            Json::Null => out.push_str("null"),
            Json::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Json::Int(n) => {
                let _ = write!(out, "{n}");
            }
            Json::Str(s) => escape(s, out),
            Json::Arr(items) if items.is_empty() => out.push_str("[]"),
            Json::Arr(items) => {
                out.push_str("[\n");
                for (i, item) in items.iter().enumerate() {
                    pad(out, depth + 1);
                    item.write(out, depth + 1);
                    out.push_str(if i + 1 < items.len() { ",\n" } else { "\n" });
                }
                pad(out, depth);
                out.push(']');
            }
            Json::Obj(pairs) if pairs.is_empty() => out.push_str("{}"),
            Json::Obj(pairs) => {
                out.push_str("{\n");
                for (i, (k, v)) in pairs.iter().enumerate() {
                    pad(out, depth + 1);
                    escape(k, out);
                    out.push_str(": ");
                    v.write(out, depth + 1);
                    out.push_str(if i + 1 < pairs.len() { ",\n" } else { "\n" });
                }
                pad(out, depth);
                out.push('}');
            }
        }
    }
}

fn escape(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Operation class of one denial.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum OpClass {
    FsRead,
    FsWrite,
    NetConnect,
    NetListen,
    ProcExec,
    Other,
}

impl OpClass {
    /// Classify a Seatbelt operation name.
    pub fn of(operation: &str) -> OpClass {
        match operation {
            op if op.starts_with("file-read") => OpClass::FsRead,
            op if op.starts_with("file-write") => OpClass::FsWrite,
            "network-outbound" => OpClass::NetConnect,
            "network-bind" | "network-inbound" => OpClass::NetListen,
            op if op.starts_with("process-exec") => OpClass::ProcExec,
            _ => OpClass::Other,
        }
    }

    /// The class name used in the report.
    pub fn name(self) -> &'static str {
        match self {
            OpClass::FsRead => "fs.read",
            OpClass::FsWrite => "fs.write",
            OpClass::NetConnect => "net.connect",
            OpClass::NetListen => "net.listen",
            OpClass::ProcExec => "proc.exec",
            OpClass::Other => "other",
        }
    }
}

/// One distinct denied operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Violation {
    pub class: OpClass,
    /// Raw Seatbelt operation, e.g. `file-read-data`.
    pub operation: String,
    /// Exact path or `host:port`.
    pub target: String,
    /// Name of the process that attempted it.
    pub process: String,
    /// How many times the kernel logged it.
    pub count: u64,
}

impl Violation {
    /// JSON form.
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("class", Json::str(self.class.name())),
            ("operation", Json::str(&self.operation)),
            ("target", Json::str(&self.target)),
            ("process", Json::str(&self.process)),
            ("count", Json::Int(self.count as i64)),
        ])
    }
}

/// How complete the denial log is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogState {
    /// The canary denial was seen, so every earlier denial was flushed.
    Complete,
    /// The canary never appeared; denials may be missing.
    Incomplete,
}

/// Overall verdict.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Overall {
    Pass,
    ChildFailed,
    Violation,
    Timeout,
    DetectionIncomplete,
}

impl Overall {
    /// Report string.
    pub fn name(self) -> &'static str {
        match self {
            Overall::Pass => "pass",
            Overall::ChildFailed => "child-failed",
            Overall::Violation => "violation",
            Overall::Timeout => "timeout",
            Overall::DetectionIncomplete => "detection-incomplete",
        }
    }

    /// Process exit code (see SC01 verdict table).
    pub fn exit_code(self) -> i32 {
        match self {
            Overall::Pass => 0,
            Overall::ChildFailed => 1,
            Overall::Violation => 10,
            Overall::Timeout => 11,
            Overall::DetectionIncomplete => 12,
        }
    }
}

/// Everything observed about one run.
#[derive(Debug, Clone)]
pub struct Report {
    pub package: String,
    pub command: Vec<String>,
    pub primitive: &'static str,
    pub base_policy: Vec<&'static str>,
    pub exit_code: Option<i32>,
    pub timed_out: bool,
    pub timeout_secs: u64,
    pub duration_ms: u64,
    pub env_passed: Vec<String>,
    pub env_withheld_sensitive: Vec<String>,
    pub env_dropped_count: usize,
    pub allowed_read: Vec<String>,
    pub allowed_write: Vec<String>,
    pub allowed_exec: Vec<String>,
    pub allowed_net: Vec<String>,
    pub violations: Vec<Violation>,
    /// Denied but ignored for the verdict; see `runner::is_startup_noise`.
    pub startup_noise: Vec<Violation>,
    pub log_state: LogState,
    pub eperm_lines: Vec<String>,
    pub stdout_tail: String,
    pub stderr_tail: String,
}

impl Report {
    /// The verdict. Violations outrank a plain child failure; a timeout
    /// outranks both; an unverifiable log fails closed.
    pub fn overall(&self) -> Overall {
        if self.timed_out {
            Overall::Timeout
        } else if !self.violations.is_empty() {
            Overall::Violation
        } else if self.log_state == LogState::Incomplete {
            Overall::DetectionIncomplete
        } else if self.exit_code != Some(0) {
            Overall::ChildFailed
        } else {
            Overall::Pass
        }
    }

    /// Serialise as `install_sandbox_report.v1`.
    pub fn to_json(&self) -> Json {
        Json::obj([
            ("schema", Json::str("install_sandbox_report.v1")),
            ("package", Json::str(&self.package)),
            ("live", Json::Bool(true)),
            ("overall", Json::str(self.overall().name())),
            ("platform", Json::str("macos")),
            ("primitive", Json::str(self.primitive)),
            (
                "base_policy",
                Json::strings(self.base_policy.iter().copied()),
            ),
            ("command", Json::strings(self.command.iter().cloned())),
            (
                "exit",
                Json::obj([
                    (
                        "code",
                        self.exit_code.map_or(Json::Null, |c| Json::Int(c as i64)),
                    ),
                    ("timed_out", Json::Bool(self.timed_out)),
                    ("timeout_secs", Json::Int(self.timeout_secs as i64)),
                    ("duration_ms", Json::Int(self.duration_ms as i64)),
                ]),
            ),
            (
                "env",
                Json::obj([
                    ("passed", Json::strings(self.env_passed.iter().cloned())),
                    (
                        "withheld_sensitive",
                        Json::strings(self.env_withheld_sensitive.iter().cloned()),
                    ),
                    ("dropped_count", Json::Int(self.env_dropped_count as i64)),
                ]),
            ),
            (
                "allowed",
                Json::obj([
                    ("read", Json::strings(self.allowed_read.iter().cloned())),
                    ("write", Json::strings(self.allowed_write.iter().cloned())),
                    ("exec", Json::strings(self.allowed_exec.iter().cloned())),
                    ("net", Json::strings(self.allowed_net.iter().cloned())),
                ]),
            ),
            (
                "violations",
                Json::Arr(self.violations.iter().map(Violation::to_json).collect()),
            ),
            (
                "startup_noise",
                Json::Arr(self.startup_noise.iter().map(Violation::to_json).collect()),
            ),
            (
                "detection",
                Json::obj([
                    (
                        "seatbelt_log",
                        Json::str(match self.log_state {
                            LogState::Complete => "complete",
                            LogState::Incomplete => "incomplete",
                        }),
                    ),
                    (
                        "eperm_lines",
                        Json::strings(self.eperm_lines.iter().cloned()),
                    ),
                ]),
            ),
            ("stdout_tail", Json::str(&self.stdout_tail)),
            ("stderr_tail", Json::str(&self.stderr_tail)),
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> Report {
        Report {
            package: "p".into(),
            command: vec!["/bin/sh".into()],
            primitive: "macos.sandbox-exec.seatbelt",
            base_policy: vec!["macos.seatbelt.deny_default"],
            exit_code: Some(0),
            timed_out: false,
            timeout_secs: 5,
            duration_ms: 1,
            env_passed: vec![],
            env_withheld_sensitive: vec![],
            env_dropped_count: 0,
            allowed_read: vec![],
            allowed_write: vec![],
            allowed_exec: vec![],
            allowed_net: vec![],
            violations: vec![],
            startup_noise: vec![],
            log_state: LogState::Complete,
            eperm_lines: vec![],
            stdout_tail: String::new(),
            stderr_tail: String::new(),
        }
    }

    #[test]
    fn verdict_precedence() {
        let mut r = base();
        assert_eq!(r.overall(), Overall::Pass);
        r.exit_code = Some(3);
        assert_eq!(r.overall(), Overall::ChildFailed);
        r.log_state = LogState::Incomplete;
        assert_eq!(r.overall(), Overall::DetectionIncomplete);
        r.violations.push(Violation {
            class: OpClass::FsRead,
            operation: "file-read-data".into(),
            target: "/x".into(),
            process: "cat".into(),
            count: 1,
        });
        assert_eq!(r.overall(), Overall::Violation);
        r.timed_out = true;
        assert_eq!(r.overall(), Overall::Timeout);
        assert_eq!(Overall::Violation.exit_code(), 10);
    }

    #[test]
    fn classification_and_json_escaping() {
        assert_eq!(OpClass::of("file-read-metadata"), OpClass::FsRead);
        assert_eq!(OpClass::of("file-write-create"), OpClass::FsWrite);
        assert_eq!(OpClass::of("network-outbound"), OpClass::NetConnect);
        assert_eq!(OpClass::of("process-exec*"), OpClass::ProcExec);
        assert_eq!(OpClass::of("mach-lookup"), OpClass::Other);
        let text = Json::str("a\"b\\c\nd\u{1}").pretty();
        assert_eq!(text, "\"a\\\"b\\\\c\\nd\\u0001\"\n");
        let json = base().to_json().pretty();
        assert!(json.contains("\"schema\": \"install_sandbox_report.v1\""));
        assert!(json.contains("\"violations\": []"));
    }
}

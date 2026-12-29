//! The allowlist: what an install script is permitted to touch.
//!
//! # Why a separate type from the manifest
//!
//! The input vocabulary is the repo's `required_capabilities.json` (spec 13),
//! parsed and validated by `capability-cage`. But a manifest is a list of
//! *declarations*; a sandbox needs *resolved kernel facts*: absolute,
//! symlink-free paths, ports, and variable names. `Allowlist` is that resolved
//! form. Every string that can later reach a Seatbelt profile is checked here,
//! once, so `profile.rs` can stay a dumb renderer.
//!
//! ```text
//!   manifest JSON --capability-cage--> Capability list --lower--> Allowlist
//!   CLI flags (--dir, --tool-dir, --pass-env) ----------------------^
//! ```
//!
//! # Fail closed
//!
//! Anything that cannot be enforced exactly is an error, never a silent
//! no-op: remote hostnames (Seatbelt matches ports, not names), DNS, `ffi`,
//! `thread`, `ui`, glob syntax other than a trailing `/**` or `/*`.

use capability_cage::{Action, Capability, Category};
use coding_adventures_json_value::{parse, JsonValue};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

/// A filesystem grant, already canonical.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PathGrant {
    /// Exactly this path (a file, or a directory without its contents).
    Literal(String),
    /// This path and everything beneath it.
    Subpath(String),
}

impl PathGrant {
    /// The canonical path text.
    pub fn path(&self) -> &str {
        match self {
            PathGrant::Literal(p) | PathGrant::Subpath(p) => p,
        }
    }
}

/// Which programs may be `exec`ed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExecGrant {
    /// `proc:exec:*`.
    Any,
    /// Programs matching these canonical grants (files, or tool directories).
    Only(Vec<PathGrant>),
}

/// An outbound TCP grant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NetGrant {
    /// `net:connect:*:<port>`: any host, this port.
    AnyHostPort(u16),
    /// `net:connect:localhost:<port>` (or `127.0.0.1`).
    LocalhostPort(u16),
}

/// Why an allowlist could not be built.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PolicyError {
    /// The manifest did not parse or validate.
    Manifest(String),
    /// A capability the sandbox cannot enforce exactly.
    Unsupported(String),
    /// A path that is relative, contains control characters, or cannot be
    /// resolved.
    BadPath(String),
    /// A malformed environment variable name.
    BadEnvName(String),
}

impl fmt::Display for PolicyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PolicyError::Manifest(m) => write!(f, "invalid manifest: {m}"),
            PolicyError::Unsupported(m) => write!(f, "unsupported capability: {m}"),
            PolicyError::BadPath(m) => write!(f, "bad path: {m}"),
            PolicyError::BadEnvName(m) => write!(f, "bad environment variable name: {m}"),
        }
    }
}

impl std::error::Error for PolicyError {}

/// The resolved allowlist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Allowlist {
    /// Read grants. Write grants are also readable; see [`Allowlist::allow_write`].
    pub read: Vec<PathGrant>,
    /// Write grants.
    pub write: Vec<PathGrant>,
    /// Exec grants.
    pub exec: ExecGrant,
    /// Outbound network grants.
    pub net: Vec<NetGrant>,
    /// Environment variable names allowed through the scrub.
    pub env_pass: Vec<String>,
}

impl Allowlist {
    /// The empty allowlist: deny everything the profile does not grant implicitly.
    pub fn empty() -> Self {
        Allowlist {
            read: Vec::new(),
            write: Vec::new(),
            exec: ExecGrant::Only(Vec::new()),
            net: Vec::new(),
            env_pass: Vec::new(),
        }
    }

    /// Lower a `required_capabilities.json` manifest into an allowlist.
    pub fn from_manifest_json(json: &str) -> Result<Self, PolicyError> {
        let mut list = Allowlist::empty();
        for cap in &parse_capabilities(json)? {
            let target = cap.target.as_str();
            // Browser storage is declared under `fs` but is not a path. Without
            // this it would resolve as a relative file name.
            if cap.category == Category::Fs && target.starts_with("web-storage:") {
                return Err(PolicyError::Unsupported(format!(
                    "{}:{}:{target} cannot be enforced by the install sandbox",
                    cap.category, cap.action
                )));
            }
            match (cap.category, cap.action) {
                (Category::Fs, Action::Read | Action::List) => list.allow_read(target)?,
                (Category::Fs, Action::Write | Action::Create | Action::Delete) => {
                    list.allow_write(target)?
                }
                (Category::Proc, Action::Exec) => list.allow_exec(target)?,
                (Category::Proc, Action::Fork) => {} // fork is always allowed; exec is the gate
                (Category::Net, Action::Connect) => list.allow_connect(target)?,
                (Category::Env, Action::Read) => list.allow_env(target)?,
                (c, a) => {
                    return Err(PolicyError::Unsupported(format!(
                        "{c}:{a}:{target} cannot be enforced by the install sandbox"
                    )))
                }
            }
        }
        Ok(list)
    }

    /// Grant read of `target` (see [`resolve_path`] for syntax).
    pub fn allow_read(&mut self, target: &str) -> Result<(), PolicyError> {
        push_unique(&mut self.read, resolve_path(target)?);
        Ok(())
    }

    /// Grant write (and read, which a writer always needs) of `target`.
    pub fn allow_write(&mut self, target: &str) -> Result<(), PolicyError> {
        let grant = resolve_path(target)?;
        push_unique(&mut self.read, grant.clone());
        push_unique(&mut self.write, grant);
        Ok(())
    }

    /// Grant exec of one program (`*` = any). The path is canonicalised so a
    /// symlinked `node` is granted as the file it really is.
    pub fn allow_exec(&mut self, target: &str) -> Result<(), PolicyError> {
        if target == "*" {
            self.exec = ExecGrant::Any;
            return Ok(());
        }
        let canonical = canonical_existing(target)?;
        self.push_exec(PathGrant::Literal(canonical.clone()));
        // Exec of a file implies being able to read it.
        push_unique(&mut self.read, PathGrant::Literal(canonical));
        Ok(())
    }

    /// Grant a toolchain directory: read everything under it and exec of any
    /// program inside it. Used for `--tool-dir` (node, npm, ruby, ...).
    pub fn allow_tool_dir(&mut self, dir: &str) -> Result<(), PolicyError> {
        let canonical = canonical_existing(dir)?;
        push_unique(&mut self.read, PathGrant::Subpath(canonical.clone()));
        self.push_exec(PathGrant::Subpath(canonical));
        Ok(())
    }

    fn push_exec(&mut self, grant: PathGrant) {
        if let ExecGrant::Only(list) = &mut self.exec {
            push_unique(list, grant);
        }
    }

    /// Grant outbound TCP: `localhost:PORT`, `127.0.0.1:PORT` or `*:PORT`.
    pub fn allow_connect(&mut self, target: &str) -> Result<(), PolicyError> {
        let unsupported = || {
            PolicyError::Unsupported(format!(
                "net:connect:{target}: Seatbelt can scope a port, or localhost:port, \
                 but not a remote hostname"
            ))
        };
        let (host, port) = target.rsplit_once(':').ok_or_else(unsupported)?;
        let port: u16 = port.parse().map_err(|_| unsupported())?;
        let grant = match host {
            "*" => NetGrant::AnyHostPort(port),
            "localhost" | "127.0.0.1" => NetGrant::LocalhostPort(port),
            _ => return Err(unsupported()),
        };
        if !self.net.contains(&grant) {
            self.net.push(grant);
        }
        Ok(())
    }

    /// Let environment variable `name` through the scrub.
    pub fn allow_env(&mut self, name: &str) -> Result<(), PolicyError> {
        let mut chars = name.chars();
        let ok = matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == '_')
            && chars.all(|c| c.is_ascii_alphanumeric() || c == '_');
        if !ok {
            return Err(PolicyError::BadEnvName(name.to_string()));
        }
        if !self.env_pass.iter().any(|n| n == name) {
            self.env_pass.push(name.to_string());
        }
        Ok(())
    }
}

/// Parse the `capabilities` array of a `required_capabilities.json`.
///
/// Each entry is validated by `capability_cage::Capability::new` (known
/// category/action pair, non-empty target). `Manifest::load_from_str` is
/// deliberately *not* used: it also applies spec 13's agent read/write
/// separation rule, which models what an *agent* may combine. An install
/// allowlist describes what we *permit* a script to do, and any realistic one
/// (read toolchain, write package dir, exec node) would trip that rule.
fn parse_capabilities(json: &str) -> Result<Vec<Capability>, PolicyError> {
    let bad = |m: String| PolicyError::Manifest(m);
    let root = parse(json).map_err(|e| bad(e.to_string()))?;
    let JsonValue::Object(top) = &root else {
        return Err(bad("top-level value must be an object".into()));
    };
    let field = |obj: &[(String, JsonValue)], key: &str| -> Option<String> {
        obj.iter()
            .find(|(k, _)| k == key)
            .and_then(|(_, v)| match v {
                JsonValue::String(s) => Some(s.clone()),
                _ => None,
            })
    };
    let Some((_, JsonValue::Array(entries))) = top.iter().find(|(k, _)| k == "capabilities") else {
        return Err(bad("missing capabilities array".into()));
    };
    let mut caps = Vec::new();
    for (i, entry) in entries.iter().enumerate() {
        let JsonValue::Object(obj) = entry else {
            return Err(bad(format!("capabilities[{i}] must be an object")));
        };
        let get = |key: &str| {
            field(obj, key).ok_or_else(|| bad(format!("capabilities[{i}] missing {key}")))
        };
        let category: Category = get("category")?
            .parse()
            .map_err(|()| bad(format!("capabilities[{i}]: unknown category")))?;
        let action: Action = get("action")?
            .parse()
            .map_err(|()| bad(format!("capabilities[{i}]: unknown action")))?;
        let cap = Capability::new(
            category,
            action,
            get("target")?,
            field(obj, "justification").unwrap_or_default(),
        )
        .map_err(|e| bad(format!("capabilities[{i}]: {e}")))?;
        caps.push(cap);
    }
    Ok(caps)
}

fn push_unique(list: &mut Vec<PathGrant>, grant: PathGrant) {
    if !list.contains(&grant) {
        list.push(grant);
    }
}

/// Reject anything that could change the meaning of a profile literal.
///
/// Quotes and backslashes are escaped by the renderer; control characters
/// (newline especially) are refused outright because a profile is line- and
/// paren-structured text and there is no reason a package path needs them.
fn check_text(path: &str) -> Result<(), PolicyError> {
    if path.is_empty() || path.chars().any(char::is_control) {
        return Err(PolicyError::BadPath(format!(
            "{path:?}: empty or contains control characters"
        )));
    }
    Ok(())
}

/// Canonicalise a path that must already exist (symlinks resolved, so the
/// kernel's own canonical path matches the profile literal).
fn canonical_existing(target: &str) -> Result<String, PolicyError> {
    check_text(target)?;
    if !Path::new(target).is_absolute() {
        return Err(PolicyError::BadPath(format!("{target}: must be absolute")));
    }
    let canonical = fs::canonicalize(target)
        .map_err(|e| PolicyError::BadPath(format!("{target}: cannot resolve: {e}")))?;
    path_text(&canonical)
}

fn path_text(path: &Path) -> Result<String, PolicyError> {
    let text = path
        .to_str()
        .ok_or_else(|| PolicyError::BadPath(format!("{path:?}: not valid UTF-8")))?;
    check_text(text)?;
    Ok(text.to_string())
}

/// Resolve one filesystem target into a canonical grant.
///
/// Syntax: an absolute path; a trailing `/**` or `/*` means "this directory
/// and everything beneath". Any other `*`, `?`, `[`, `]` is rejected. An
/// existing directory is a `Subpath` (a package dir grant covers its
/// `node_modules`); an existing file is a `Literal`; a not-yet-existing path
/// is a `Literal` under its canonical parent (so a script may create it).
pub fn resolve_path(target: &str) -> Result<PathGrant, PolicyError> {
    check_text(target)?;
    let (base, recursive) = match target
        .strip_suffix("/**")
        .or_else(|| target.strip_suffix("/*"))
    {
        Some(base) => (base, true),
        None => (target, false),
    };
    if base.chars().any(|c| matches!(c, '*' | '?' | '[' | ']')) {
        return Err(PolicyError::BadPath(format!(
            "{target}: only a trailing /** or /* glob is supported"
        )));
    }
    let base = if base.is_empty() { "/" } else { base };
    let path = Path::new(base);
    if !path.is_absolute() {
        return Err(PolicyError::BadPath(format!("{target}: must be absolute")));
    }
    if let Ok(canonical) = fs::canonicalize(path) {
        let text = path_text(&canonical)?;
        return Ok(if recursive || canonical.is_dir() {
            PathGrant::Subpath(text)
        } else {
            PathGrant::Literal(text)
        });
    }
    if recursive {
        return Err(PolicyError::BadPath(format!(
            "{target}: directory does not exist"
        )));
    }
    let parent = path
        .parent()
        .ok_or_else(|| PolicyError::BadPath(format!("{target}: no parent")))?;
    let name = path
        .file_name()
        .ok_or_else(|| PolicyError::BadPath(format!("{target}: no file name")))?;
    let parent: PathBuf = fs::canonicalize(parent)
        .map_err(|e| PolicyError::BadPath(format!("{target}: parent cannot resolve: {e}")))?;
    Ok(PathGrant::Literal(path_text(&parent.join(name))?))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn manifest_lowers_each_supported_capability() {
        let json = r#"{"version":1,"package":"rust/x","capabilities":[
          {"category":"fs","action":"read","target":"/usr/lib/**","justification":"j"},
          {"category":"fs","action":"write","target":"/tmp","justification":"j"},
          {"category":"proc","action":"exec","target":"/bin/sh","justification":"j"},
          {"category":"net","action":"connect","target":"localhost:8080","justification":"j"},
          {"category":"env","action":"read","target":"NPM_CONFIG_CACHE","justification":"j"}
        ],"justification":"j"}"#;
        let list = Allowlist::from_manifest_json(json).unwrap();
        assert!(list
            .read
            .contains(&PathGrant::Subpath("/usr/lib".to_string())));
        assert!(list
            .write
            .iter()
            .any(|g| matches!(g, PathGrant::Subpath(_))));
        // Exec grants are canonicalised too: /bin/sh is a real file on macOS
        // but a symlink (to dash) on Debian and Ubuntu, so compare against the
        // canonical path rather than the spelling in the manifest.
        let sh = std::fs::canonicalize("/bin/sh").unwrap();
        let sh = sh.to_str().unwrap();
        assert!(
            matches!(&list.exec, ExecGrant::Only(v) if v.iter().any(|p| p.path() == sh)),
            "exec grants {:?} do not include canonical {sh}",
            list.exec
        );
        assert_eq!(list.net, vec![NetGrant::LocalhostPort(8080)]);
        assert_eq!(list.env_pass, vec!["NPM_CONFIG_CACHE".to_string()]);
    }

    #[test]
    fn unenforceable_capabilities_are_rejected_not_ignored() {
        for (cat, act, target) in [
            ("net", "connect", "api.example.com:443"),
            ("net", "dns", "*"),
            ("ffi", "call", "libc"),
            ("thread", "spawn", "worker"),
        ] {
            let json = format!(
                r#"{{"version":1,"package":"x","capabilities":[{{"category":"{cat}","action":"{act}","target":"{target}","justification":"j"}}],"justification":"j"}}"#
            );
            let err = Allowlist::from_manifest_json(&json);
            assert!(
                matches!(
                    err,
                    Err(PolicyError::Unsupported(_)) | Err(PolicyError::Manifest(_))
                ),
                "{cat}:{act} -> {err:?}"
            );
        }
    }

    #[test]
    fn device_categories_and_web_storage_are_rejected_as_unsupported() {
        let uuid = "service:0000180d-0000-1000-8000-00805f9b34fb";
        for (cat, act, target) in [
            ("audio", "write", "default"),
            ("clipboard", "read", "default"),
            ("clipboard", "write", "default"),
            ("gpu", "exec", "default"),
            ("serial", "read", "/dev/ttyUSB0"),
            ("serial", "write", "COM3"),
            ("bluetooth", "list", "*"),
            ("bluetooth", "connect", uuid),
            ("hid", "list", "*"),
            ("hid", "connect", "1050:0407"),
            ("notification", "write", "default"),
            ("fs", "read", "web-storage:progress"),
            ("fs", "write", "web-storage:progress"),
        ] {
            let json = format!(
                r#"{{"version":1,"package":"x","capabilities":[{{"category":"{cat}","action":"{act}","target":"{target}","justification":"j"}}],"justification":"j"}}"#
            );
            let err = Allowlist::from_manifest_json(&json);
            assert!(
                matches!(err, Err(PolicyError::Unsupported(_))),
                "{cat}:{act} -> {err:?}"
            );
        }
    }

    #[test]
    fn paths_must_be_absolute_glob_free_and_control_free() {
        assert!(resolve_path("relative/path").is_err());
        assert!(resolve_path("/tmp/a*b").is_err());
        assert!(resolve_path("/tmp/a\nb").is_err());
        assert!(resolve_path("").is_err());
        assert!(resolve_path("/definitely/not/a/dir/**").is_err());
    }

    #[test]
    fn nonexistent_file_resolves_under_canonical_parent() {
        let grant = resolve_path("/tmp/install-sandbox-not-yet-created").unwrap();
        let canonical_tmp = fs::canonicalize("/tmp").unwrap();
        assert_eq!(
            grant,
            PathGrant::Literal(format!(
                "{}/install-sandbox-not-yet-created",
                canonical_tmp.display()
            ))
        );
    }

    #[test]
    fn quotes_in_paths_are_kept_for_the_renderer_to_escape() {
        // The policy layer accepts quotes and parentheses (legal in file
        // names); escaping is profile.rs's job and is tested there.
        let dir = std::env::temp_dir().join("is-q\"uo(te)");
        fs::create_dir_all(&dir).unwrap();
        let grant = resolve_path(dir.to_str().unwrap()).unwrap();
        assert!(grant.path().contains("q\"uo(te)"));
        fs::remove_dir(&dir).unwrap();
    }

    #[test]
    fn env_names_are_validated() {
        let mut l = Allowlist::empty();
        assert!(l.allow_env("GOOD_NAME1").is_ok());
        assert!(l.allow_env("1BAD").is_err());
        assert!(l.allow_env("A=B").is_err());
        assert!(l.allow_env("").is_err());
    }
}

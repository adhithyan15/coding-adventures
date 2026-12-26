//! Reading a JVM child's stderr on a host that sets Java option variables
//! (issue #22992).
//!
//! When `JAVA_TOOL_OPTIONS`, `_JAVA_OPTIONS` or `JDK_JAVA_OPTIONS` is set —
//! commonly to hand every JVM a proxy and a trust store — the JVM announces it
//! on stderr before the program starts:
//!
//! ```text
//!   NOTE: Picked up JDK_JAVA_OPTIONS: -Dx=1          <- the `java` launcher
//!   Picked up JAVA_TOOL_OPTIONS: -Dhttps.proxy...    <- the VM
//!   Picked up _JAVA_OPTIONS: -XX:+Unlock...          <- the VM
//!   42                                               <- the program
//! ```
//!
//! A harness that parses all of stderr as the program's result then reads a
//! banner instead of `42`.
//!
//! We strip the banner rather than removing the variables from the child: the
//! JVM under test then runs with the same options as every other JVM on the
//! host (which may be needed, e.g. for the proxy), and nothing is hidden.
//!
//! The rule is deliberately narrow:
//!
//! | stderr line                                   | dropped?           |
//! |-----------------------------------------------|--------------------|
//! | a notice, before any other line               | yes                |
//! | a notice after program output                 | no, program's own  |
//! | `x: Picked up _JAVA_OPTIONS:` (not at start)  | no                 |
//! | any other leading line, e.g. a JVM warning    | no                 |

/// The exact line starts the JVM uses. `NOTE: ` is how the `java` launcher
/// (as opposed to the VM inside it) words the `JDK_JAVA_OPTIONS` notice; the
/// bare spelling is accepted too.
const NOTICE_PREFIXES: [&str; 4] = [
    "Picked up JAVA_TOOL_OPTIONS:",
    "Picked up _JAVA_OPTIONS:",
    "Picked up JDK_JAVA_OPTIONS:",
    "NOTE: Picked up JDK_JAVA_OPTIONS:",
];

/// `stderr` without the JVM's leading option notices. Everything from the first
/// other line onwards is returned byte for byte.
pub fn strip_jvm_notices(stderr: &str) -> &str {
    let mut rest = stderr;
    while NOTICE_PREFIXES.iter().any(|prefix| rest.starts_with(prefix)) {
        // Drop one whole line, its newline included.
        rest = rest.find('\n').map_or("", |end| &rest[end + 1..]);
    }
    rest
}

#[cfg(test)]
mod tests {
    use super::strip_jvm_notices;

    #[test]
    fn a_notice_then_a_result_leaves_the_result() {
        let stderr = "Picked up JAVA_TOOL_OPTIONS: -Da=b\n42\n";
        assert_eq!(strip_jvm_notices(stderr), "42\n");
    }

    #[test]
    fn every_notice_in_a_run_is_skipped() {
        let stderr = "NOTE: Picked up JDK_JAVA_OPTIONS: -Da=1\r\n\
                      Picked up JAVA_TOOL_OPTIONS: -Db=2\r\n\
                      Picked up _JAVA_OPTIONS: -Dc=3\r\n\
                      Picked up JDK_JAVA_OPTIONS: -Dd=4\r\n\
                      -7\r\n";
        assert_eq!(strip_jvm_notices(stderr), "-7\r\n");
        assert_eq!(strip_jvm_notices("Picked up _JAVA_OPTIONS: -Dc=3"), "");
    }

    #[test]
    fn a_program_line_that_mentions_picked_up_is_kept() {
        for stderr in [
            "she Picked up JAVA_TOOL_OPTIONS: nothing\n42",
            "Picked up the pieces\n42",
            " Picked up _JAVA_OPTIONS: indented\n",
            // Same words as a notice, but written after the program started.
            "42\nPicked up _JAVA_OPTIONS: printed by the program\n",
        ] {
            assert_eq!(strip_jvm_notices(stderr), stderr);
        }
    }

    /// Negative control: the parse the harness does fails on the raw text, so
    /// the helper is what makes it succeed; and stripping does not make a
    /// genuine diagnostic look like a result.
    #[test]
    fn only_the_stripped_notice_text_parses() {
        let noisy = "Picked up _JAVA_OPTIONS: -Da=b\n42";
        assert!(noisy.parse::<i32>().is_err());
        assert_eq!(strip_jvm_notices(noisy).parse::<i32>(), Ok(42));
        let broken = "Picked up _JAVA_OPTIONS: -Da=b\nError: no main class\n42";
        assert!(strip_jvm_notices(broken).parse::<i32>().is_err());
    }

    /// The prefixes match what a real launcher prints. The variables are set on
    /// the child `Command` only, never on this process. Skips without `java`.
    #[test]
    fn a_real_jvm_banner_is_fully_skipped() {
        let Ok(out) = std::process::Command::new("java")
            .arg("-version")
            .env("JDK_JAVA_OPTIONS", "-Dnotice.jdk=1")
            .env("JAVA_TOOL_OPTIONS", "-Dnotice.tool=1")
            .env("_JAVA_OPTIONS", "-Dnotice.underscore=1")
            .output()
        else {
            eprintln!("SKIP a_real_jvm_banner_is_fully_skipped: java unavailable");
            return;
        };
        let stderr = String::from_utf8_lossy(&out.stderr);
        let rest = strip_jvm_notices(&stderr);
        assert!(stderr.contains("Picked up _JAVA_OPTIONS:"), "{stderr:?}");
        assert!(!rest.contains("Picked up"), "{rest:?}");
        assert!(rest.contains("version"), "{rest:?}");
    }
}

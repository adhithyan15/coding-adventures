//! # The command line: `ingotg1-render`
//!
//! The binary is a thin wrapper over [`run`], which takes its arguments and its two output
//! streams as values, so the tests can drive it without a process. It is the **only** code in
//! this crate that writes a file, and it writes only to the paths named on its command line:
//!
//! ```text
//!   ingotg1-render --shader S3 --frame 1 --out frame.ppm [--vcd group.vcd] [--check]
//! ```
//!
//! | option | meaning |
//! |---|---|
//! | `--shader NAME` | one of `S1..S6`, `T1`, `T2` (spec 8), run on the chip |
//! | `--frame N` | the frame after reset, default `0`. `0` is the natural first frame (the start-up exception applies); `N >= 1` is reached by seek and shows counter `N mod 256` |
//! | `--out FILE` | the PPM (P6) file to write (required) |
//! | `--vcd FILE` | optionally, the VCD of group 20 and of the hsync pulse of line 0 of the **same frame** as `--frame` (for `--frame 0`, traced from reset, like the PPM); must not be the same path as `--out` |
//! | `--check` | compare with the closed form, print the counts, and exit 1 on any mismatch |
//!
//! ## How the files are written
//!
//! Each output is written to a **temporary file in the same directory** (`.NAME.tmpN`, opened
//! with `create_new`, so an existing name, a planted symlink included, is skipped and never
//! followed) and then renamed over the final path. `rename` replaces the directory entry, so a
//! symlink planted at the final path is replaced and not followed, and overwriting an existing
//! output is still the normal case. If a write fails, the temporary file is left behind (the
//! crate declares no `fs:delete` capability) and the error names it.
//!
//! Exit codes: `0` success, `1` a `--check` mismatch (the files are still written, so the
//! picture can be inspected), `2` a usage or I/O error.

use std::io::Write;
use std::path::{Path, PathBuf};

use ingotg1_isa::reference::Golden;

use crate::chip::{chip, gpu, render};
use crate::ppm::encode;
use crate::recover::Frame;
use crate::reference::{compare, expected};
use crate::vcd::group_trace;

/// The usage text, printed for `--help` and after a usage error.
pub const USAGE: &str =
    "usage: ingotg1-render --shader <S1|S2|S3|S4|S5|S6|T1|T2> --out <file.ppm>\n\
     \x20                     [--frame <n>] [--vcd <file.vcd>] [--check]\n\
     \n\
     Runs one golden shader on the Ingot-G1 netlist for one 640x480 frame and writes it as PPM.\n";

/// What the command line asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// Print the usage text and stop.
    Help,
    /// Render one frame.
    Render(Options),
}

/// The options of a render.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    /// The golden shader to run.
    pub shader: Golden,
    /// The frame number since reset (`0` is the natural first frame).
    pub frame: u64,
    /// The PPM file to write.
    pub out: PathBuf,
    /// The VCD file to write, if asked for.
    pub vcd: Option<PathBuf>,
    /// Whether to compare with the closed form.
    pub check: bool,
}

/// The shader named `name` (case-insensitive), or the list of valid names.
pub fn parse_shader(name: &str) -> Result<Golden, String> {
    Golden::ALL
        .iter()
        .copied()
        .find(|g| g.name().eq_ignore_ascii_case(name))
        .ok_or_else(|| {
            let names: Vec<&str> = Golden::ALL.iter().map(|g| g.name()).collect();
            format!(
                "unknown shader {name:?}; expected one of {}",
                names.join(", ")
            )
        })
}

/// Parse the arguments (without the program name).
pub fn parse(args: &[String]) -> Result<Command, String> {
    let mut shader = None;
    let mut out = None;
    let mut vcd = None;
    let mut frame = 0u64;
    let mut check = false;
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(Command::Help),
            "--shader" => shader = Some(parse_shader(value(&mut it, arg)?)?),
            "--out" => out = Some(PathBuf::from(value(&mut it, arg)?)),
            "--vcd" => vcd = Some(PathBuf::from(value(&mut it, arg)?)),
            "--frame" => {
                let text = value(&mut it, arg)?;
                frame = text
                    .parse()
                    .map_err(|_| format!("--frame expects a whole number, got {text:?}"))?;
            }
            "--check" => check = true,
            other => return Err(format!("unknown argument {other:?}")),
        }
    }
    let out: PathBuf = out.ok_or("--out is required")?;
    if vcd.as_ref() == Some(&out) {
        return Err(format!(
            "--out and --vcd are the same path ({}): the second write would replace the first",
            out.display()
        ));
    }
    Ok(Command::Render(Options {
        shader: shader.ok_or("--shader is required")?,
        frame,
        out,
        vcd,
        check,
    }))
}

/// The value that follows `flag`.
fn value<'a>(it: &mut impl Iterator<Item = &'a String>, flag: &str) -> Result<&'a str, String> {
    it.next()
        .map(String::as_str)
        .ok_or_else(|| format!("{flag} needs a value"))
}

/// Run the command line. Returns the process exit code (see the module doc).
pub fn run(args: &[String], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    match parse(args) {
        Ok(Command::Help) => {
            let _ = write!(out, "{USAGE}");
            0
        }
        Err(msg) => {
            let _ = writeln!(err, "ingotg1-render: {msg}\n{USAGE}");
            2
        }
        Ok(Command::Render(options)) => match render_to_files(&options, out, err) {
            Ok(code) => code,
            Err(msg) => {
                let _ = writeln!(err, "ingotg1-render: {msg}");
                2
            }
        },
    }
}

/// Compare `got` with the closed form of `shader` at frame `frame_no`, print the counts on
/// `out`, print up to ten mismatches on `err`, and return the check's exit code (0 exact, 1 not).
/// Frame 0 is the first frame after reset, so its 32 start-up clocks are excluded.
pub(crate) fn report_check(
    shader: Golden,
    frame_no: u64,
    got: &Frame,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let shown = (frame_no % 256) as u8;
    let comparison = compare(got, &expected(shader, shown), frame_no == 0);
    let _ = writeln!(
        out,
        "{} frame {frame_no} (f = {shown}): {} pixels checked, {} excluded (start-up), {} mismatches",
        shader.name(),
        comparison.checked,
        comparison.excluded,
        comparison.mismatches.len()
    );
    for m in comparison.mismatches.iter().take(10) {
        let _ = writeln!(
            err,
            "  mismatch at x={} y={}: got {} want {}",
            m.x, m.y, m.got, m.want
        );
    }
    i32::from(!comparison.is_exact())
}

/// Write `bytes` to `path`, the one place a file is written, with the path in any error.
///
/// The bytes go to a new temporary file next to `path` (`create_new`: it fails rather than
/// follows if the name exists, a symlink included, and the next name is tried), are flushed to
/// disk, and the temporary file is renamed over `path`. A symlink planted at `path` is replaced
/// by the rename, not written through. A failed write leaves the temporary file and names it.
pub fn write_output(path: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::ErrorKind;
    let name = path
        .file_name()
        .ok_or_else(|| format!("cannot write {}: not a file name", path.display()))?
        .to_string_lossy()
        .into_owned();
    let dir = path.parent().filter(|d| !d.as_os_str().is_empty());
    for n in 0..64u32 {
        let tmp_name = format!(".{name}.tmp{n}");
        let tmp = dir.map_or_else(|| PathBuf::from(&tmp_name), |d| d.join(&tmp_name));
        let mut file = match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
        {
            Ok(f) => f,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("cannot write {}: {e}", path.display())),
        };
        return file
            .write_all(bytes)
            .and_then(|()| file.sync_all())
            .and_then(|()| std::fs::rename(&tmp, path))
            .map_err(|e| {
                format!(
                    "cannot write {} (temporary file {} left behind): {e}",
                    path.display(),
                    tmp.display()
                )
            });
    }
    Err(format!(
        "cannot write {}: no free temporary file name",
        path.display()
    ))
}

/// Render, optionally check, and write the requested files.
fn render_to_files(
    options: &Options,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<i32, String> {
    // Refuse an output that cannot be written before the 420,000-clock render, not after it:
    // a path with no file name (`..`, `/`), one ending in a separator (`d/`), an existing
    // directory, or a missing parent directory. Found after the render, each would leave a
    // temporary file behind for every attempt.
    for path in std::iter::once(&options.out).chain(options.vcd.iter()) {
        let trailing = path
            .as_os_str()
            .to_string_lossy()
            .ends_with(std::path::is_separator);
        if path.file_name().is_none() || trailing || path.is_dir() {
            return Err(format!("cannot write {}: not a file name", path.display()));
        }
        let dir = path.parent().filter(|d| !d.as_os_str().is_empty());
        if dir.is_some_and(|d| !d.is_dir()) {
            return Err(format!(
                "cannot write {}: its directory does not exist",
                path.display()
            ));
        }
    }
    // The parser refused two equal paths; this catches two spellings of one file (`a/../x` and
    // `x`) by comparing where the directories and the file names resolve to.
    if let Some(vcd) = &options.vcd {
        let resolved = |p: &Path| {
            let dir = p.parent().filter(|d| !d.as_os_str().is_empty());
            let dir = dir.unwrap_or_else(|| Path::new("."));
            dir.canonicalize()
                .ok()
                .zip(p.file_name().map(|n| n.to_owned()))
        };
        if resolved(&options.out).is_some_and(|a| Some(a) == resolved(vcd)) {
            return Err(format!(
                "--out and --vcd name the same file ({})",
                options.out.display()
            ));
        }
    }
    let netlist = chip().map_err(|e| e.to_string())?;
    let roms = [options.shader.image().rom_image()];
    let mut harness = gpu(&netlist, &roms).map_err(|e| e.to_string())?;
    let rendered = render(&mut harness, options.frame).map_err(|e| e.to_string());
    let frame = rendered?.remove(0);
    let shown = (options.frame % 256) as u8;

    let code = if options.check {
        report_check(options.shader, options.frame, &frame, out, err)
    } else {
        0
    };

    write_output(&options.out, &encode(&frame))?;
    let _ = writeln!(out, "wrote {}", options.out.display());

    if let Some(path) = &options.vcd {
        let text = group_trace(&mut harness, 0, &roms[0], shown, options.frame == 0)
            .map_err(|e| e.to_string())?;
        write_output(path, text.as_bytes())?;
        let _ = writeln!(out, "wrote {}", path.display());
    }
    Ok(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    /// The parser accepts every option, defaults the frame to 0, and reads shader names
    /// case-insensitively.
    #[test]
    fn the_options_parse_and_the_defaults_hold() {
        let cmd = parse(&args(&[
            "--shader", "s3", "--out", "a.ppm", "--frame", "256", "--vcd", "b.vcd", "--check",
        ]))
        .unwrap();
        assert_eq!(
            cmd,
            Command::Render(Options {
                shader: Golden::S3,
                frame: 256,
                out: PathBuf::from("a.ppm"),
                vcd: Some(PathBuf::from("b.vcd")),
                check: true,
            })
        );
        let minimal = parse(&args(&["--shader", "T2", "--out", "c.ppm"])).unwrap();
        assert_eq!(
            minimal,
            Command::Render(Options {
                shader: Golden::T2,
                frame: 0,
                out: PathBuf::from("c.ppm"),
                vcd: None,
                check: false,
            })
        );
        assert_eq!(parse(&args(&["--help"])), Ok(Command::Help));
        assert_eq!(parse(&args(&["-h"])), Ok(Command::Help));
    }

    /// Every usage error names what is wrong.
    #[test]
    fn the_usage_errors_name_the_problem() {
        assert!(parse(&args(&["--out", "a.ppm"]))
            .unwrap_err()
            .contains("--shader"));
        assert!(parse(&args(&["--shader", "S1"]))
            .unwrap_err()
            .contains("--out"));
        assert!(parse(&args(&["--shader", "S9", "--out", "a"]))
            .unwrap_err()
            .contains("unknown shader"));
        assert!(
            parse(&args(&["--shader", "S1", "--out", "a", "--frame", "x"]))
                .unwrap_err()
                .contains("whole number")
        );
        assert!(parse(&args(&["--shader"]))
            .unwrap_err()
            .contains("needs a value"));
        assert!(parse(&args(&["--bogus"]))
            .unwrap_err()
            .contains("unknown argument"));
    }

    /// `run` maps a usage error to exit code 2 and prints the usage on stderr, and `--help`
    /// prints it on stdout with exit code 0. No simulation runs in either case.
    #[test]
    fn run_reports_usage_on_the_right_stream() {
        let mut out = Vec::new();
        let mut err = Vec::new();
        assert_eq!(run(&args(&["--help"]), &mut out, &mut err), 0);
        assert!(String::from_utf8_lossy(&out).contains("usage:"));
        assert!(err.is_empty());

        let mut out = Vec::new();
        let mut err = Vec::new();
        assert_eq!(run(&args(&["--shader", "S1"]), &mut out, &mut err), 2);
        assert!(out.is_empty());
        assert!(String::from_utf8_lossy(&err).contains("--out is required"));
    }

    /// A right frame passes and says so; frame 0's 32 start-up clocks are reported as excluded.
    #[test]
    fn the_check_passes_for_the_right_frame() {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = report_check(Golden::S1, 0, &expected(Golden::S1, 0), &mut out, &mut err);
        assert_eq!(code, 0);
        let text = String::from_utf8_lossy(&out).into_owned();
        assert!(text.contains("32 excluded"), "{text}");
        assert!(text.contains("0 mismatches"), "{text}");
        assert!(err.is_empty());
    }

    /// A wrong frame fails the check (exit 1) and each mismatch is printed with its coordinates.
    #[test]
    fn a_wrong_frame_fails_the_check_and_names_the_pixels() {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = report_check(Golden::S1, 3, &expected(Golden::S2, 3), &mut out, &mut err);
        assert_eq!(code, 1);
        assert!(String::from_utf8_lossy(&out).contains("mismatches"));
        assert!(String::from_utf8_lossy(&err).contains("mismatch at x=0 y=0"));
    }

    /// Writing to a path that is a directory is a reported error, naming the path.
    #[test]
    fn a_write_that_fails_is_a_reported_error() {
        let err = write_output(Path::new("."), b"x").unwrap_err();
        assert!(err.starts_with("cannot write ."), "{err}");
        let err = write_output(Path::new("/"), b"x").unwrap_err();
        assert!(err.contains("not a file name"), "{err}");
    }
}

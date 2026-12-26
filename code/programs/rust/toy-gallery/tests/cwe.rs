//! BR10 exploit tests for the toy-gallery program.

// Test code may relax the BR10 no-panic and numeric sets (section 3.9).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unreachable,
    clippy::indexing_slicing,
    clippy::string_slice,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::integer_division_remainder_used,
    clippy::let_underscore_must_use,
    clippy::panic_in_result_fn
)]

mod support;

use gallery_corpus::{ByteStore, Format, StoreError};
use image_oracle::{CodecUnderTest, Decoded, Refusal};
use image_oracle_process::{ProcessOutput, ProcessRequest, ProcessRunner, RunError, Tool};
#[cfg(unix)]
use support::corpus_dir;
use support::{gif, picture, scratch, At, FakeHost, Fixed, Shelf};
use toy_gallery::app::{ingest, thumbnail, GalleryLimits, GalleryStore, IngestError, Upload};
use toy_gallery::cli::{run, ToolPaths};
use toy_gallery::codecs::{Gif, Jpeg, Png};
use toy_gallery::host::{open_for_read, read_regular_with, DirStore, SystemRunner};
use toy_gallery::probe::declared_pixels;

const GIF: Gif = Gif {
    max_pixels: 1 << 24,
};
const JPEG: Jpeg = Jpeg {
    max_pixels: 1 << 24,
};

fn post(
    shelf: &mut Shelf,
    limits: &GalleryLimits,
    name: &str,
    caption: &str,
    bytes: &[u8],
) -> Result<toy_gallery::app::Post, IngestError> {
    let upload = Upload {
        name,
        caption,
        bytes,
    };
    ingest(shelf, &At(0), &[&JPEG, &GIF], limits, &upload)
}

fn default() -> GalleryLimits {
    GalleryLimits::default()
}

/// A GIF whose only frame claims `width` x `height`.
fn claims(width: u16, height: u16) -> Vec<u8> {
    let mut file = gif(1, 1, 1);
    let at = file.iter().position(|&b| b == 0x2C).unwrap() + 5;
    file[at..at + 2].copy_from_slice(&width.to_le_bytes());
    file[at + 2..at + 4].copy_from_slice(&height.to_le_bytes());
    file
}

/// A JPEG that is nothing but a frame header of 65535 x 65535.
const HUGE_JPEG: &[u8] =
    b"\xff\xd8\xff\xc0\0\x11\x08\xff\xff\xff\xff\x03\x01\x11\0\x02\x11\x01\x03\x11\x01\xff\xda\0\x02";

#[test]
fn cwe_248_every_prefix_of_an_upload_returns() {
    for file in [gif(9, 9, 3), HUGE_JPEG.to_vec()] {
        for end in 0..=file.len() {
            let _ = post(&mut Shelf::default(), &default(), "f", "", &file[..end]);
        }
    }
}

#[test]
fn cwe_190_the_largest_declared_size_does_not_wrap_to_a_small_one() {
    // The twin: the size guard multiplying in the header's own 16 bits. A
    // 65535 x 65535 frame becomes one pixel and passes the limit.
    let twin = |h: u16, w: u16| u64::from(h.wrapping_mul(w));
    assert!(twin(65535, 65535) <= default().max_pixels);
    assert_eq!(
        declared_pixels(gallery_corpus::Format::Jpeg, HUGE_JPEG),
        65535 * 65535
    );
}

#[test]
fn cwe_197_a_thumbnail_of_an_extreme_shape_keeps_one_pixel() {
    // The twin: the thumbnail's own scaling without its floor. Integer
    // division truncates the short side of a 1 x 100000 picture to nothing.
    let twin = |side: u64, edge: u64, long: u64| side * edge / long;
    assert_eq!(twin(1, 64, 100_000), 0);
    let small = thumbnail(&picture(1, 100_000), 64);
    assert_eq!((small.width, small.height), (1, 64));
}

#[test]
fn cwe_1335_a_gif_table_size_field_shifts_within_range() {
    // Only the low three bits size the colour table. Every value of the other
    // bits must leave the 7 x 5 image after the table findable.
    for packed in 0x80..=0xFFu8 {
        let mut file = b"GIF89a\x01\0\x01\0".to_vec();
        file.extend([packed, 0, 0]);
        file.extend(vec![0; 3 << ((packed & 7) + 1)]);
        file.extend(b"\x2c\0\0\0\0\x07\0\x05\0\0");
        assert_eq!(
            declared_pixels(gallery_corpus::Format::Gif, &file),
            35,
            "{packed:#x}"
        );
    }
}

#[test]
fn cwe_369_a_picture_with_a_zero_side_never_reaches_the_scaler() {
    // A decoder that answers "0 x 5" would hand the thumbnail and export code
    // a zero to divide and chunk by.
    let none = Fixed::new(|| {
        Ok(Decoded {
            image: picture(0, 0),
            damaged: false,
        })
    });
    let flat = Fixed::new(|| {
        Ok(Decoded {
            image: picture(0, 5),
            damaged: false,
        })
    });
    for codec in [&none, &flat] {
        let mut shelf = Shelf::default();
        let upload = Upload {
            name: "",
            caption: "",
            bytes: &gif(1, 1, 1),
        };
        let result = ingest(&mut shelf, &At(0), &[codec], &default(), &upload);
        assert_eq!(result, Err(IngestError::DecoderFailed));
        assert!(shelf.items.borrow().is_empty());
    }
}

#[test]
fn cwe_129_headers_pointing_past_the_end_are_not_followed() {
    let mut file = gif(1, 1, 1);
    file[10] = 0xF7; // a 768-byte table that is not there
    assert_eq!(declared_pixels(gallery_corpus::Format::Gif, &file), 1);
    assert!(post(&mut Shelf::default(), &default(), "f", "", &file).is_err());
    assert!(post(&mut Shelf::default(), &default(), "f", "", &gif(1, 1, 1)).is_ok());
}

#[test]
fn cwe_20_control_characters_in_name_and_caption_are_refused() {
    // A newline in either would forge a second line of the post record.
    let file = gif(1, 1, 1);
    assert_eq!(
        post(&mut Shelf::default(), &default(), "n", "x\nv1\t9", &file),
        Err(IngestError::BadCaption)
    );
    assert_eq!(
        post(&mut Shelf::default(), &default(), "n\0", "", &file),
        Err(IngestError::BadName)
    );
    assert!(post(&mut Shelf::default(), &default(), "n", "x v1 9", &file).is_ok());
}

#[test]
fn cwe_400_an_oversized_upload_is_refused_before_it_is_hashed_or_decoded() {
    let codec = Fixed::new(|| Err(Refusal::new("reached")));
    let limits = GalleryLimits {
        max_input_bytes: 10,
        ..default()
    };
    let mut shelf = Shelf::default();
    let upload = Upload {
        name: "",
        caption: "",
        bytes: &gif(1, 1, 1),
    };
    let result = ingest(&mut shelf, &At(0), &[&codec], &limits, &upload);
    assert_eq!(result, Err(IngestError::TooLarge));
    assert_eq!((codec.calls.get(), shelf.calls.borrow().len()), (0, 0));
}

#[test]
fn cwe_789_a_header_claiming_gigabytes_never_reaches_the_decoder() {
    // The decoder on main would try to allocate about 50 GB and abort.
    assert_eq!(
        post(&mut Shelf::default(), &default(), "f", "", HUGE_JPEG),
        Err(IngestError::TooManyPixels)
    );
    for codec in [&JPEG as &dyn image_oracle::CodecUnderTest, &GIF] {
        let file = if codec.format() == gallery_corpus::Format::Jpeg {
            HUGE_JPEG.to_vec()
        } else {
            claims(65535, 65535)
        };
        assert_eq!(
            codec.decode(&file).unwrap_err().message(),
            "declared size over the gallery limit"
        );
    }
}

#[test]
fn cwe_834_a_walk_over_empty_segments_ends() {
    // Ten thousand minimal blocks, then an image: the walk advances past each
    // one and reaches the end.
    let mut jpeg = b"\xff\xd8".to_vec();
    jpeg.extend(b"\xff\xe0\0\x02".repeat(10_000));
    jpeg.extend(b"\xff\xc0\0\x0b\x08\0\x05\0\x07\x01\x01\x11\0");
    assert_eq!(declared_pixels(gallery_corpus::Format::Jpeg, &jpeg), 35);
    let mut gif_file = b"GIF89a\x01\0\x01\0\0\0\0".to_vec();
    gif_file.extend(b"\x21\x01\0".repeat(10_000));
    gif_file.extend(b"\x2c\0\0\0\0\x07\0\x05\0\0");
    assert_eq!(declared_pixels(gallery_corpus::Format::Gif, &gif_file), 35);
}

#[test]
fn cwe_674_nothing_recurses_over_many_segments() {
    let mut jpeg = b"\xff\xd8".to_vec();
    jpeg.extend(b"\xff\xfe\0\x02".repeat(100_000));
    let worker = std::thread::Builder::new()
        .stack_size(64 * 1024)
        .spawn(move || declared_pixels(gallery_corpus::Format::Jpeg, &jpeg))
        .unwrap();
    assert_eq!(worker.join().unwrap(), 0);
}

#[test]
fn cwe_22_a_traversing_upload_name_is_only_data() {
    let mut shelf = Shelf::default();
    post(&mut shelf, &default(), "../../x", "", &gif(1, 1, 1)).unwrap();
    for key in shelf.items.borrow().keys() {
        let digest = key.split('.').next().unwrap();
        assert!(digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit()));
    }
}

#[test]
fn cwe_23_relative_traversal_is_refused_by_the_directory_store() {
    let dir = scratch("cwe23");
    let root = dir.join("root");
    std::fs::create_dir_all(root.join("sub")).unwrap();
    std::fs::write(dir.join("secret"), b"s").unwrap();
    std::fs::write(root.join("inside"), b"i").unwrap();
    // The twin: the store's read without its name check and containment.
    assert_eq!(
        read_regular_with(&root.join("../secret"), 9, &open_for_read),
        Ok(b"s".to_vec())
    );
    let mut store = DirStore::new(&root);
    // "sub/../inside" stays inside, so only the name check can refuse it.
    for name in ["../secret", "sub/../inside"] {
        assert_eq!(
            ByteStore::read(&store, name, 9),
            Err(StoreError::BadName),
            "{name}"
        );
    }
    assert_eq!(store.write("../secret", b"x"), Err(StoreError::BadName));
    assert_eq!(std::fs::read(dir.join("secret")).unwrap(), b"s");
}

#[cfg(unix)]
mod links {
    use super::*;
    use std::os::unix::fs::symlink;
    use toy_gallery::host::create_exclusive;

    #[test]
    fn cwe_59_links_out_of_the_gallery_are_not_followed() {
        let dir = scratch("cwe59");
        let root = dir.join("root");
        std::fs::create_dir_all(dir.join("outside")).unwrap();
        std::fs::create_dir(&root).unwrap();
        std::fs::write(dir.join("outside/secret"), b"s").unwrap();
        symlink(dir.join("outside/secret"), root.join("leaf")).unwrap();
        symlink(dir.join("outside"), root.join("sub")).unwrap();
        symlink(dir.join("outside/secret"), root.join("item.tmp")).unwrap();
        // The twin: the store's read without its containment check follows
        // the linked subdirectory out.
        assert_eq!(
            read_regular_with(&root.join("sub/secret"), 9, &open_for_read),
            Ok(b"s".to_vec())
        );
        let mut store = DirStore::new(&root);
        assert_eq!(ByteStore::read(&store, "leaf", 9), Err(StoreError::BadName));
        assert_eq!(
            ByteStore::read(&store, "sub/secret", 9),
            Err(StoreError::BadName)
        );
        store.write("item", b"new").unwrap();
        store.write("leaf", b"new").unwrap();
        assert_eq!(std::fs::read(dir.join("outside/secret")).unwrap(), b"s");
    }

    #[test]
    fn cwe_367_a_file_planted_before_the_create_is_not_written_through() {
        // The store removes a leftover temporary file and then creates it. A
        // file or link planted between the two must make the create fail.
        let dir = scratch("cwe367");
        std::fs::write(dir.join("victim"), b"v").unwrap();
        symlink(dir.join("victim"), dir.join("linked")).unwrap();
        std::fs::write(dir.join("planted"), b"v").unwrap();
        for name in ["linked", "planted"] {
            let error = create_exclusive(&dir.join(name), b"new").unwrap_err();
            assert_eq!(error.kind(), std::io::ErrorKind::AlreadyExists, "{name}");
        }
        assert_eq!(std::fs::read(dir.join("victim")).unwrap(), b"v");
        assert_eq!(std::fs::read(dir.join("planted")).unwrap(), b"v");
        // And the store itself replaces a link at the temporary name.
        symlink(dir.join("victim"), dir.join("a.tmp")).unwrap();
        DirStore::new(&dir).write("a", b"new").unwrap();
        assert_eq!(std::fs::read(dir.join("victim")).unwrap(), b"v");
        assert_eq!(std::fs::read(dir.join("a")).unwrap(), b"new");
        // The twin: the same create without "must be new" writes through the
        // planted link into the file it points at.
        let twin = |path: &std::path::Path, bytes: &[u8]| {
            let mut options = std::fs::OpenOptions::new();
            let mut file = options.write(true).create(true).open(path)?;
            std::io::Write::write_all(&mut file, bytes)
        };
        twin(&dir.join("linked"), b"new").unwrap();
        assert_eq!(std::fs::read(dir.join("victim")).unwrap(), b"new");
    }

    #[test]
    fn cwe_367_a_file_swapped_between_the_check_and_the_open_is_refused() {
        let dir = scratch("cwe367swap");
        std::fs::write(dir.join("checked"), b"ok").unwrap();
        std::fs::write(dir.join("other"), b"secret").unwrap();
        // The opener stands for an attacker who swaps the file after the check.
        let swapped = |_: &std::path::Path| std::fs::File::open(dir.join("other"));
        assert_eq!(
            read_regular_with(&dir.join("checked"), 9, &swapped),
            Err(StoreError::BadName)
        );
    }
}

/// Writes an executable shell script.
#[cfg(unix)]
fn script(dir: &std::path::Path, name: &str, body: &str) -> String {
    let path = dir.join(name);
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path.to_string_lossy().into_owned()
}

/// `path` rewritten relative to this process's working directory: up from
/// where we are to the shared ancestor, then down. (Component by component, so
/// that a Windows drive letter stays out of the middle of the result.)
fn relative_to_here(path: &str) -> String {
    let here = std::env::current_dir().unwrap();
    let there = std::path::Path::new(path);
    let shared = here
        .components()
        .zip(there.components())
        .take_while(|(a, b)| a == b)
        .count();
    let up = here.components().skip(shared).map(|_| "..".as_ref());
    let down = there.components().skip(shared).map(|c| c.as_os_str());
    let relative: std::path::PathBuf = up.chain(down).collect();
    relative.to_string_lossy().into_owned()
}

/// Copies our own binary to `dir/name`: a real program on every platform,
/// which answers a decoder's arguments with its usage text.
fn program(dir: &std::path::Path, name: &str) -> String {
    let path = dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    std::fs::copy(env!("CARGO_BIN_EXE_toy-gallery"), &path).unwrap();
    path.to_string_lossy().into_owned()
}

fn runner_for(djpeg: &str) -> SystemRunner {
    SystemRunner::new(ToolPaths {
        djpeg: Some(djpeg.to_string()),
        giftext: None,
        giftopnm: None,
        pngtopam: None,
    })
}

/// Runs a script just written. Another test's child can hold it open for a
/// moment after we close it ("text file busy"), so a failed start is retried.
fn run_script(runner: &SystemRunner) -> Result<ProcessOutput, RunError> {
    run_retrying(runner, &request())
}

fn run_retrying(
    runner: &SystemRunner,
    request: &ProcessRequest<'_>,
) -> Result<ProcessOutput, RunError> {
    for _ in 0..100 {
        match runner.run(request) {
            Err(RunError::Spawn) => std::thread::sleep(std::time::Duration::from_millis(10)),
            other => return other,
        }
    }
    runner.run(request)
}

fn request() -> ProcessRequest<'static> {
    ProcessRequest {
        tool: Tool::Djpeg,
        args: Tool::Djpeg.args(),
        stdin: b"",
        max_stdout: 1 << 14,
        deadline_ms: 30_000,
    }
}

#[test]
fn cwe_426_a_tool_named_by_a_relative_path_is_not_run() {
    // Plant a real program where the relative name would find it.
    let dir = scratch("cwe426");
    let planted = program(&dir, "djpeg");
    let relative = relative_to_here(&planted);
    assert!(std::path::Path::new(&relative).is_file(), "{relative}");
    assert_eq!(
        runner_for(&relative).run(&request()),
        Err(RunError::Spawn),
        "{relative}"
    );
    // The same file, named absolutely, does run.
    let output = run_script(&runner_for(&planted)).unwrap();
    assert!(output.stdout.starts_with(b"usage:"));
    // Bare names too, where a script can serve as bait.
    #[cfg(unix)]
    a_bare_name_is_not_looked_up(&dir);
}

/// Unix only, in two parts.
///
/// With the environment cleared, a bare name is still looked up in the C
/// library's default path (`/bin:/usr/bin`), so `true`, which every unix has
/// there, is the attack that only the absolute-path check stops.
///
/// Then, on a search path the test controls, the child finds "djpeg" bait on
/// `PATH` and in its working directory, and runs neither. That one needs both
/// the check and the cleared environment to go before it fires. The bait is a
/// shell script, which Windows would not start whatever the runner did.
#[cfg(unix)]
fn a_bare_name_is_not_looked_up(dir: &std::path::Path) {
    assert!(std::path::Path::new("/bin/true").is_file());
    assert_eq!(runner_for("true").run(&request()), Err(RunError::Spawn));
    let marker = dir.join("marker");
    let bait = script(dir, "bait-djpeg", &format!(": > {}", marker.display()));
    assert!(std::path::Path::new(&bait).is_file());
    let status = std::process::Command::new(env!("CARGO_BIN_EXE_toy-gallery"))
        .args(["check", "--corpus"])
        .arg(corpus_dir())
        .args(["--djpeg", "bait-djpeg", "--prefix-step", "1000000"])
        .env("PATH", dir)
        .current_dir(dir)
        .output()
        .unwrap();
    assert_eq!(status.status.code(), Some(1));
    assert!(!marker.exists());
}

/// A "decoder" that prints its environment: the program to run, the arguments
/// to give it, and what that program creates for itself.
struct Printer {
    program: String,
    args: &'static [&'static str],
    /// Whether a printed line (`NAME=value`) is the program's own work.
    own: fn(&str) -> bool,
    /// The start of a line the program always prints, so that no output at all
    /// cannot pass for an empty environment.
    always: &'static str,
}

/// A shell script running `env`. The shell sets these three names itself, and
/// unix names are case sensitive: `pwd=` would be somebody else's.
#[cfg(unix)]
fn environment_printer(dir: &std::path::Path) -> Printer {
    Printer {
        program: script(dir, "env", "exec /usr/bin/env"),
        args: Tool::Djpeg.args(),
        own: |line| {
            let name = line.split('=').next().unwrap_or_default();
            ["PWD", "SHLVL", "_"].contains(&name)
        },
        always: "PWD=",
    }
}

/// `cmd.exe /D /C set`, found through our own `SystemRoot` and named
/// absolutely; `/D` keeps a registry `AutoRun` command out of it. Given an
/// empty environment, `cmd` sets three variables itself, and their values are
/// checked. Only `PATHEXT`'s value tells an inherited one apart (a machine sets
/// a longer list); an inherited `PROMPT` or `COMSPEC` looks like `cmd`'s own.
/// Inheriting the whole environment is still caught, through `PATH` and `TEMP`.
#[cfg(not(unix))]
fn environment_printer(_: &std::path::Path) -> Printer {
    let root = std::env::var_os("SystemRoot").unwrap();
    let cmd = std::path::Path::new(&root).join("System32").join("cmd.exe");
    Printer {
        program: cmd.to_string_lossy().into_owned(),
        args: &["/D", "/C", "set"],
        own: |line| {
            let (name, value) = line.split_once('=').unwrap_or_default();
            match name.to_ascii_uppercase().as_str() {
                "COMSPEC" => value.to_ascii_lowercase().ends_with("\\cmd.exe"),
                "PATHEXT" => value == ".COM;.EXE;.BAT;.CMD;.VBS;.JS;.WS;.MSC",
                "PROMPT" => value == "$P$G",
                _ => false,
            }
        },
        always: "PROMPT=$P$G",
    }
}

#[test]
fn cwe_426_a_tool_inherits_none_of_our_environment() {
    // A planted LD_PRELOAD, PATH or configuration variable must not reach a
    // decoder. These two, at least, are set here (Cargo sets the second for
    // every test run) and the child must not see them.
    for sentinel in ["PATH", "CARGO_MANIFEST_DIR"] {
        assert!(std::env::var_os(sentinel).is_some(), "{sentinel}");
    }
    let printer = environment_printer(&scratch("cwe426env"));
    let asked = ProcessRequest {
        args: printer.args,
        ..request()
    };
    let output = run_retrying(&runner_for(&printer.program), &asked).unwrap();
    // It ran to the end, so an empty list below means an empty environment.
    assert_eq!(output.status, Some(0));
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(
        text.lines().any(|line| line.starts_with(printer.always)),
        "{text:?}"
    );
    let inherited: Vec<&str> = text.lines().filter(|line| !(printer.own)(line)).collect();
    assert!(inherited.is_empty(), "{inherited:?}");
}

#[test]
fn cwe_78_shell_syntax_in_a_tool_path_is_not_interpreted() {
    let dir = scratch("cwe78");
    let marker = dir.join("marker");
    let real = program(&dir, "real");
    let command = format!("{real}; touch {}", marker.display());
    assert_eq!(runner_for(&command).run(&request()), Err(RunError::Spawn));
    assert!(!marker.exists());
    // A program whose name really holds that syntax runs as that one file.
    let literal = program(&dir, "tool; touch injected");
    let output = run_script(&runner_for(&literal)).unwrap();
    assert!(output.stdout.starts_with(b"usage:"));
    // The runner sets no working directory for a decoder, so a shell that split
    // that name would have run `touch injected` in ours.
    assert!(!std::path::Path::new("injected").exists());
    assert!(!dir.join("injected").exists());
}

#[test]
fn cwe_88_a_value_that_looks_like_a_flag_is_not_one() {
    let mut host = FakeHost::default();
    host.files.insert("--gallery".into(), gif(1, 1, 1));
    let args: Vec<String> = [
        "ingest",
        "--gallery",
        "g",
        "--caption",
        "--corpus",
        "--",
        "--gallery",
    ]
    .map(String::from)
    .to_vec();
    let mut out = Vec::new();
    assert_eq!(run(&args, &host, &mut out), 0);
    let items = host.shelf.items.borrow();
    let record = items.iter().find(|(k, _)| k.ends_with(".post")).unwrap().1;
    assert!(record.ends_with(b"\t--gallery\t--corpus\n"));
}

#[test]
fn cwe_209_errors_do_not_quote_names_captions_or_content() {
    let error = post(
        &mut Shelf::default(),
        &default(),
        "SECRET-NAME\n",
        "SECRET-CAPTION",
        b"SECRET",
    )
    .unwrap_err();
    assert!(!format!("{error} {error:?}").contains("SECRET"));
}

#[test]
fn cwe_770_posts_and_pixels_are_capped() {
    let limits = GalleryLimits {
        max_posts: 2,
        ..default()
    };
    let mut shelf = Shelf::default();
    for level in 0..2 {
        post(&mut shelf, &limits, "f", "", &gif(1, 1, level)).unwrap();
    }
    assert_eq!(
        post(&mut shelf, &limits, "f", "", &gif(1, 1, 2)),
        Err(IngestError::Full)
    );
    // The store itself is listed with a cap.
    let mut flood = Shelf::default();
    for i in 0..17 {
        flood.write(&format!("junk{i}"), b"").unwrap();
    }
    assert_eq!(
        post(&mut flood, &limits, "f", "", &gif(1, 1, 9)),
        Err(IngestError::Store(StoreError::TooLarge { limit: 16 }))
    );
    let limits = GalleryLimits {
        max_total_pixels: 4,
        ..default()
    };
    let mut shelf = Shelf::default();
    post(&mut shelf, &limits, "f", "", &gif(2, 2, 1)).unwrap();
    assert_eq!(
        post(&mut shelf, &limits, "f", "", &gif(1, 1, 2)),
        Err(IngestError::Full)
    );
    // The declared size is enough to say so: nothing is decoded.
    let small = Fixed::new(|| Err(Refusal::new("reached")));
    let upload = Upload {
        name: "",
        caption: "",
        bytes: &gif(1, 1, 3),
    };
    let result = ingest(&mut shelf, &At(0), &[&small], &limits, &upload);
    assert_eq!((result, small.calls.get()), (Err(IngestError::Full), 0));
    // And a decoder returning more than the header declared is still counted.
    let liar = Fixed::new(|| {
        Ok(Decoded {
            image: picture(5, 5),
            damaged: false,
        })
    });
    let mut shelf = Shelf::default();
    let result = ingest(&mut shelf, &At(0), &[&liar], &limits, &upload);
    assert_eq!(result, Err(IngestError::Full));
    assert!(shelf.items.borrow().is_empty());
}

#[test]
fn cwe_436_the_content_decides_the_format_not_the_name() {
    let posted = post(
        &mut Shelf::default(),
        &default(),
        "photo.jpg",
        "",
        &gif(3, 2, 1),
    )
    .unwrap();
    assert_eq!((posted.width, posted.height), (3, 2));
}

#[test]
fn cwe_252_a_damaged_decode_is_never_posted() {
    let damaged = Fixed::new(|| {
        Ok(Decoded {
            image: picture(1, 1),
            damaged: true,
        })
    });
    let upload = Upload {
        name: "",
        caption: "",
        bytes: &gif(1, 1, 1),
    };
    let mut shelf = Shelf::default();
    let result = ingest(&mut shelf, &At(0), &[&damaged], &default(), &upload);
    assert_eq!(result, Err(IngestError::Damaged));
    assert!(shelf.items.borrow().is_empty());
    let sound = Fixed::new(|| {
        Ok(Decoded {
            image: picture(1, 1),
            damaged: false,
        })
    });
    assert!(ingest(&mut shelf, &At(0), &[&sound], &default(), &upload).is_ok());
}

#[test]
fn cwe_409_a_small_file_declaring_a_huge_picture_is_never_expanded() {
    let file = claims(4096, 4096);
    assert!(file.len() < 1024);
    let limits = GalleryLimits {
        max_pixels: 4096 * 4096 - 1,
        ..default()
    };
    assert_eq!(
        post(&mut Shelf::default(), &limits, "f", "", &file),
        Err(IngestError::TooManyPixels)
    );
}

#[test]
fn cwe_130_a_block_length_past_the_end_is_refused() {
    // An extension that promises 255 bytes and ends at once.
    let mut file = b"GIF89a\x03\0\x02\0\0\0\0\x21\xfe\xff".to_vec();
    assert_eq!(declared_pixels(gallery_corpus::Format::Gif, &file), 6);
    file.extend(b"ab");
    assert_eq!(declared_pixels(gallery_corpus::Format::Gif, &file), 6);
    assert!(matches!(
        post(&mut Shelf::default(), &default(), "f", "", &file),
        Err(IngestError::Refused(_))
    ));
    assert!(post(&mut Shelf::default(), &default(), "f", "", &gif(3, 2, 1)).is_ok());
}

#[test]
fn cwe_1287_a_near_miss_signature_is_not_a_known_type() {
    let good = gif(2, 2, 1);
    assert!(post(&mut Shelf::default(), &default(), "f", "", &good).is_ok());
    for (at, byte) in [(4, b'8'), (3, b'0'), (5, b'b')] {
        let mut file = good.clone();
        file[at] = byte;
        assert_eq!(
            post(&mut Shelf::default(), &default(), "f", "", &file),
            Err(IngestError::UnknownFormat)
        );
    }
}

#[test]
fn cwe_250_no_program_is_asked_for_unless_the_user_names_one() {
    // A corpus that loads, so the run gets as far as choosing a reference.
    let mut host = FakeHost::default();
    host.corpus.insert("manifest.tsv", Vec::new());
    let args: Vec<String> = ["check", "--corpus", "c"].map(String::from).to_vec();
    let mut out = Vec::new();
    assert_eq!(run(&args, &host, &mut out), 1, "{out:?}");
    assert!(host.tools.borrow().is_empty());
    assert!(host.shelf.calls.borrow().is_empty(), "check writes nothing");
}

/// The size guard must find `IHDR` even when it is not the first chunk: the
/// decoder takes it wherever it is.
#[test]
fn cwe_789_a_png_size_behind_a_leading_chunk_is_still_guarded() {
    let chunk = |name: &[u8], data: &[u8]| {
        let length = u32::try_from(data.len()).unwrap().to_be_bytes();
        let crc = zip::crc32(&[name, data].concat(), 0).to_be_bytes();
        [&length[..], name, data, &crc].concat()
    };
    let header = [&[0, 1, 0, 0, 0, 1, 0, 0][..], &[8, 6, 0, 0, 0]].concat();
    let text = chunk(b"tEXt", b"a\0b");
    let file = [
        b"\x89PNG\r\n\x1a\n".to_vec(),
        text,
        chunk(b"IHDR", &header),
        chunk(b"IEND", b""),
    ]
    .concat();
    assert_eq!(declared_pixels(Format::Png, &file), 1 << 32);
    let codec = Png {
        max_pixels: 1 << 24,
    };
    assert_eq!(
        codec.decode(&file).unwrap_err().message(),
        "declared size over the gallery limit"
    );
    // Every prefix, and a chunk length past the end, return.
    for end in 0..file.len() {
        let _ = declared_pixels(Format::Png, &file[..end]);
    }
    let mut huge = file.clone();
    huge[8..12].copy_from_slice(&u32::MAX.to_be_bytes());
    assert_eq!(declared_pixels(Format::Png, &huge), 0);
}

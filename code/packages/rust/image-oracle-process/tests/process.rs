//! The oracle over a fake runner: requests, statuses, outputs, faults, lies
//! and BR10 exploit tests. No program is ever started.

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

use std::cell::RefCell;

use gallery_corpus::{Case, Format};
use image_oracle::{pnm::PnmError, Reference, ReferenceDecoder, ReferenceError};
use image_oracle_process::{
    OracleReference, ProcessOutput, ProcessRequest, ProcessRunner, RunError, Tool, ToolLimits,
};

/// A request as the fake saw it.
#[derive(Clone, Debug, PartialEq)]
struct Seen {
    tool: Tool,
    args: Vec<String>,
    stdin: Vec<u8>,
    max_stdout: usize,
    deadline_ms: u64,
}

type Script = Box<dyn Fn(usize) -> Result<ProcessOutput, RunError>>;

type Control = Box<dyn Fn(Tool) -> Result<ProcessOutput, RunError>>;

/// A runner that follows `script` for the file under test and `control` for
/// the known-good file the oracle tries before believing "damaged".
struct Fake {
    seen: RefCell<Vec<Seen>>,
    script: Script,
    control: Control,
}

/// What a working tool says about the control file.
fn healthy(tool: Tool) -> Result<ProcessOutput, RunError> {
    match tool {
        Tool::Djpeg | Tool::GifImage => exit(0, b"P5 1 1 255 \x80"),
        Tool::GifText => exit(0, &text((1, 1), (0, 0))),
        Tool::GifAlpha => exit(0, OPAQUE),
        Tool::PngImage => exit(
            0,
            b"P7\nWIDTH 1\nHEIGHT 1\nDEPTH 2\nMAXVAL 255\nTUPLTYPE GRAYSCALE_ALPHA\nENDHDR\n\x80\xff",
        ),
    }
}

fn is_control(input: &[u8]) -> bool {
    input.starts_with(b"\xff\xd8") || input.starts_with(b"GIF89a") || input.starts_with(b"\x89PNG")
}

impl Fake {
    fn new(script: impl Fn(usize) -> Result<ProcessOutput, RunError> + 'static) -> Self {
        Self {
            seen: RefCell::new(Vec::new()),
            script: Box::new(script),
            control: Box::new(healthy),
        }
    }
}

impl ProcessRunner for Fake {
    fn run(&self, r: &ProcessRequest<'_>) -> Result<ProcessOutput, RunError> {
        let call = self
            .seen
            .borrow()
            .iter()
            .filter(|s| !is_control(&s.stdin))
            .count();
        self.seen.borrow_mut().push(Seen {
            tool: r.tool,
            args: r.args.iter().map(ToString::to_string).collect(),
            stdin: r.stdin.to_vec(),
            max_stdout: r.max_stdout,
            deadline_ms: r.deadline_ms,
        });
        if is_control(r.stdin) {
            return (self.control)(r.tool);
        }
        (self.script)(call)
    }
}

fn case(format: Format, width: u32, height: u32) -> Case {
    Case {
        id: "-outfile".to_string(),
        format,
        input: "$(rm -rf x)".to_string(),
        input_sha256: String::new(),
        reference: "r".to_string(),
        reference_sha256: String::new(),
        width,
        height,
        supported: true,
        twin: None,
        validity: gallery_corpus::Validity::Known,
    }
}

fn exit(status: i32, stdout: &[u8]) -> Result<ProcessOutput, RunError> {
    Ok(ProcessOutput {
        status: Some(status),
        stdout: stdout.to_vec(),
        stderr: Vec::new(),
    })
}

/// A run that exits 0 but says something on standard error.
fn warned(stdout: &[u8]) -> Result<ProcessOutput, RunError> {
    Ok(ProcessOutput {
        status: Some(0),
        stdout: stdout.to_vec(),
        stderr: b"Premature end of JPEG file\n".to_vec(),
    })
}

fn ask(
    format: Format,
    width: u32,
    height: u32,
    limits: ToolLimits,
    answer: Result<ProcessOutput, RunError>,
) -> (Result<Reference, ReferenceError>, Vec<Seen>) {
    let oracle = OracleReference::new(Fake::new(move |_| answer.clone()), limits);
    let result = oracle.reference(&case(format, width, height), b"INPUT");
    let seen = oracle.runner().seen.borrow().clone();
    (result, seen)
}

fn jpeg(answer: Result<ProcessOutput, RunError>) -> Result<Reference, ReferenceError> {
    ask(Format::Jpeg, 1, 1, ToolLimits::default(), answer).0
}

type Answer = Result<ProcessOutput, RunError>;

/// What `giftext` prints for a screen with one image on it.
fn text(screen: (u32, u32), at: (u32, u32)) -> Vec<u8> {
    format!(
        "\nStdin:\n\n\tScreen Size - Width = {}, Height = {}.\n\n\
         Image #1:\n\n\tImage Size - Left = {}, Top = {}, Width = 1, Height = 1.\n",
        screen.0, screen.1, at.0, at.1
    )
    .into_bytes()
}

/// One red-green-blue pixel, and masks saying opaque and transparent.
const OPAQUE: &[u8] = b"P4\n1 1\n\0";
const CLEAR: &[u8] = b"P4\n1 1\n\x80";

/// A runner that answers each GIF tool as told.
fn three(text: Answer, image: Answer, alpha: Answer) -> Fake {
    let answers = [text, image, alpha];
    Fake::new(move |call| answers[call].clone())
}

fn gif_of(
    size: (u32, u32),
    text: Answer,
    image: Answer,
    alpha: Answer,
) -> (Result<Reference, ReferenceError>, Vec<Seen>) {
    let oracle = OracleReference::new(three(text, image, alpha), ToolLimits::default());
    let result = oracle.reference(&case(Format::Gif, size.0, size.1), b"INPUT");
    let seen = oracle.runner().seen.borrow().clone();
    (result, seen)
}

fn gif(text_answer: Answer) -> Result<Reference, ReferenceError> {
    gif_of((1, 1), text_answer, exit(0, PPM), exit(0, OPAQUE)).0
}

fn whole() -> Answer {
    exit(0, &text((1, 1), (0, 0)))
}

const PPM: &[u8] = b"P6\n1 1\n255\n\x01\x02\x03";

fn pixel() -> Result<Reference, ReferenceError> {
    Ok(Reference::Image(pixel_container::PixelContainer {
        width: 1,
        height: 1,
        data: vec![1, 2, 3, 255],
    }))
}

#[test]
fn each_tool_gets_constant_arguments_and_the_image_on_stdin() {
    let (result, seen) = ask(Format::Jpeg, 1, 1, ToolLimits::default(), exit(0, PPM));
    assert_eq!(result, pixel());
    assert_eq!(
        seen,
        [Seen {
            tool: Tool::Djpeg,
            args: vec!["-rgb".into(), "-pnm".into()],
            stdin: b"INPUT".to_vec(),
            max_stdout: 67,
            deadline_ms: 10_000,
        }]
    );
    let (result, seen) = gif_of((1, 1), whole(), exit(0, PPM), exit(0, OPAQUE));
    assert_eq!(result, pixel());
    let calls: Vec<_> = seen.iter().map(|c| (c.tool, c.args.join(" "))).collect();
    assert_eq!(
        calls,
        [
            (Tool::GifText, String::new()),
            (Tool::GifImage, "-image=1".to_string()),
            (Tool::GifAlpha, "-image=1 -alphaout=-".to_string()),
        ]
    );
    assert!(seen.iter().all(|c| c.stdin == b"INPUT"));
}

#[test]
fn the_first_image_is_placed_on_a_transparent_screen() {
    let (result, _) = gif_of(
        (2, 2),
        exit(0, &text((2, 2), (1, 1))),
        exit(0, PPM),
        exit(0, OPAQUE),
    );
    let Ok(Reference::Image(image)) = result else {
        panic!("{result:?}");
    };
    assert_eq!(image.data[..12], [0; 12]);
    assert_eq!(image.data[12..], [1, 2, 3, 255]);
    // A transparent pixel keeps its palette colour and has alpha 0.
    let (result, _) = gif_of((1, 1), whole(), exit(0, PPM), exit(0, CLEAR));
    let Ok(Reference::Image(image)) = result else {
        panic!("{result:?}");
    };
    assert_eq!(image.data, [1, 2, 3, 0]);
}

#[test]
fn an_image_that_does_not_fit_its_screen_is_left_unjudged() {
    for at in [(1, 0), (0, 1), (u32::MAX, 0), (0, u32::MAX)] {
        let (result, _) = gif_of(
            (1, 1),
            exit(0, &text((1, 1), at)),
            exit(0, PPM),
            exit(0, OPAQUE),
        );
        assert_eq!(result, Err(ReferenceError::Size), "{at:?}");
    }
    // A mask of another size than its picture.
    let mask = b"P4\n2 1\n\0";
    let (result, _) = gif_of((1, 1), whole(), exit(0, PPM), exit(0, mask));
    assert_eq!(result, Err(ReferenceError::Size));
    // A screen that is not the case's size.
    assert_eq!(
        gif(exit(0, &text((2, 1), (0, 0)))),
        Err(ReferenceError::Size)
    );
    for bad in [
        &b""[..],
        b"Screen Size - Width = 1, Height = 1.",
        b"Screen Size - Width = x",
    ] {
        assert_eq!(gif(exit(0, bad)), Err(ReferenceError::Unavailable));
    }
}

#[test]
fn statuses_mean_what_the_table_says() {
    assert_eq!(jpeg(exit(1, b"")), Ok(Reference::Damaged));
    // Warnings and a whole picture: the picture is kept.
    assert!(matches!(
        jpeg(exit(2, PPM)),
        Ok(Reference::DamagedImage(image)) if image.data == [1, 2, 3, 255]
    ));
    // A cut-off or wrongly sized one is no picture, and nor is any output of a
    // run that gave up.
    for partial in [
        &PPM[..PPM.len() - 1],
        b"P6\n2 1\n255\n\x01\x02\x03\x04\x05\x06",
        b"",
    ] {
        assert_eq!(jpeg(exit(2, partial)), Ok(Reference::Damaged));
    }
    assert_eq!(jpeg(exit(1, PPM)), Ok(Reference::Damaged));
    // Any of the three GIF programs may call the file damaged.
    assert_eq!(gif(exit(1, b"")), Ok(Reference::Damaged));
    let damaged = || exit(1, b"");
    let (result, seen) = gif_of((1, 1), whole(), damaged(), exit(0, OPAQUE));
    // The control run is the extra call.
    assert_eq!((result, seen.len()), (Ok(Reference::Damaged), 3));
    let (result, seen) = gif_of((1, 1), whole(), exit(0, PPM), damaged());
    assert_eq!((result, seen.len()), (Ok(Reference::Damaged), 4));
    assert_eq!(gif(exit(2, b"")), Err(ReferenceError::Unavailable));
    assert_eq!(jpeg(exit(127, b"")), Err(ReferenceError::Unavailable));
    let signal = Ok(ProcessOutput {
        status: None,
        stdout: PPM.to_vec(),
        stderr: Vec::new(),
    });
    assert_eq!(jpeg(signal), Err(ReferenceError::Unavailable));
}

#[test]
fn output_that_is_not_the_picture_is_an_error() {
    assert_eq!(
        jpeg(exit(0, b"")),
        Err(ReferenceError::Pnm(PnmError::Magic))
    );
    assert_eq!(jpeg(exit(0, b"P5 2 1 255 \0\0")), Err(ReferenceError::Size));
    let (result, _) = gif_of((1, 1), whole(), exit(0, b"P6 1 1 255 \0"), exit(0, OPAQUE));
    assert_eq!(result, Err(ReferenceError::Pnm(PnmError::Length)));
}

#[test]
fn fault_processrunner_every_call_site() {
    for fault in [
        RunError::Spawn,
        RunError::Timeout,
        RunError::OutputTooLarge,
        RunError::Io,
    ] {
        let (result, seen) = ask(Format::Jpeg, 1, 1, ToolLimits::default(), Err(fault));
        assert_eq!(result, Err(ReferenceError::Unavailable));
        assert_eq!(seen.len(), 1, "no retry");
        for at in 0..3 {
            let mut answers = [whole(), exit(0, PPM), exit(0, OPAQUE)];
            answers[at] = Err(fault);
            let [a, b, c] = answers;
            let (result, seen) = gif_of((1, 1), a, b, c);
            assert_eq!(result, Err(ReferenceError::Unavailable), "{at}");
            assert_eq!(seen.len(), at + 1, "no work after a failure");
        }
    }
    // Lie: more output than the cap.
    assert_eq!(jpeg(exit(0, &[0; 68])), Err(ReferenceError::Unavailable));
    let flood = vec![0; (1 << 20) + 1];
    assert_eq!(gif(exit(0, &flood)), Err(ReferenceError::Unavailable));
}

#[test]
fn fault_processrunner_seeded_schedules() {
    for seed in 0..32u64 {
        let script = move |call: usize| match (seed.wrapping_mul(31) + call as u64 * 7) % 4 {
            0 => Err(RunError::Timeout),
            1 => exit(1, b""),
            2 => exit(0, &PPM[..PPM.len() - (seed % 3) as usize - 1]),
            _ => exit(0, PPM),
        };
        let oracle = OracleReference::new(Fake::new(script), ToolLimits::default());
        for call in 0..8 {
            let result = oracle.reference(&case(Format::Jpeg, 1, 1), b"x");
            let expected_image = (seed.wrapping_mul(31) + call * 7) % 4 == 3;
            assert_eq!(result == pixel(), expected_image, "seed {seed} call {call}");
        }
    }
}

#[test]
fn a_boxed_runner_is_a_runner() {
    let runner: Box<dyn ProcessRunner> = Box::new(Fake::new(|_| exit(0, PPM)));
    let oracle = OracleReference::new(runner, ToolLimits::default());
    assert_eq!(oracle.reference(&case(Format::Jpeg, 1, 1), b""), pixel());
}

#[test]
fn cwe_78_a_hostile_case_name_never_becomes_a_command() {
    let (_, seen) = ask(Format::Jpeg, 1, 1, ToolLimits::default(), exit(1, b""));
    let argv = seen[0].args.join(" ");
    assert!(!argv.contains("rm -rf") && !argv.contains("-outfile"));
}

#[test]
fn cwe_88_the_argument_list_is_a_constant_of_the_tool() {
    // The case is named like an option and its input like a command. What
    // each program is given is still exactly the tool's own list.
    let (_, seen) = gif_of((1, 1), whole(), exit(0, PPM), exit(0, OPAQUE));
    let (_, jpeg) = ask(Format::Jpeg, 1, 1, ToolLimits::default(), exit(0, PPM));
    assert_eq!(seen.len() + jpeg.len(), 4);
    for call in seen.iter().chain(&jpeg) {
        assert_eq!(call.args, call.tool.args(), "{:?}", call.tool);
    }
    for tool in [Tool::Djpeg, Tool::GifText, Tool::GifImage, Tool::GifAlpha] {
        assert!(tool
            .args()
            .iter()
            .all(|a| a.starts_with('-') && !a.contains(' ')));
    }
}

#[test]
fn cwe_248_every_prefix_of_the_output_returns() {
    for end in 0..PPM.len() {
        assert!(jpeg(exit(0, &PPM[..end])).is_err(), "{end}");
    }
}

#[test]
fn cwe_190_the_largest_case_does_not_overflow_the_cap() {
    let limits = ToolLimits {
        max_pixels: u64::MAX,
        ..ToolLimits::default()
    };
    // The twin: the output cap computed with wrapping arithmetic is smaller
    // than the number of pixels it is meant to hold.
    let pixels = u64::from(u32::MAX) * u64::from(u32::MAX);
    let twin = pixels.wrapping_mul(3).wrapping_add(64);
    assert!(twin < pixels);
    let (result, seen) = ask(Format::Jpeg, u32::MAX, u32::MAX, limits, exit(0, PPM));
    assert_eq!(seen[0].max_stdout, usize::MAX);
    assert_eq!(result, Err(ReferenceError::Size));
}

#[test]
fn cwe_197_a_size_over_u32_in_the_output_is_not_truncated() {
    assert_eq!(
        jpeg(exit(0, b"P6 4294967297 1 255\n\x01\x02\x03")),
        Err(ReferenceError::Pnm(PnmError::Header))
    );
    assert_eq!(jpeg(exit(0, PPM)), pixel());
}

#[test]
fn cwe_1335_a_bitmap_mask_is_read_bit_by_bit_across_bytes() {
    // The alpha mask is one bit a pixel, so reading it shifts within each
    // byte. Nine pixels cross into a second byte; the first and last are
    // clear.
    let ppm = [b"P6 9 1 255\n".as_slice(), &[1; 27]].concat();
    let mask = b"P4\n9 1\n\x80\x80";
    let (result, _) = gif_of(
        (9, 1),
        exit(0, &text((9, 1), (0, 0))),
        exit(0, &ppm),
        exit(0, mask),
    );
    let Ok(Reference::Image(image)) = result else {
        panic!("{result:?}");
    };
    let alpha: Vec<u8> = image.data.as_chunks::<4>().0.iter().map(|p| p[3]).collect();
    assert_eq!(alpha, [0, 255, 255, 255, 255, 255, 255, 255, 0]);
}

#[test]
fn cwe_369_a_zero_sized_screen_or_image_is_refused_not_divided_by() {
    for image in [&b"P6 0 0 255 "[..], b"P6 0 1 255 "] {
        let (result, _) = gif_of((1, 1), whole(), exit(0, image), exit(0, OPAQUE));
        assert_eq!(result, Err(ReferenceError::Pnm(PnmError::Size)));
    }
    let (result, _) = gif_of(
        (0, 0),
        exit(0, &text((0, 0), (0, 0))),
        exit(0, PPM),
        exit(0, OPAQUE),
    );
    assert!(result.is_err());
}

#[test]
fn cwe_129_a_position_far_outside_the_screen_indexes_nothing() {
    let far = exit(0, &text((1, 1), (u32::MAX, u32::MAX)));
    let (result, _) = gif_of((1, 1), far, exit(0, PPM), exit(0, OPAQUE));
    assert_eq!(result, Err(ReferenceError::Size));
    // One past the right edge still lands inside the buffer, in the next row.
    // It is refused rather than drawn there.
    let beside = exit(0, &text((2, 2), (2, 0)));
    let (result, _) = gif_of((2, 2), beside, exit(0, PPM), exit(0, OPAQUE));
    assert_eq!(result, Err(ReferenceError::Size));
    let inside = exit(0, &text((2, 2), (1, 0)));
    let (result, _) = gif_of((2, 2), inside, exit(0, PPM), exit(0, OPAQUE));
    assert!(result.is_ok(), "{result:?}");
}

#[test]
fn cwe_20_zero_limits_refuse_everything_before_running() {
    let none = |max_input_bytes, max_pixels| ToolLimits {
        max_input_bytes,
        max_pixels,
        deadline_ms: 0,
    };
    // Each zero limit on its own is enough.
    for limits in [none(0, 1), none(usize::MAX, 0)] {
        let (result, seen) = ask(Format::Jpeg, 1, 1, limits, exit(0, PPM));
        assert_eq!(result, Err(ReferenceError::Size));
        assert!(seen.is_empty());
    }
}

#[test]
fn cwe_400_input_and_output_are_bounded() {
    let at = |max| ToolLimits {
        max_input_bytes: max,
        ..ToolLimits::default()
    };
    // The input is five bytes.
    assert!(ask(Format::Jpeg, 1, 1, at(4), exit(0, PPM)).1.is_empty());
    assert_eq!(ask(Format::Jpeg, 1, 1, at(5), exit(0, PPM)).0, pixel());
    assert_eq!(ask(Format::Jpeg, 1, 1, at(6), exit(0, PPM)).0, pixel());
    // A runner that hands back more than it was allowed is not believed. The
    // cap for one pixel is 67 bytes.
    assert_eq!(jpeg(exit(0, &[b'x'; 68])), Err(ReferenceError::Unavailable));
}

#[test]
fn cwe_789_a_case_over_the_pixel_limit_never_starts_a_program() {
    let limits = ToolLimits {
        max_pixels: 4,
        ..ToolLimits::default()
    };
    assert_eq!(ask(Format::Jpeg, 2, 2, limits, exit(1, b"")).1.len(), 2);
    assert!(ask(Format::Jpeg, 5, 1, limits, exit(1, b"")).1.is_empty());
}

#[test]
fn cwe_834_one_call_per_case_whatever_fails() {
    let (_, seen) = ask(
        Format::Jpeg,
        1,
        1,
        ToolLimits::default(),
        Err(RunError::Timeout),
    );
    assert_eq!(seen.len(), 1);
}

#[test]
fn cwe_674_nothing_recurses_over_a_long_header() {
    // A large case, so the output cap lets the whole header reach the parser.
    let long = [
        b"P6".as_slice(),
        &b" #\n".repeat(100_000),
        b"1 1 255\n\x01\x02\x03",
    ]
    .concat();
    let worker = std::thread::Builder::new()
        .stack_size(64 * 1024)
        .spawn(move || {
            ask(
                Format::Jpeg,
                1000,
                1000,
                ToolLimits::default(),
                exit(0, &long),
            )
            .0
        })
        .unwrap();
    // Parsed to the end: what is left to object to is the picture's size.
    assert_eq!(worker.join().unwrap(), Err(ReferenceError::Size));
}

#[test]
fn cwe_252_a_failed_program_is_never_agreement() {
    assert!(jpeg(Err(RunError::Io)).is_err());
    assert!(jpeg(exit(3, PPM)).is_err());
    assert_eq!(jpeg(exit(0, PPM)), pixel());
}

#[test]
fn cwe_130_output_longer_or_shorter_than_its_header_is_refused() {
    let long = [PPM, b"\0"].concat();
    assert_eq!(
        jpeg(exit(0, &long)),
        Err(ReferenceError::Pnm(PnmError::Length))
    );
    assert_eq!(jpeg(exit(0, PPM)), pixel());
}

#[test]
fn cwe_209_errors_do_not_carry_tool_output() {
    let error = jpeg(exit(0, b"SECRET")).unwrap_err();
    assert!(!format!("{error} {error:?}").contains("SECRET"));
}

#[test]
fn a_tool_that_always_fails_is_unavailable_not_a_verdict() {
    // /bin/false, or djpeg given a flag it does not know: every file is
    // "damaged", the known-good one too.
    for (format, status) in [(Format::Jpeg, 1), (Format::Jpeg, 2), (Format::Gif, 1)] {
        let mut runner = Fake::new(move |_| exit(status, b""));
        runner.control = Box::new(move |_| exit(status, b""));
        let oracle = OracleReference::new(runner, ToolLimits::default());
        assert_eq!(
            oracle.reference(&case(format, 1, 1), b"INPUT"),
            Err(ReferenceError::Unavailable),
            "{format:?} {status}"
        );
        let seen = oracle.runner().seen.borrow();
        assert_eq!(seen.len(), 2, "the file, then the control");
        assert_eq!(seen[0].args, seen[1].args);
    }
}

#[test]
fn every_way_a_control_run_can_fail_is_unavailable() {
    let answers: [fn(Tool) -> Answer; 4] = [
        |_| Err(RunError::Timeout),
        |_| exit(0, b""),
        |_| exit(1, b"P5 1 1 255 \x80"),
        |_| exit(0, &[b' '; 5000]),
    ];
    for answer in answers {
        for format in [Format::Jpeg, Format::Gif] {
            let mut runner = Fake::new(|_| exit(1, b""));
            runner.control = Box::new(answer);
            let oracle = OracleReference::new(runner, ToolLimits::default());
            assert_eq!(
                oracle.reference(&case(format, 1, 1), b"INPUT"),
                Err(ReferenceError::Unavailable)
            );
        }
    }
}

#[test]
fn a_warning_with_a_good_exit_status_is_not_believed() {
    assert_eq!(jpeg(warned(PPM)), Err(ReferenceError::Warned));
    // Any of the three GIF programs.
    let (result, _) = gif_of((1, 1), whole(), warned(PPM), exit(0, OPAQUE));
    assert_eq!(result, Err(ReferenceError::Warned));
    let (result, _) = gif_of((1, 1), whole(), exit(0, PPM), warned(OPAQUE));
    assert_eq!(result, Err(ReferenceError::Warned));
    assert_eq!(
        gif(warned(&text((1, 1), (0, 0)))),
        Err(ReferenceError::Warned)
    );
    // A control run that warns does not vouch for the tool either.
    let mut runner = Fake::new(|_| exit(1, b""));
    runner.control = Box::new(|_| warned(b"P5 1 1 255 \x80"));
    let oracle = OracleReference::new(runner, ToolLimits::default());
    assert_eq!(
        oracle.reference(&case(Format::Jpeg, 1, 1), b"INPUT"),
        Err(ReferenceError::Unavailable)
    );
}

#[test]
fn a_png_is_read_with_its_alpha_from_pngtopam() {
    let pam =
        b"P7\nWIDTH 1\nHEIGHT 1\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n\x01\x02\x03\x04";
    let (result, seen) = ask(Format::Png, 1, 1, ToolLimits::default(), exit(0, pam));
    let expected = pixel_container::PixelContainer {
        width: 1,
        height: 1,
        data: vec![1, 2, 3, 4],
    };
    assert_eq!(result, Ok(Reference::Image(expected)));
    assert_eq!((seen.len(), seen[0].tool), (1, Tool::PngImage));
    assert_eq!(seen[0].args, ["-alphapam"]);
    // Room for eight bytes a pixel and the longer header.
    assert_eq!(seen[0].max_stdout, 136);
    let png = |answer| ask(Format::Png, 1, 1, ToolLimits::default(), answer).0;
    assert_eq!(png(exit(1, b"")), Ok(Reference::Damaged));
    assert_eq!(png(exit(2, pam)), Err(ReferenceError::Unavailable));
    assert_eq!(
        png(exit(0, b"nope")),
        Err(ReferenceError::Pnm(PnmError::Magic))
    );
    assert_eq!(
        png(Err(RunError::Timeout)),
        Err(ReferenceError::Unavailable)
    );
}

/// `giftext` 5.2.2 loses its place after a comment with no data, so it alone is
/// given the file without one. The other tools get the file as it is.
#[test]
fn giftext_empty_comment_is_removed_for_giftext_only() {
    const EMPTY: &[u8] = &[0x21, 0xFE, 0];
    // Screen with a two-colour table.
    let head: &[u8] = b"GIF89a\x01\0\x01\0\x80\0\0\0\0\0\xff\xff\xff";
    // One image whose data holds the same three bytes, which must stay.
    let image: &[u8] = &[
        0x2C, 0, 0, 0, 0, 1, 0, 1, 0, 0x80, 0, 0, 0, 9, 9, 9, 2, 3, 0x21, 0xFE, 0, 0,
    ];
    let full: &[u8] = &[0x21, 0xFE, 1, b'x', 0];
    let other: &[u8] = &[0x21, 0x01, 0];
    let file = |parts: &[&[u8]]| parts.concat();
    let seen_by_each = |input: &[u8]| {
        let oracle = OracleReference::new(
            three(whole(), exit(0, PPM), exit(0, OPAQUE)),
            ToolLimits::default(),
        );
        oracle.reference(&case(Format::Gif, 1, 1), input).unwrap();
        let seen = oracle.runner().seen.borrow();
        assert_eq!(seen[1].stdin, input);
        assert_eq!(seen[2].stdin, input);
        seen[0].stdin.clone()
    };
    let with = file(&[head, EMPTY, full, other, EMPTY, image, EMPTY, b";"]);
    let without = file(&[head, full, other, image, b";"]);
    assert_eq!(seen_by_each(&with), without);
    for same in [&without[..], b"", b"GIF89a", head] {
        assert_eq!(seen_by_each(same), same);
    }
    // Damage is kept: whatever follows the point where the walk stops stays.
    let broken = file(&[head, EMPTY, &[0x99], EMPTY]);
    assert_eq!(seen_by_each(&broken), file(&[head, &[0x99], EMPTY]));
    // Every prefix, and every byte changed, comes back no longer than it was.
    for end in 0..with.len() {
        assert!(seen_by_each(&with[..end]).len() <= end);
        for value in [0, 0x21, 0x2C, 0xFE, 0xFF] {
            let mut changed = with.clone();
            changed[end] = value;
            assert!(seen_by_each(&changed).len() <= changed.len());
        }
    }
}

/// `pngtopam` rescales to the `sBIT` depth and warns, so it alone is given the
/// file without that chunk (CWE-125, CWE-190, CWE-400: hostile lengths).
#[test]
fn png_sbit_is_removed_for_pngtopam_only() {
    let chunk = |name: &[u8], data: &[u8]| {
        let length = u32::try_from(data.len()).unwrap().to_be_bytes();
        let crc = zip::crc32(&[name, data].concat(), 0).to_be_bytes();
        [&length[..], name, data, &crc].concat()
    };
    let signature = b"\x89PNG\r\n\x1a\n".to_vec();
    let sbit = chunk(b"sBIT", &[2, 2, 2]);
    // The same letters as data of another chunk stay.
    let text = chunk(b"tEXt", b"sBIT");
    let end = chunk(b"IEND", b"");
    let seen = |input: &[u8]| {
        let (_, seen) = ask(Format::Png, 1, 1, ToolLimits::default(), exit(0, b""));
        assert_eq!(seen[0].stdin, b"INPUT");
        let oracle = OracleReference::new(Fake::new(|_| exit(0, b"")), ToolLimits::default());
        let _ = oracle.reference(&case(Format::Png, 1, 1), input);
        let stdin = oracle.runner().seen.borrow()[0].stdin.clone();
        stdin
    };
    let with = [&signature[..], &sbit, &text, &sbit, &end].concat();
    let without = [&signature[..], &text, &end].concat();
    assert_eq!(seen(&with), without);
    // A length past the end: the walk stops and keeps the rest.
    let huge = [&signature[..], &sbit, b"\xff\xff\xff\xffsBIT"].concat();
    assert_eq!(
        seen(&huge),
        [&signature[..], b"\xff\xff\xff\xffsBIT"].concat()
    );
    // A wrong CRC, in the CRC or in the data, is damage: the chunk stays.
    for at in [sbit.len() - 1, 8] {
        let mut broken = sbit.clone();
        broken[at] ^= 1;
        let damaged = [&signature[..], &broken, &end].concat();
        assert_eq!(seen(&damaged), damaged, "{at}");
    }
    for same in [&without[..], b"", b"\x89PNG", &signature] {
        assert_eq!(seen(same), same);
    }
    for end in 0..with.len() {
        assert!(seen(&with[..end]).len() <= end);
        for value in [0, 0x73, 0xFF] {
            let mut changed = with.clone();
            changed[end] = value;
            assert!(seen(&changed).len() <= changed.len());
        }
    }
}

/// One libpng warning about colour metadata is excused, for `pngtopam` only and
/// only as the whole of standard error.
#[test]
fn only_the_exact_srgb_profile_warning_from_pngtopam_is_excused() {
    const LINE: &str = "libpng warning: iCCP: known incorrect sRGB profile";
    let pam =
        b"P7\nWIDTH 1\nHEIGHT 1\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n\x01\x02\x03\x04";
    let said = |stdout: &[u8], stderr: &str| {
        Ok(ProcessOutput {
            status: Some(0),
            stdout: stdout.to_vec(),
            stderr: stderr.as_bytes().to_vec(),
        })
    };
    let png = |stderr: &str| {
        let answer = said(pam, stderr);
        ask(Format::Png, 1, 1, ToolLimits::default(), answer).0
    };
    assert!(matches!(png(&format!("{LINE}\n")), Ok(Reference::Image(_))));
    for other in [
        LINE.to_string(),
        format!("x{LINE}\n"),
        format!("pngtopam: {LINE}\n"),
        format!(" {LINE}\n"),
        format!("{LINE}.\n"),
        format!("{LINE} \n"),
        format!("{LINE}\r\n"),
        format!("{}\n", LINE.to_uppercase()),
        format!("{}\n", LINE.replace("sRGB", "srgb")),
        format!("{}\n", &LINE[..LINE.len() - 1]),
        "iCCP: known incorrect sRGB profile\n".to_string(),
        format!("{LINE}\n{LINE}\n"),
        format!("{LINE}\nlibpng warning: bKGD: invalid\n"),
        format!("libpng warning: bKGD: invalid\n{LINE}\n"),
        format!("{LINE}\n\n"),
    ] {
        assert_eq!(png(&other), Err(ReferenceError::Warned), "{other:?}");
    }
    // The same line from any other tool is a warning like any other.
    let line = format!("{LINE}\n");
    assert_eq!(jpeg(said(PPM, &line)), Err(ReferenceError::Warned));
    let (result, _) = gif_of((1, 1), whole(), said(PPM, &line), exit(0, OPAQUE));
    assert_eq!(result, Err(ReferenceError::Warned));
}

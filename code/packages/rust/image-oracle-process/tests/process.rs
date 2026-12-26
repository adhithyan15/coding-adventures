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

struct Fake {
    seen: RefCell<Vec<Seen>>,
    script: Script,
}

impl Fake {
    fn new(script: impl Fn(usize) -> Result<ProcessOutput, RunError> + 'static) -> Self {
        Self {
            seen: RefCell::new(Vec::new()),
            script: Box::new(script),
        }
    }
}

impl ProcessRunner for Fake {
    fn run(&self, r: &ProcessRequest<'_>) -> Result<ProcessOutput, RunError> {
        let call = self.seen.borrow().len();
        self.seen.borrow_mut().push(Seen {
            tool: r.tool,
            args: r.args.iter().map(ToString::to_string).collect(),
            stdin: r.stdin.to_vec(),
            max_stdout: r.max_stdout,
            deadline_ms: r.deadline_ms,
        });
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
    }
}

fn exit(status: i32, stdout: &[u8]) -> Result<ProcessOutput, RunError> {
    Ok(ProcessOutput {
        status: Some(status),
        stdout: stdout.to_vec(),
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
    assert_eq!(jpeg(exit(2, PPM)), Ok(Reference::Damaged));
    // Any of the three GIF programs may call the file damaged.
    assert_eq!(gif(exit(1, b"")), Ok(Reference::Damaged));
    let damaged = || exit(1, b"");
    let (result, seen) = gif_of((1, 1), whole(), damaged(), exit(0, OPAQUE));
    assert_eq!((result, seen.len()), (Ok(Reference::Damaged), 2));
    let (result, seen) = gif_of((1, 1), whole(), exit(0, PPM), damaged());
    assert_eq!((result, seen.len()), (Ok(Reference::Damaged), 3));
    assert_eq!(gif(exit(2, b"")), Err(ReferenceError::Unavailable));
    assert_eq!(jpeg(exit(127, b"")), Err(ReferenceError::Unavailable));
    let signal = Ok(ProcessOutput {
        status: None,
        stdout: PPM.to_vec(),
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
}

#[test]
fn cwe_1335_extreme_sizes_reach_no_shift_out_of_range() {
    let (result, _) = ask(Format::Gif, u32::MAX, 1, ToolLimits::default(), whole());
    assert_eq!(result, Err(ReferenceError::Size));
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
}

#[test]
fn cwe_20_zero_limits_refuse_everything_before_running() {
    let limits = ToolLimits {
        max_input_bytes: 0,
        max_pixels: 0,
        deadline_ms: 0,
    };
    let (result, seen) = ask(Format::Jpeg, 1, 1, limits, exit(0, PPM));
    assert_eq!(result, Err(ReferenceError::Size));
    assert!(seen.is_empty());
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
}

#[test]
fn cwe_789_a_case_over_the_pixel_limit_never_starts_a_program() {
    let limits = ToolLimits {
        max_pixels: 4,
        ..ToolLimits::default()
    };
    assert_eq!(ask(Format::Jpeg, 2, 2, limits, exit(1, b"")).1.len(), 1);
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
    let long = [b"P6".as_slice(), &b" #\n".repeat(100_000)].concat();
    let worker = std::thread::Builder::new()
        .stack_size(64 * 1024)
        .spawn(move || jpeg(exit(0, &long)))
        .unwrap();
    // Over the output cap, so it is refused before parsing.
    assert_eq!(worker.join().unwrap(), Err(ReferenceError::Unavailable));
}

#[test]
fn cwe_252_a_failed_program_is_never_agreement() {
    assert!(jpeg(Err(RunError::Io)).is_err());
    assert!(jpeg(exit(3, PPM)).is_err());
}

#[test]
fn cwe_130_output_longer_or_shorter_than_its_header_is_refused() {
    let long = [PPM, b"\0"].concat();
    assert_eq!(
        jpeg(exit(0, &long)),
        Err(ReferenceError::Pnm(PnmError::Length))
    );
}

#[test]
fn cwe_209_errors_do_not_carry_tool_output() {
    let error = jpeg(exit(0, b"SECRET")).unwrap_err();
    assert!(!format!("{error} {error:?}").contains("SECRET"));
}

//! Peak heap per input byte on pages built to make the parser spend memory
//! out of proportion to their size: a diagnostic per byte (CWE-400, issue
//! #23707) and a copy of large attributes per block (CWE-776). The allocator
//! below counts the whole process, so the tests take turns. The browser
//! projections are measured the same way: what many elements refer to must not
//! be copied for each of them (CWE-400).

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use coding_adventures_html_parser::{
    extract_browser_document, extract_browser_render_tree, parse_html,
    parse_html_with_diagnostics_and_options, HtmlParseOptions, HtmlParserLimits,
};

struct Counting;

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
/// Every byte ever asked for: what was copied, even if it was dropped at once.
static REQUESTED: AtomicUsize = AtomicUsize::new(0);

/// Held by a test while it measures.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

// SAFETY: every request goes to `System` unchanged; this only counts sizes.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let live = LIVE.fetch_add(layout.size(), Ordering::Relaxed) + layout.size();
        PEAK.fetch_max(live, Ordering::Relaxed);
        REQUESTED.fetch_add(layout.size(), Ordering::Relaxed);
        // SAFETY: the caller's contract is `System`'s.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
        // SAFETY: `pointer` came from `System.alloc` with this layout.
        unsafe { System.dealloc(pointer, layout) }
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

/// The extra heap, in bytes, the parse of `source` needs at its worst. The
/// caller holds [`ONE_AT_A_TIME`].
fn peak_bytes(source: &str, limits: HtmlParserLimits) -> usize {
    let options = HtmlParseOptions {
        limits,
        ..HtmlParseOptions::default()
    };
    let before = LIVE.load(Ordering::Relaxed);
    PEAK.store(before, Ordering::Relaxed);
    let output = parse_html_with_diagnostics_and_options(source, options).expect("parses");
    let peak = PEAK.load(Ordering::Relaxed);
    drop(output);
    peak.saturating_sub(before)
}

#[test]
fn cwe_400_peak_heap_on_a_page_of_nul_bytes_is_bounded() {
    let _turn = ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let source = "<body>".to_string() + &"\0".repeat(1 << 20);
    let bounded = peak_bytes(&source, HtmlParserLimits::default()) / source.len();
    // The control: the same parse with the ceiling lifted.
    let unbounded = peak_bytes(
        &source,
        HtmlParserLimits {
            max_diagnostics: usize::MAX,
            ..HtmlParserLimits::default()
        },
    ) / source.len();
    println!("peak heap per input byte: {bounded} bounded, {unbounded} unbounded");
    assert!(bounded <= 16, "{bounded} bytes of heap per input byte");
    assert!(unbounded >= 200, "the control shows {unbounded}");
}

/// Open `count` formatting elements that each carry a large attribute.
fn large_formatting(count: usize) -> String {
    (0..count)
        .map(|index| format!("<b id={index}{}>", "a".repeat(8_000)))
        .collect()
}

/// One large `<option>`, shown again by every `<selectedcontent>`.
fn selected_content() -> String {
    format!(
        "<select><option selected>{}</option>{}</select>",
        "<i></i>".repeat(2_000),
        "<selectedcontent></selectedcontent>".repeat(2_000)
    )
}

/// Each way the parser copies an element, made to run once per few bytes of
/// input: reconstruction after a closed paragraph, foster parenting of text
/// around a table, and `<selectedcontent>`.
#[test]
fn cwe_776_copies_of_large_attributes_do_not_multiply_the_heap() {
    let _turn = ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let reconstructed = format!("<p>{}{}", large_formatting(32), "</p><p>x".repeat(200));
    let fostered = format!(
        "<table>{}{}",
        large_formatting(16),
        "x<tr></tr>".repeat(1000)
    );
    for source in [reconstructed, fostered, selected_content()] {
        let bounded = peak_bytes(&source, HtmlParserLimits::default());
        // The control: the same parse with the budget lifted.
        let unbounded = peak_bytes(
            &source,
            HtmlParserLimits {
                max_copy_bytes: usize::MAX,
                ..HtmlParserLimits::default()
            },
        );
        println!(
            "{} input bytes: peak {bounded} bounded, {unbounded} unbounded",
            source.len()
        );
        // The default budget is 8 MiB.
        assert!(bounded <= 24 << 20, "{bounded} bytes of heap");
        assert!(unbounded >= 40 << 20, "the control shows {unbounded}");
    }
}

/// The extra heap the browser projections of `source` need at their worst,
/// with how many diagnostics each reported. The parse is not measured.
fn projection_peaks(source: &str) -> [(usize, usize); 2] {
    let document = parse_html(source).expect("parses");
    let peak = |project: &dyn Fn() -> usize| {
        let before = LIVE.load(Ordering::Relaxed);
        PEAK.store(before, Ordering::Relaxed);
        let diagnostics = project();
        (
            PEAK.load(Ordering::Relaxed).saturating_sub(before),
            diagnostics,
        )
    };
    [
        peak(&|| extract_browser_render_tree(&document).diagnostics.len()),
        peak(&|| extract_browser_document(&document).diagnostics.len()),
    ]
}

/// Pages on which many elements refer to the same long thing. Each projection
/// wrote one copy per reference, so these took hundreds of times the heap they
/// take now, and four times as much again when doubled.
#[test]
fn cwe_400_projections_do_not_copy_what_is_referred_to_once_per_reference() {
    let _turn = ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let long = "w".repeat(16_000);
    let many = |unit: &str| unit.repeat(1000);
    let numbered = |unit: fn(usize) -> String| (0..1000).map(unit).collect::<String>();
    // The second field says whether something past the budget was left out.
    let pages = [
        (
            "datalist",
            false,
            format!(
                "<datalist id=d>{}</datalist><form>{}</form>",
                many("<option value=v>"),
                many("<input list=d>")
            ),
        ),
        (
            "wrapping label",
            true,
            format!("<form><label>{long}{}</label></form>", many("<input>")),
        ),
        (
            "label for",
            true,
            format!("<label for=a>{long}</label>{}", many("<input id=a>")),
        ),
        (
            "many labels for one id",
            true,
            numbered(|i| format!("<label for=a>t{i}</label>")) + &many("<input id=a>"),
        ),
        (
            "aria references",
            true,
            format!(
                "<div id=a>{long}</div>{}",
                many("<div aria-labelledby=a aria-describedby=a>x</div>")
            ),
        ),
        (
            "base URL",
            true,
            format!(
                "<base href=\"http://h/{long}/\">{}",
                many("<a href=x>y</a>")
            ),
        ),
        (
            "base target",
            true,
            format!("<base target={long}>{}", many("<a href=x>y</a>")),
        ),
    ];
    let mut failures = Vec::new();
    for (name, reports, source) in pages {
        for (kind, (peak, diagnostics)) in ["render", "document"]
            .into_iter()
            .zip(projection_peaks(&source))
        {
            println!("{name}, {kind}: {} input, {peak} peak", source.len());
            if peak > 48 << 20 {
                failures.push(format!("{name}, {kind}: {peak} bytes of heap"));
            }
            // Only the render tree holds text for elements outside a form.
            if kind == "render" && diagnostics != usize::from(reports) {
                failures.push(format!("{name}: {diagnostics} diagnostics"));
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

/// The same for the facts only the document projection gathers.
#[test]
fn cwe_400_document_facts_do_not_multiply_forms_tables_and_groups() {
    let _turn = ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let long = "w".repeat(16_000);
    let many = |unit: &str| unit.repeat(1000);
    let numbered = |unit: fn(usize) -> String| (0..1000).map(unit).collect::<String>();
    let pages = [
        (
            "forms with one id",
            many("<form id=f></form>") + &many("<input form=f>"),
        ),
        (
            "long form action",
            format!("<form action={long}>{}</form>", many("<button>y</button>")),
        ),
        (
            "popovers with one id",
            many("<div id=p popover>x</div>") + &many("<button popovertarget=p>y</button>"),
        ),
        (
            "item references",
            format!(
                "<div id=a><i itemprop=p>{long}</i></div>{}",
                many("<div itemscope itemref=a></div>")
            ),
        ),
        (
            "table caption",
            format!(
                "<table><caption>{long}</caption><tr>{}</tr></table>",
                many("<td>x")
            ),
        ),
        (
            "fieldset legend",
            format!(
                "<form><fieldset><legend>{long}</legend>{}</fieldset></form>",
                many("<input name=a>")
            ),
        ),
        (
            "outputs naming one control",
            format!(
                "<form>{}{}</form>",
                numbered(|i| format!("<input id=a name=a{i}>")),
                numbered(|i| format!("<output id=o{i} for=a>x</output>"))
            ),
        ),
        (
            "checked radio group",
            format!(
                "<form>{}</form>",
                numbered(|i| format!("<input type=radio name=r id=i{i} checked>"))
            ),
        ),
        (
            "maps of one name",
            many("<img usemap=#m src=abcdefgh>") + &many("<map name=m></map>"),
        ),
        (
            "module preloads",
            numbered(|i| format!("<link rel=modulepreload href=m{i}>"))
                + &many("<script type=module src=a></script>"),
        ),
    ];
    let mut failures = Vec::new();
    for (name, source) in pages {
        let (peak, _) = projection_peaks(&source)[1];
        println!("{name}: {} input, {peak} peak", source.len());
        if peak > 24 << 20 {
            failures.push(format!("{name}: {peak} bytes of heap"));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

/// A copy that the budget refuses must not be made and then thrown away. The
/// peak does not show such a copy, so this counts every byte asked for.
#[test]
fn cwe_407_a_refused_copy_is_never_made() {
    let _turn = ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let long = "w".repeat(64_000);
    let names: String = (0..1000).map(|i| format!("n{i} ")).collect();
    let cells = "<td>x".repeat(1000);
    let pages = [
        (
            "table id",
            format!("<table id={long}><tr>{cells}</table>"),
        ),
        (
            "table caption",
            format!("<table><caption>{long}</caption><tr>{cells}</table>"),
        ),
        (
            "item property names",
            format!("<div itemscope><a itemprop=\"{names}\" href={long}>x</a></div>"),
        ),
    ];
    for (name, source) in pages {
        let document = parse_html(&source).expect("parses");
        let before = REQUESTED.load(Ordering::Relaxed);
        let facts = extract_browser_document(&document);
        let requested = REQUESTED.load(Ordering::Relaxed) - before;
        println!("{name}: {} input, {requested} requested", source.len());
        drop(facts);
        // A thousand copies of the long string would be 64 MB.
        assert!(requested <= 24 << 20, "{name}: {requested} bytes requested");
    }
}

//! Native page-content bridge for Venture's Mosaic-generated WinUI shell.
//!
//! Mosaic remains the sole owner of browser chrome. This crate joins the
//! host-neutral Venture session and chrome reducer to a Direct2D pixel surface
//! that the package-owned XAML adapter mounts in the generated `HostSurface`.

use html_to_layout::mosaic_html_theme;
use layout_ir::{FontSpec, MeasureResult, TextMeasurer};
use layout_text_measure_native::NativeMeasurer;
use std::cell::Cell;
use text_interfaces::{ShapeOptions, ShapedText, ShapingError, TextShaper};
use text_native::{NativeMetrics, NativeResolver, NativeShaper};
use venture_browser_core::{
    BookmarkRepository, BookmarkRepositoryError, BrowserChromeEvent, BrowserChromeProps,
    BrowserCommandError, BrowserFetchRequest, BrowserFetchResponse, BrowserHostController,
    BrowserHostEventOutcome, BrowserLoadError, BrowserNavigation, BrowserNavigationUpdate,
    BrowserPagePipeline, BrowserResourceFetcher, BrowserScrollCommand, BrowserScrollMetrics,
    BrowserSession, BrowserSubresourceCompletion, BrowserSubresourceUpdate, ControlKey,
    ControlSuggestionPickerAction, HostFileSelection, HttpBrowserFetcher, MemoryBookmarkRepository,
};

#[cfg(target_os = "windows")]
use venture_browser_core::browser_bridge_response_json;

#[cfg(any(target_os = "windows", test))]
use venture_browser_core::BrowserHostEffect;

pub const VERSION: &str = "0.1.0";
pub const DEFAULT_START_URL: &str = "http://info.cern.ch/";
pub const DEFAULT_VIEWPORT_WIDTH: f64 = 1024.0;
pub const DEFAULT_VIEWPORT_HEIGHT: f64 = 640.0;

fn execute_navigation<F>(
    session: &mut BrowserSession,
    navigation: BrowserNavigation,
    width: f64,
    height: f64,
    fetcher: &F,
) -> Result<bool, BrowserLoadError>
where
    F: BrowserResourceFetcher,
{
    let theme = mosaic_html_theme();
    let measurer = NativeMeasurer::new();
    let shaper = NativeShaper::new();
    let metrics = NativeMetrics::new();
    let resolver = NativeResolver::new();
    let pipeline = BrowserPagePipeline::new(
        &theme,
        session.paint_viewport(width, height),
        &measurer,
        &shaper,
        &metrics,
        &resolver,
    );
    Ok(session.execute(navigation, &pipeline, fetcher)?.is_some())
}

// ── Construction phases ──────────────────────────────────────────────────
//
// Building the host is one long synchronous call: load bookmarks, fetch the
// start page, parse it, lay it out and build its paint scene. When a native
// host stops answering in the middle of that call, the caller cannot tell
// which step it is in. The wrappers below announce each step to a callback the
// caller supplies. They observe the collaborators that are already injected
// into the page pipeline, so the pipeline itself needs no hook:
//
//     fetch-started  ──► fetch-finished
//                             │  (HTML parse and style resolution)
//                             ▼
//                    first-text-measure-started   (layout)
//                             │
//                             ▼
//                    first-text-shape-started     (paint scene)
//                             │
//                             ▼
//                    new-succeeded
//
// The library only calls the callback. It opens no file and reads no setting
// of its own to do this. Without a callback none of the wrappers is built.
//
// ── What a phase line may say ────────────────────────────────────────────
//
// Phase lines end up in a log that people paste into reports, so they carry
// only what is needed to place a stall:
//
// | value                 | what is reported                              |
// |-----------------------|-----------------------------------------------|
// | start page URL        | no user name, password, query or fragment;    |
// |                       | the scheme alone if it has an `@`             |
// | `data:` and the like  | the scheme alone                              |
// | subresource URLs      | nothing; the page chose them                  |
// | errors                | a kind, never the error's own text            |

/// The most characters of a URL or panic message that a phase line carries.
const REPORTED_TEXT_LIMIT: usize = 200;

/// The start page URL with everything that may be private removed.
///
/// Only `http` and `https` URLs keep more than their scheme, and only when they
/// contain no `@` at all. An `@` ends a user name and password, but one that was
/// not percent-encoded can hold `/`, `\`, `?` or `#`, so that the secret reads
/// as a host and the real host as a path. Rather than guess, the scheme alone
/// is reported. It is also reported when a colon does not introduce a port.
fn redacted_url(url: &str) -> String {
    let url: String = url.chars().filter(|c| !c.is_control()).collect();
    let Some((scheme, rest)) = url.trim().split_once(':') else {
        return "url-without-scheme".to_string();
    };
    let scheme = scheme.to_ascii_lowercase();
    let is_scheme = !scheme.is_empty()
        && scheme
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"+-.".contains(&b));
    if !is_scheme {
        return "url-without-scheme".to_string();
    }
    let scheme_only: String = format!("{scheme}:")
        .chars()
        .take(REPORTED_TEXT_LIMIT)
        .collect();
    if scheme != "http" && scheme != "https" {
        return scheme_only;
    }
    let Some(rest) = rest.strip_prefix("//") else {
        return scheme_only;
    };
    if rest.contains('@') {
        return scheme_only;
    }
    // The host ends at the path, query or fragment, whichever comes first.
    let (host, path) = rest.split_at(rest.find(['/', '\\', '?', '#']).unwrap_or(rest.len()));
    // A colon after the host must introduce a port number. If it does not,
    // this is more likely a password than a host.
    let after_address = host.rsplit(']').next().unwrap_or_default();
    let has_plain_port = after_address
        .split_once(':')
        .is_none_or(|(_, port)| port.bytes().all(|b| b.is_ascii_digit()));
    if !has_plain_port {
        return scheme_only;
    }
    let path = path.split(['?', '#']).next().unwrap_or_default();
    format!("{scheme}://{host}{path}")
        .chars()
        .take(REPORTED_TEXT_LIMIT)
        .collect()
}

/// The class of a transport error. The message itself can quote a URL or a
/// server's bytes, so it is only searched for words, never copied.
fn fetch_error_kind(message: &str) -> &'static str {
    let message = message.to_ascii_lowercase();
    let says = |word: &str| message.contains(word);
    if says("timed out") || says("timeout") {
        "timeout"
    } else if says("dns") {
        "dns"
    } else if says("refused") {
        "connection-refused"
    } else if says("redirect") {
        "redirect"
    } else if says("tcp error") {
        "tcp"
    } else if says("url") || says("scheme") {
        "url"
    } else if says("response") {
        "http-response"
    } else {
        "other"
    }
}

struct ReportingFetcher<'a> {
    inner: &'a dyn BrowserResourceFetcher,
    report: &'a dyn Fn(&str),
    /// Set by the first fetch. That one is the document; every later fetch is
    /// for a resource the document named, and is forwarded without a word.
    seen: Cell<bool>,
}

impl ReportingFetcher<'_> {
    fn observe(
        &self,
        url: &str,
        fetch: impl FnOnce() -> Result<BrowserFetchResponse, String>,
    ) -> Result<BrowserFetchResponse, String> {
        if self.seen.replace(true) {
            return fetch();
        }
        (self.report)(&format!("fetch-started {}", redacted_url(url)));
        let result = fetch();
        match &result {
            Ok(response) => (self.report)(&format!(
                "fetch-finished status={} bytes={}",
                response.status,
                response.body.len()
            )),
            Err(error) => (self.report)(&format!("fetch-failed {}", fetch_error_kind(error))),
        }
        result
    }
}

impl BrowserResourceFetcher for ReportingFetcher<'_> {
    fn fetch(&self, url: &str) -> Result<BrowserFetchResponse, String> {
        self.observe(url, || self.inner.fetch(url))
    }

    fn fetch_request(&self, request: &BrowserFetchRequest) -> Result<BrowserFetchResponse, String> {
        self.observe(&request.url, || self.inner.fetch_request(request))
    }
}

/// Reports entry to and return from the first call of one text operation.
///
/// Only the first call is announced: a page measures thousands of runs, and
/// what a stalled launch needs to know is whether the text backend ever
/// answered at all.
struct FirstCall<'a> {
    name: &'static str,
    seen: Cell<bool>,
    report: &'a dyn Fn(&str),
}

impl<'a> FirstCall<'a> {
    fn new(name: &'static str, report: &'a dyn Fn(&str)) -> Self {
        Self {
            name,
            seen: Cell::new(false),
            report,
        }
    }

    fn run<T>(&self, operation: impl FnOnce() -> T) -> T {
        if self.seen.replace(true) {
            return operation();
        }
        (self.report)(&format!("{}-started", self.name));
        let value = operation();
        (self.report)(&format!("{}-returned", self.name));
        value
    }
}

struct ReportingMeasurer<'a, M> {
    inner: M,
    first: FirstCall<'a>,
}

impl<M: TextMeasurer> TextMeasurer for ReportingMeasurer<'_, M> {
    fn measure(&self, text: &str, font: &FontSpec, max_width: Option<f64>) -> MeasureResult {
        self.first.run(|| self.inner.measure(text, font, max_width))
    }
}

struct ReportingShaper<'a, S> {
    inner: S,
    first: FirstCall<'a>,
}

impl<S: TextShaper> TextShaper for ReportingShaper<'_, S> {
    type Handle = S::Handle;

    fn shape(
        &self,
        text: &str,
        font: &Self::Handle,
        size: f32,
        options: &ShapeOptions,
    ) -> Result<ShapedText, ShapingError> {
        self.first
            .run(|| self.inner.shape(text, font, size, options))
    }

    fn font_ref(&self, font: &Self::Handle) -> String {
        self.inner.font_ref(font)
    }
}

/// The first navigation of a new host, with each step announced.
fn execute_initial_navigation(
    session: &mut BrowserSession,
    start_url: &str,
    width: f64,
    height: f64,
    fetcher: &dyn BrowserResourceFetcher,
    report: &dyn Fn(&str),
) -> Result<(), BrowserLoadError> {
    report("text-backend-creating");
    let theme = mosaic_html_theme();
    let measurer = ReportingMeasurer {
        inner: NativeMeasurer::new(),
        first: FirstCall::new("first-text-measure", report),
    };
    let shaper = ReportingShaper {
        inner: NativeShaper::new(),
        first: FirstCall::new("first-text-shape", report),
    };
    let metrics = NativeMetrics::new();
    let resolver = NativeResolver::new();
    let pipeline = BrowserPagePipeline::new(
        &theme,
        session.paint_viewport(width, height),
        &measurer,
        &shaper,
        &metrics,
        &resolver,
    );
    report("text-backend-created");
    session.execute(
        BrowserNavigation::Navigate(start_url.to_string()),
        &pipeline,
        &ReportingFetcher {
            inner: fetcher,
            report,
            seen: Cell::new(false),
        },
    )?;
    Ok(())
}

fn activate_control<F>(
    session: &mut BrowserSession,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    fetcher: &F,
) -> Result<bool, BrowserLoadError>
where
    F: BrowserResourceFetcher,
{
    let theme = mosaic_html_theme();
    let measurer = NativeMeasurer::new();
    let shaper = NativeShaper::new();
    let metrics = NativeMetrics::new();
    let resolver = NativeResolver::new();
    let pipeline = BrowserPagePipeline::new(
        &theme,
        session.paint_viewport(width, height),
        &measurer,
        &shaper,
        &metrics,
        &resolver,
    );
    session.activate_page_interaction(x, y, &pipeline, fetcher)
}

fn route_control_key<F>(
    session: &mut BrowserSession,
    key: ControlKey,
    shift: bool,
    width: f64,
    height: f64,
    fetcher: &F,
) -> Result<bool, BrowserLoadError>
where
    F: BrowserResourceFetcher,
{
    let theme = mosaic_html_theme();
    let measurer = NativeMeasurer::new();
    let shaper = NativeShaper::new();
    let metrics = NativeMetrics::new();
    let resolver = NativeResolver::new();
    let pipeline = BrowserPagePipeline::new(
        &theme,
        session.paint_viewport(width, height),
        &measurer,
        &shaper,
        &metrics,
        &resolver,
    );
    session.page_key_down_with_shift_and_submit(key, shift, &pipeline, fetcher)
}

fn route_access_key<F>(
    session: &mut BrowserSession,
    character: &str,
    width: f64,
    height: f64,
    fetcher: &F,
) -> Result<bool, BrowserLoadError>
where
    F: BrowserResourceFetcher,
{
    let theme = mosaic_html_theme();
    let measurer = NativeMeasurer::new();
    let shaper = NativeShaper::new();
    let metrics = NativeMetrics::new();
    let resolver = NativeResolver::new();
    let pipeline = BrowserPagePipeline::new(
        &theme,
        session.paint_viewport(width, height),
        &measurer,
        &shaper,
        &metrics,
        &resolver,
    );
    session.access_key_command_and_submit(
        venture_browser_core::AccessKeyCommand {
            modifier: venture_browser_core::AccessKeyModifier::Alt,
            character: character.into(),
        },
        &pipeline,
        fetcher,
    )
}

fn route_control_text(session: &mut BrowserSession, text: &str, width: f64, height: f64) -> bool {
    let theme = mosaic_html_theme();
    let measurer = NativeMeasurer::new();
    let shaper = NativeShaper::new();
    let metrics = NativeMetrics::new();
    let resolver = NativeResolver::new();
    let pipeline = BrowserPagePipeline::new(
        &theme,
        session.paint_viewport(width, height),
        &measurer,
        &shaper,
        &metrics,
        &resolver,
    );
    session.control_text_input(text, &pipeline).is_some()
}

// ── The reporting C ABI, apart from its raw pointers ─────────────────────
//
// The exported function exists only on Windows, so everything it decides lives
// here where the tests of any platform can run it.

/// Called with a NUL-terminated UTF-8 step name that is valid only for the
/// duration of the call.
#[cfg(any(target_os = "windows", test))]
pub type PhaseCallback = unsafe extern "C" fn(phase: *const std::ffi::c_char);

/// Hand one step name to a C callback.
///
/// # Safety
///
/// `callback` must really have the [`PhaseCallback`] ABI and must not unwind.
#[cfg(any(target_os = "windows", test))]
unsafe fn call_phase_callback(callback: PhaseCallback, phase: &str) {
    // With every NUL replaced the conversion cannot fail.
    let phase = std::ffi::CString::new(phase.replace('\0', " ")).unwrap_or_default();
    // SAFETY: the caller vouches for the callback's ABI and that it does not
    // unwind. `phase` is NUL-terminated and outlives the call.
    unsafe { callback(phase.as_ptr()) };
}

/// Why construction returned an error, without the URL, path or message the
/// error carries. The URL was already reported, redacted, by `fetch-started`.
#[cfg(any(target_os = "windows", test))]
fn failure_summary(error: &BrowserCommandError) -> String {
    match error {
        BrowserCommandError::Bookmark(error) => {
            let kind = match error {
                BookmarkRepositoryError::Unavailable(_) => "unavailable",
                BookmarkRepositoryError::Corrupt(_) => "corrupt",
                BookmarkRepositoryError::UnsupportedSchema(_) => "unsupported-schema",
            };
            format!("bookmarks-failed {kind}")
        }
        BrowserCommandError::Load(error) => match error {
            BrowserLoadError::Fetch { message, .. } => {
                format!("fetch {}", fetch_error_kind(message))
            }
            BrowserLoadError::HttpStatus { status, .. } => format!("http-status {status}"),
            BrowserLoadError::UnsupportedMediaType { .. } => "unsupported-media-type".to_string(),
            BrowserLoadError::Parse { .. } => "parse".to_string(),
            BrowserLoadError::Form { .. } => "form".to_string(),
        },
    }
}

/// A panic's message, unless it names a path or URL.
#[cfg(any(target_os = "windows", test))]
fn panic_summary(panic: &(dyn std::any::Any + Send)) -> String {
    let message = panic
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| panic.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("no panic message");
    if message.contains(['/', '\\']) || message.contains("data:") {
        return "message withheld (it names a path or URL)".to_string();
    }
    message
        .chars()
        .filter(|c| !c.is_control())
        .take(REPORTED_TEXT_LIMIT)
        .collect()
}

/// Run `build` on the caller's start URL, report how it ended, and keep any
/// panic from reaching the C caller.
#[cfg(any(target_os = "windows", test))]
fn construct_reporting(
    start_url: Option<String>,
    report: &dyn Fn(&str),
    build: impl FnOnce(&str) -> Result<WindowsBrowserHost, BrowserCommandError>,
) -> Option<WindowsBrowserHost> {
    let Some(start_url) = start_url else {
        report("new-failed: start URL is null or not UTF-8");
        return None;
    };
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| build(&start_url))) {
        Ok(Ok(host)) => {
            report("new-succeeded");
            Some(host)
        }
        Ok(Err(error)) => {
            report(&format!("new-failed: {}", failure_summary(&error)));
            None
        }
        Err(panic) => {
            report(&format!("new-panicked: {}", panic_summary(panic.as_ref())));
            None
        }
    }
}

struct OwnedFetcher(Box<dyn BrowserResourceFetcher>);

impl BrowserResourceFetcher for OwnedFetcher {
    fn fetch(&self, url: &str) -> Result<BrowserFetchResponse, String> {
        self.0.fetch(url)
    }

    fn fetch_request(&self, request: &BrowserFetchRequest) -> Result<BrowserFetchResponse, String> {
        self.0.fetch_request(request)
    }
}

/// Opens the bookmark store of a new host.
///
/// Where bookmarks live is a property of the machine, found by reading the
/// environment and then a file. This library does neither: whoever constructs
/// a host says how to get the store. The exported C ABI passes the user's
/// profile file; a test passes a store held in memory.
///
/// It is a function rather than a ready-made repository because finding the
/// store can itself fail, or stall, and that step is reported like the others.
pub type BookmarkStoreProvider<'a> =
    &'a dyn Fn() -> Result<Box<dyn BookmarkRepository>, BookmarkRepositoryError>;

/// One browser session shared by generated chrome and the Direct2D surface.
pub struct WindowsBrowserHost {
    controller: BrowserHostController,
    bookmarks: Box<dyn BookmarkRepository>,
    fetcher: OwnedFetcher,
    width: f64,
    height: f64,
}

impl WindowsBrowserHost {
    /// A host that fetches over HTTP and keeps its bookmarks in the store
    /// that `bookmark_store` opens.
    pub fn new(
        start_url: &str,
        width: f64,
        height: f64,
        bookmark_store: BookmarkStoreProvider<'_>,
    ) -> Result<Self, BrowserCommandError> {
        Self::open(start_url, width, height, bookmark_store, None)
    }

    /// [`Self::new`], naming each construction step to `report` as it happens.
    pub fn new_reporting(
        start_url: &str,
        width: f64,
        height: f64,
        bookmark_store: BookmarkStoreProvider<'_>,
        report: &dyn Fn(&str),
    ) -> Result<Self, BrowserCommandError> {
        Self::open(start_url, width, height, bookmark_store, Some(report))
    }

    /// The host of a real run: the caller's bookmark store and the HTTP
    /// fetcher.
    fn open(
        start_url: &str,
        width: f64,
        height: f64,
        bookmark_store: BookmarkStoreProvider<'_>,
        report: Option<&dyn Fn(&str)>,
    ) -> Result<Self, BrowserCommandError> {
        if let Some(report) = report {
            report("bookmarks-path-resolving");
        }
        let bookmarks = bookmark_store()?;
        Self::build(
            start_url,
            width,
            height,
            Box::new(HttpBrowserFetcher::default()),
            bookmarks,
            report,
        )
    }

    pub fn new_with_fetcher(
        start_url: &str,
        width: f64,
        height: f64,
        fetcher: Box<dyn BrowserResourceFetcher>,
    ) -> Result<Self, BrowserLoadError> {
        let fetcher = OwnedFetcher(fetcher);
        let mut session = BrowserSession::new(start_url, height);
        execute_navigation(
            &mut session,
            BrowserNavigation::Navigate(start_url.to_string()),
            width,
            height,
            &fetcher,
        )?;
        Ok(Self {
            controller: BrowserHostController::new(session),
            bookmarks: Box::new(MemoryBookmarkRepository::default()),
            fetcher,
            width,
            height,
        })
    }

    pub fn new_with_fetcher_and_bookmarks(
        start_url: &str,
        width: f64,
        height: f64,
        fetcher: Box<dyn BrowserResourceFetcher>,
        bookmarks: Box<dyn BookmarkRepository>,
    ) -> Result<Self, BrowserCommandError> {
        Self::build(start_url, width, height, fetcher, bookmarks, None)
    }

    /// [`Self::new_with_fetcher_and_bookmarks`] with the construction steps
    /// named to `report`. The callback is used only during this call; the
    /// returned host keeps no reference to it.
    pub fn new_with_fetcher_and_bookmarks_reporting(
        start_url: &str,
        width: f64,
        height: f64,
        fetcher: Box<dyn BrowserResourceFetcher>,
        bookmarks: Box<dyn BookmarkRepository>,
        report: &dyn Fn(&str),
    ) -> Result<Self, BrowserCommandError> {
        Self::build(start_url, width, height, fetcher, bookmarks, Some(report))
    }

    /// Load the bookmarks, then the start page. With no `report` the
    /// collaborators are used as they are: nothing is wrapped or formatted.
    fn build(
        start_url: &str,
        width: f64,
        height: f64,
        fetcher: Box<dyn BrowserResourceFetcher>,
        mut bookmarks: Box<dyn BookmarkRepository>,
        report: Option<&dyn Fn(&str)>,
    ) -> Result<Self, BrowserCommandError> {
        let fetcher = OwnedFetcher(fetcher);
        if let Some(report) = report {
            report("bookmarks-loading");
        }
        let catalog = bookmarks.load()?;
        let mut session = BrowserSession::new(start_url, height);
        match report {
            None => {
                execute_navigation(
                    &mut session,
                    BrowserNavigation::Navigate(start_url.to_string()),
                    width,
                    height,
                    &fetcher,
                )?;
            }
            Some(report) => {
                report("bookmarks-loaded");
                execute_initial_navigation(
                    &mut session,
                    start_url,
                    width,
                    height,
                    &fetcher,
                    report,
                )?;
            }
        }
        session.replace_bookmarks(catalog);
        Ok(Self {
            controller: BrowserHostController::new(session),
            bookmarks,
            fetcher,
            width,
            height,
        })
    }

    pub fn props(&self) -> BrowserChromeProps {
        self.controller.props()
    }

    pub fn handle_event(&mut self, event: BrowserChromeEvent) -> Result<bool, BrowserCommandError> {
        Ok(self.handle_event_with_effect(event)?.changed)
    }

    pub fn handle_event_with_effect(
        &mut self,
        event: BrowserChromeEvent,
    ) -> Result<BrowserHostEventOutcome, BrowserCommandError> {
        let width = self.width;
        let height = self.height;
        let fetcher = &self.fetcher;
        let outcome = self.controller.handle_event_with_effect(
            event,
            self.bookmarks.as_mut(),
            |session, navigation| execute_navigation(session, navigation, width, height, fetcher),
        )?;
        if outcome.page_reflow_required {
            self.reflow_retained(width, height);
        }
        Ok(outcome)
    }

    pub fn scroll_by(&mut self, delta_y: f64) -> bool {
        self.controller.scroll_by(delta_y)
    }

    pub fn scroll_command(&mut self, command: BrowserScrollCommand) -> bool {
        self.controller.scroll_command(command)
    }

    pub fn scroll_metrics(&self) -> Option<BrowserScrollMetrics> {
        self.controller.scroll_metrics()
    }

    pub fn scroll_to(&mut self, offset_y: f64) -> bool {
        self.controller.scroll_to(offset_y)
    }

    pub fn activate_link(&mut self, x: f64, y: f64) -> Result<bool, BrowserLoadError> {
        let width = self.width;
        let height = self.height;
        let fetcher = &self.fetcher;
        if activate_control(self.controller.session_mut(), x, y, width, height, fetcher)? {
            self.controller.synchronize_session_state();
            return Ok(true);
        }
        self.controller.activate_link(x, y, |session, navigation| {
            execute_navigation(session, navigation, width, height, fetcher)
        })
    }

    pub fn take_host_effect(&mut self) -> Option<venture_browser_core::BrowserHostEffect> {
        self.controller.take_host_effect()
    }

    pub fn control_key_down(
        &mut self,
        key: ControlKey,
        shift: bool,
    ) -> Result<bool, BrowserLoadError> {
        let changed = route_control_key(
            self.controller.session_mut(),
            key,
            shift,
            self.width,
            self.height,
            &self.fetcher,
        )?;
        if changed {
            self.controller.synchronize_session_state();
        }
        Ok(changed)
    }

    pub fn access_key(&mut self, character: &str) -> Result<bool, BrowserLoadError> {
        let changed = route_access_key(
            self.controller.session_mut(),
            character,
            self.width,
            self.height,
            &self.fetcher,
        )?;
        if changed {
            self.controller.synchronize_session_state();
        }
        Ok(changed)
    }

    pub fn control_text_input(&mut self, text: &str) -> bool {
        let changed =
            route_control_text(self.controller.session_mut(), text, self.width, self.height);
        if changed {
            self.controller.synchronize_session_state();
        }
        changed
    }

    pub fn control_copy(&self) -> Option<String> {
        self.controller.session().control_copy()
    }

    pub fn control_cut(&mut self) -> Option<String> {
        let theme = mosaic_html_theme();
        let measurer = NativeMeasurer::new();
        let shaper = NativeShaper::new();
        let metrics = NativeMetrics::new();
        let resolver = NativeResolver::new();
        let pipeline = BrowserPagePipeline::new(
            &theme,
            self.controller
                .session()
                .paint_viewport(self.width, self.height),
            &measurer,
            &shaper,
            &metrics,
            &resolver,
        );
        let payload = self.controller.session_mut().control_cut(&pipeline);
        if payload.is_some() {
            self.controller.synchronize_session_state();
        }
        payload
    }

    pub fn control_paste(&mut self, text: &str) -> bool {
        self.control_text_input(text)
    }

    pub fn advance_caret_blink(&mut self, elapsed_ms: u64) -> bool {
        self.controller
            .session_mut()
            .control_advance_caret_blink(elapsed_ms)
    }

    pub fn ime_candidate_rect_json(&mut self) -> Option<String> {
        let rect = self.controller.session_mut().focused_ime_candidate_rect()?;
        Some(format!(
            "{{\"x\":{},\"y\":{},\"width\":{},\"height\":{}}}",
            rect.x, rect.y, rect.width, rect.height
        ))
    }

    pub fn file_picker_request_json(&self) -> Option<String> {
        self.controller
            .session()
            .focused_file_picker_request()
            .map(|request| request.to_host_json())
    }

    pub fn suggestion_state_json(&self) -> Option<String> {
        self.controller
            .session()
            .focused_control_suggestion_state()
            .map(|state| state.to_host_json())
    }

    pub fn live_value_states_json(&self) -> String {
        self.controller.session().live_value_states_host_json()
    }

    pub fn suggestion_query(&mut self, query: &str, limit: usize) -> bool {
        let Some(key) = self
            .controller
            .session()
            .controls()
            .focused_key()
            .map(str::to_owned)
        else {
            return false;
        };
        let theme = mosaic_html_theme();
        let measurer = NativeMeasurer::new();
        let shaper = NativeShaper::new();
        let metrics = NativeMetrics::new();
        let resolver = NativeResolver::new();
        let pipeline = BrowserPagePipeline::new(
            &theme,
            self.controller
                .session()
                .paint_viewport(self.width, self.height),
            &measurer,
            &shaper,
            &metrics,
            &resolver,
        );
        self.controller
            .session_mut()
            .open_control_suggestions(&key, query, limit, &pipeline)
            .is_some()
    }

    pub fn suggestion_action(&mut self, name: &str, index: usize) -> bool {
        let action = match name {
            "previous" => ControlSuggestionPickerAction::MovePrevious,
            "next" => ControlSuggestionPickerAction::MoveNext,
            "commit-active" => ControlSuggestionPickerAction::CommitActive,
            "commit-index" => ControlSuggestionPickerAction::CommitIndex(index),
            "cancel" => ControlSuggestionPickerAction::Cancel,
            _ => return false,
        };
        let Some(key) = self
            .controller
            .session()
            .controls()
            .focused_key()
            .map(str::to_owned)
        else {
            return false;
        };
        let theme = mosaic_html_theme();
        let measurer = NativeMeasurer::new();
        let shaper = NativeShaper::new();
        let metrics = NativeMetrics::new();
        let resolver = NativeResolver::new();
        let pipeline = BrowserPagePipeline::new(
            &theme,
            self.controller
                .session()
                .paint_viewport(self.width, self.height),
            &measurer,
            &shaper,
            &metrics,
            &resolver,
        );
        let changed = self
            .controller
            .session_mut()
            .control_suggestion_picker_action(&key, action, &pipeline)
            .is_some();
        if changed {
            self.controller.synchronize_session_state();
        }
        changed
    }

    pub fn control_file_selected(
        &mut self,
        key: &str,
        file: HostFileSelection,
        append: bool,
    ) -> bool {
        if self
            .controller
            .session()
            .controls()
            .file_state(key)
            .is_none()
        {
            return false;
        }
        let mut files = if append {
            self.controller
                .session()
                .controls()
                .selected_files(key)
                .unwrap_or_default()
                .to_vec()
        } else {
            Vec::new()
        };
        files.push(file);
        let theme = mosaic_html_theme();
        let measurer = NativeMeasurer::new();
        let shaper = NativeShaper::new();
        let metrics = NativeMetrics::new();
        let resolver = NativeResolver::new();
        let pipeline = BrowserPagePipeline::new(
            &theme,
            self.controller
                .session()
                .paint_viewport(self.width, self.height),
            &measurer,
            &shaper,
            &metrics,
            &resolver,
        );
        let changed = self
            .controller
            .session_mut()
            .control_files_selected(key, files, &pipeline)
            .is_some();
        if changed {
            self.controller.synchronize_session_state();
        }
        changed
    }

    pub fn update_hover(&mut self, x: f64, y: f64) -> bool {
        self.controller.update_hover(x, y)
    }

    /// Commit navigation before inline images and return scheduler effects.
    pub fn begin_navigation(
        &mut self,
        navigation: BrowserNavigation,
    ) -> Result<BrowserNavigationUpdate, BrowserLoadError> {
        let theme = mosaic_html_theme();
        let measurer = NativeMeasurer::new();
        let shaper = NativeShaper::new();
        let metrics = NativeMetrics::new();
        let resolver = NativeResolver::new();
        let pipeline = BrowserPagePipeline::new(
            &theme,
            self.controller
                .session()
                .paint_viewport(self.width, self.height),
            &measurer,
            &shaper,
            &metrics,
            &resolver,
        );
        self.controller
            .session_mut()
            .begin_execute(navigation, &pipeline, &self.fetcher)
    }

    /// Apply one scheduler completion and report whether the surface repaints.
    pub fn complete_subresource(
        &mut self,
        completion: BrowserSubresourceCompletion,
    ) -> BrowserSubresourceUpdate {
        let theme = mosaic_html_theme();
        let measurer = NativeMeasurer::new();
        let shaper = NativeShaper::new();
        let metrics = NativeMetrics::new();
        let resolver = NativeResolver::new();
        let pipeline = BrowserPagePipeline::new(
            &theme,
            self.controller
                .session()
                .paint_viewport(self.width, self.height),
            &measurer,
            &shaper,
            &metrics,
            &resolver,
        );
        self.controller
            .session_mut()
            .complete_subresource(completion, &pipeline)
    }

    fn reflow_retained(&mut self, width: f64, height: f64) -> bool {
        let theme = mosaic_html_theme();
        let measurer = NativeMeasurer::new();
        let shaper = NativeShaper::new();
        let metrics = NativeMetrics::new();
        let resolver = NativeResolver::new();
        let pipeline = BrowserPagePipeline::new(
            &theme,
            self.controller.session().paint_viewport(width, height),
            &measurer,
            &shaper,
            &metrics,
            &resolver,
        );
        self.controller
            .session_mut()
            .reflow(&pipeline, &self.fetcher, height)
            .is_some()
    }

    /// Reflow the retained page for a new logical content-surface size.
    pub fn resize(&mut self, width: f64, height: f64) -> bool {
        self.controller.clear_hover();
        let width = finite_positive_or(width, self.width);
        let height = finite_positive_or(height, self.height);
        if self.width == width && self.height == height {
            return false;
        }
        let reflowed = self.reflow_retained(width, height);
        self.width = width;
        self.height = height;
        reflowed
    }

    #[cfg(target_os = "windows")]
    fn render_bgra(&self) -> Option<(u32, u32, Vec<u8>)> {
        let scene = self.controller.session().viewport()?.viewport_scene();
        let mut pixels = paint_vm_direct2d::render(&scene);
        for pixel in pixels.data.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        Some((pixels.width, pixels.height, pixels.data))
    }
}

#[cfg(target_os = "windows")]
mod ffi {
    use super::*;
    use browser_bookmarks_file::{default_bookmark_path, FileBookmarkRepository};
    use std::ffi::{c_char, CStr, CString};
    use std::panic::{catch_unwind, AssertUnwindSafe};

    /// The user's bookmark file. This is the application boundary, so it is
    /// here that the environment is read to find the profile.
    fn platform_bookmark_store() -> Result<Box<dyn BookmarkRepository>, BookmarkRepositoryError> {
        let path = default_bookmark_path()?;
        Ok(Box::new(FileBookmarkRepository::new(path)))
    }

    fn string_arg(value: *const c_char) -> Option<String> {
        if value.is_null() {
            return None;
        }
        unsafe { CStr::from_ptr(value) }
            .to_str()
            .ok()
            .map(str::to_string)
    }

    fn response(
        host: &WindowsBrowserHost,
        effect: Option<&BrowserHostEffect>,
        error: Option<&str>,
    ) -> *mut c_char {
        let value = browser_bridge_response_json(&host.props(), effect, error);
        CString::new(value)
            .expect("JSON response contains no NUL")
            .into_raw()
    }

    #[no_mangle]
    pub extern "C" fn venture_browser_windows_new(
        start_url: *const c_char,
        width: f64,
        height: f64,
    ) -> *mut WindowsBrowserHost {
        let Some(start_url) = string_arg(start_url) else {
            return std::ptr::null_mut();
        };
        catch_unwind(|| {
            WindowsBrowserHost::new(&start_url, width, height, &platform_bookmark_store)
        })
        .ok()
        .and_then(Result::ok)
        .map(Box::new)
        .map(Box::into_raw)
        .unwrap_or(std::ptr::null_mut())
    }

    /// `venture_browser_windows_new`, naming each construction step to
    /// `callback`, including why construction failed. A failure still returns
    /// null. A null callback makes this the plain constructor.
    ///
    /// # Safety
    ///
    /// `start_url` must be null or point to a NUL-terminated string that stays
    /// valid for this call. `callback` must be null or a function with the
    /// declared `extern "C"` ABI ([`PhaseCallback`]) that does not unwind.
    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_windows_new_reporting(
        start_url: *const c_char,
        width: f64,
        height: f64,
        callback: Option<PhaseCallback>,
    ) -> *mut WindowsBrowserHost {
        let Some(callback) = callback else {
            return venture_browser_windows_new(start_url, width, height);
        };
        // SAFETY: this function's contract passes the ABI and no-unwind
        // requirements on to its caller.
        let report = move |phase: &str| unsafe { call_phase_callback(callback, phase) };
        construct_reporting(string_arg(start_url), &report, |start_url| {
            WindowsBrowserHost::new_reporting(
                start_url,
                width,
                height,
                &platform_bookmark_store,
                &report,
            )
        })
        .map(Box::new)
        .map(Box::into_raw)
        .unwrap_or(std::ptr::null_mut())
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_windows_free(host: *mut WindowsBrowserHost) {
        if !host.is_null() {
            drop(Box::from_raw(host));
        }
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_windows_apply_props(
        host: *mut WindowsBrowserHost,
    ) -> *mut c_char {
        host.as_ref()
            .map(|host| response(host, None, None))
            .unwrap_or(std::ptr::null_mut())
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_windows_handle_event(
        host: *mut WindowsBrowserHost,
        name: *const c_char,
        value: *const c_char,
    ) -> *mut c_char {
        let Some(host) = host.as_mut() else {
            return std::ptr::null_mut();
        };
        let Some(name) = string_arg(name) else {
            return response(host, None, Some("missing Mosaic event name"));
        };
        let value = string_arg(value);
        let event = BrowserChromeEvent::from_mosaic_event(&name, value.as_deref());
        let Ok(event) = event else {
            return response(host, None, Some("unknown or malformed Mosaic event"));
        };
        match catch_unwind(AssertUnwindSafe(|| host.handle_event_with_effect(event))) {
            Ok(Ok(outcome)) => response(host, outcome.effect.as_ref(), None),
            Ok(Err(error)) => response(host, None, Some(&error.to_string())),
            Err(_) => response(host, None, Some("Venture event handler panicked")),
        }
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_windows_scroll(
        host: *mut WindowsBrowserHost,
        delta_y: f64,
    ) -> u8 {
        host.as_mut()
            .map(|host| host.scroll_by(delta_y) as u8)
            .unwrap_or(0)
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_windows_scroll_command(
        host: *mut WindowsBrowserHost,
        name: *const c_char,
    ) -> u8 {
        let Some(command) = string_arg(name)
            .as_deref()
            .and_then(BrowserScrollCommand::from_name)
        else {
            return 0;
        };
        host.as_mut()
            .map(|host| host.scroll_command(command) as u8)
            .unwrap_or(0)
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_windows_control_key(
        host: *mut WindowsBrowserHost,
        name: *const c_char,
        shift: u8,
    ) -> u8 {
        let Some(key) = string_arg(name).as_deref().and_then(ControlKey::from_name) else {
            return 0;
        };
        catch_unwind(AssertUnwindSafe(|| {
            host.as_mut()
                .and_then(|host| host.control_key_down(key, shift != 0).ok())
                .unwrap_or(false) as u8
        }))
        .unwrap_or(0)
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_windows_access_key(
        host: *mut WindowsBrowserHost,
        character: *const c_char,
    ) -> u8 {
        let Some(character) = string_arg(character) else {
            return 0;
        };
        catch_unwind(AssertUnwindSafe(|| {
            host.as_mut()
                .and_then(|host| host.access_key(&character).ok())
                .unwrap_or(false) as u8
        }))
        .unwrap_or(0)
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_windows_control_text(
        host: *mut WindowsBrowserHost,
        text: *const c_char,
    ) -> u8 {
        let Some(text) = string_arg(text) else {
            return 0;
        };
        catch_unwind(AssertUnwindSafe(|| {
            host.as_mut()
                .map(|host| host.control_text_input(&text) as u8)
                .unwrap_or(0)
        }))
        .unwrap_or(0)
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_windows_control_copy(
        host: *mut WindowsBrowserHost,
    ) -> *mut c_char {
        host.as_ref()
            .and_then(WindowsBrowserHost::control_copy)
            .and_then(|value| CString::new(value).ok())
            .map(CString::into_raw)
            .unwrap_or(std::ptr::null_mut())
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_windows_control_cut(
        host: *mut WindowsBrowserHost,
    ) -> *mut c_char {
        host.as_mut()
            .and_then(WindowsBrowserHost::control_cut)
            .and_then(|value| CString::new(value).ok())
            .map(CString::into_raw)
            .unwrap_or(std::ptr::null_mut())
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_windows_control_paste(
        host: *mut WindowsBrowserHost,
        text: *const c_char,
    ) -> u8 {
        string_arg(text)
            .and_then(|text| host.as_mut().map(|host| host.control_paste(&text) as u8))
            .unwrap_or(0)
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_windows_caret_tick(
        host: *mut WindowsBrowserHost,
        elapsed_ms: u64,
    ) -> u8 {
        host.as_mut()
            .map(|host| host.advance_caret_blink(elapsed_ms) as u8)
            .unwrap_or(0)
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_windows_ime_candidate_rect(
        host: *mut WindowsBrowserHost,
    ) -> *mut c_char {
        host.as_mut()
            .and_then(WindowsBrowserHost::ime_candidate_rect_json)
            .and_then(|value| CString::new(value).ok())
            .map(CString::into_raw)
            .unwrap_or(std::ptr::null_mut())
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_windows_file_picker_request(
        host: *mut WindowsBrowserHost,
    ) -> *mut c_char {
        host.as_ref()
            .and_then(WindowsBrowserHost::file_picker_request_json)
            .and_then(|value| CString::new(value).ok())
            .map(CString::into_raw)
            .unwrap_or(std::ptr::null_mut())
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_windows_suggestion_state(
        host: *mut WindowsBrowserHost,
    ) -> *mut c_char {
        host.as_ref()
            .and_then(WindowsBrowserHost::suggestion_state_json)
            .and_then(|value| CString::new(value).ok())
            .map(CString::into_raw)
            .unwrap_or(std::ptr::null_mut())
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_windows_live_value_states(
        host: *mut WindowsBrowserHost,
    ) -> *mut c_char {
        host.as_ref()
            .map(WindowsBrowserHost::live_value_states_json)
            .and_then(|value| CString::new(value).ok())
            .map(CString::into_raw)
            .unwrap_or(std::ptr::null_mut())
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_windows_suggestion_query(
        host: *mut WindowsBrowserHost,
        query: *const c_char,
        limit: usize,
    ) -> u8 {
        string_arg(query)
            .and_then(|query| {
                host.as_mut()
                    .map(|host| host.suggestion_query(&query, limit) as u8)
            })
            .unwrap_or(0)
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_windows_suggestion_action(
        host: *mut WindowsBrowserHost,
        name: *const c_char,
        index: usize,
    ) -> u8 {
        string_arg(name)
            .and_then(|name| {
                host.as_mut()
                    .map(|host| host.suggestion_action(&name, index) as u8)
            })
            .unwrap_or(0)
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_windows_control_file(
        host: *mut WindowsBrowserHost,
        key: *const c_char,
        opaque_id: *const c_char,
        name: *const c_char,
        media_type: *const c_char,
        bytes: *const u8,
        length: usize,
        append: u8,
    ) -> u8 {
        if bytes.is_null() && length != 0 {
            return 0;
        }
        let Some(key) = string_arg(key) else {
            return 0;
        };
        let Some(opaque_id) = string_arg(opaque_id) else {
            return 0;
        };
        let Some(name) = string_arg(name) else {
            return 0;
        };
        let payload = if length == 0 {
            Vec::new()
        } else {
            unsafe { std::slice::from_raw_parts(bytes, length) }.to_vec()
        };
        host.as_mut()
            .map(|host| {
                host.control_file_selected(
                    &key,
                    HostFileSelection::new(opaque_id, name, string_arg(media_type), payload),
                    append != 0,
                ) as u8
            })
            .unwrap_or(0)
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_windows_activate_link(
        host: *mut WindowsBrowserHost,
        x: f64,
        y: f64,
    ) -> u8 {
        catch_unwind(AssertUnwindSafe(|| {
            host.as_mut()
                .and_then(|host| host.activate_link(x, y).ok())
                .unwrap_or(false) as u8
        }))
        .unwrap_or(0)
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_windows_take_effect(
        host: *mut WindowsBrowserHost,
    ) -> *mut c_char {
        let Some(host) = host.as_mut() else {
            return std::ptr::null_mut();
        };
        let effect = host.take_host_effect();
        response(host, effect.as_ref(), None)
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_windows_update_hover(
        host: *mut WindowsBrowserHost,
        x: f64,
        y: f64,
    ) -> u8 {
        catch_unwind(AssertUnwindSafe(|| {
            host.as_mut()
                .map(|host| host.update_hover(x, y) as u8)
                .unwrap_or(0)
        }))
        .unwrap_or(0)
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_windows_scroll_metrics(
        host: *mut WindowsBrowserHost,
        offset_y: *mut f64,
        viewport_height: *mut f64,
        content_height: *mut f64,
        max_offset_y: *mut f64,
    ) -> u8 {
        catch_unwind(AssertUnwindSafe(|| {
            let Some(metrics) = host.as_ref().and_then(WindowsBrowserHost::scroll_metrics) else {
                return 0;
            };
            if !offset_y.is_null() {
                *offset_y = metrics.offset_y;
            }
            if !viewport_height.is_null() {
                *viewport_height = metrics.viewport_height;
            }
            if !content_height.is_null() {
                *content_height = metrics.content_height;
            }
            if !max_offset_y.is_null() {
                *max_offset_y = metrics.max_offset_y;
            }
            1
        }))
        .unwrap_or(0)
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_windows_scroll_to(
        host: *mut WindowsBrowserHost,
        offset_y: f64,
    ) -> u8 {
        catch_unwind(AssertUnwindSafe(|| {
            host.as_mut()
                .map(|host| host.scroll_to(offset_y) as u8)
                .unwrap_or(0)
        }))
        .unwrap_or(0)
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_windows_resize(
        host: *mut WindowsBrowserHost,
        width: f64,
        height: f64,
    ) -> u8 {
        catch_unwind(AssertUnwindSafe(|| {
            host.as_mut()
                .map(|host| host.resize(width, height) as u8)
                .unwrap_or(0)
        }))
        .unwrap_or(0)
    }

    /// Render BGRA8 pixels for WinUI's `WriteableBitmap`.
    ///
    /// The required byte count is returned for both probe and copy calls. A
    /// null or undersized output buffer is never written.
    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_windows_render_bgra(
        host: *mut WindowsBrowserHost,
        output: *mut u8,
        capacity: usize,
        width: *mut u32,
        height: *mut u32,
    ) -> usize {
        catch_unwind(AssertUnwindSafe(|| {
            let Some(host) = host.as_ref() else {
                return 0;
            };
            let Some((pixel_width, pixel_height, pixels)) = host.render_bgra() else {
                return 0;
            };
            if !width.is_null() {
                *width = pixel_width;
            }
            if !height.is_null() {
                *height = pixel_height;
            }
            if !output.is_null() && capacity >= pixels.len() {
                std::ptr::copy_nonoverlapping(pixels.as_ptr(), output, pixels.len());
            }
            pixels.len()
        }))
        .unwrap_or(0)
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_windows_string_free(value: *mut c_char) {
        if !value.is_null() {
            drop(CString::from_raw(value));
        }
    }
}

fn finite_positive_or(value: f64, fallback: f64) -> f64 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        fallback.max(1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "windows")]
    use venture_browser_visual_fixtures::{fixture_response, probe_rgba, FIXTURE_PATH};

    fn page(url: &str, title: &str, body: &str) -> BrowserFetchResponse {
        BrowserFetchResponse::new(
            url,
            200,
            Some("text/html; charset=utf-8".to_string()),
            format!("<html><head><title>{title}</title></head><body>{body}</body></html>")
                .into_bytes(),
        )
    }

    #[test]
    fn construction_names_each_step_in_order() {
        let phases = std::cell::RefCell::new(Vec::new());
        WindowsBrowserHost::new_with_fetcher_and_bookmarks_reporting(
            "http://example.test/",
            320.0,
            180.0,
            Box::new(|url: &str| Ok(page(url, "Phases", "<p>text</p>"))),
            Box::new(MemoryBookmarkRepository::default()),
            &|phase| phases.borrow_mut().push(phase.to_string()),
        )
        .expect("initial page loads");

        let phases = phases.into_inner();
        let position = |prefix: &str| {
            phases
                .iter()
                .position(|phase| phase.starts_with(prefix))
                .unwrap_or_else(|| panic!("no {prefix} phase in {phases:?}"))
        };
        let order = [
            "bookmarks-loading",
            "bookmarks-loaded",
            "text-backend-creating",
            "text-backend-created",
            "fetch-started http://example.test/",
            "fetch-finished status=200",
            "first-text-measure-started",
            "first-text-measure-returned",
        ]
        .map(position);
        assert!(order.is_sorted(), "out of order: {phases:?}");
        assert!(position("first-text-shape-started") > position("fetch-finished"));
    }

    #[test]
    fn construction_reports_exactly_this_sequence() {
        let log = Log::default();
        WindowsBrowserHost::new_with_fetcher_and_bookmarks_reporting(
            "http://example.test/",
            320.0,
            180.0,
            Box::new(|url: &str| Ok(page(url, "Phases", "<p>several words of text</p>"))),
            Box::new(MemoryBookmarkRepository::default()),
            &|phase| log.push(phase),
        )
        .expect("initial page loads");

        let body = page(
            "http://example.test/",
            "Phases",
            "<p>several words of text</p>",
        )
        .body
        .len();
        assert_eq!(
            log.take(),
            [
                "bookmarks-loading".to_string(),
                "bookmarks-loaded".to_string(),
                "text-backend-creating".to_string(),
                "text-backend-created".to_string(),
                "fetch-started http://example.test/".to_string(),
                format!("fetch-finished status=200 bytes={body}"),
                "first-text-measure-started".to_string(),
                "first-text-measure-returned".to_string(),
                "first-text-shape-started".to_string(),
                "first-text-shape-returned".to_string(),
            ]
        );
    }

    #[test]
    fn the_constructor_without_a_callback_loads_the_same_page() {
        let host = WindowsBrowserHost::new_with_fetcher_and_bookmarks(
            "http://example.test/",
            320.0,
            180.0,
            Box::new(|url: &str| Ok(page(url, "Quiet", "text"))),
            Box::new(MemoryBookmarkRepository::default()),
        )
        .expect("initial page loads");
        assert_eq!(host.props().page_title, "Quiet");

        let failed = WindowsBrowserHost::new_with_fetcher_and_bookmarks(
            "http://example.test/",
            320.0,
            180.0,
            Box::new(|_: &str| Err("refused".to_string())),
            Box::new(MemoryBookmarkRepository::default()),
        );
        assert!(failed.is_err());
    }

    /// A start URL that the real fetcher rejects before touching the network.
    const UNFETCHABLE: &str = "ftp://example.test/";

    /// A bookmark store that opens and loads without touching the machine.
    fn memory_bookmarks() -> Result<Box<dyn BookmarkRepository>, BookmarkRepositoryError> {
        Ok(Box::new(MemoryBookmarkRepository::default()))
    }

    #[test]
    fn new_fails_on_a_url_it_cannot_fetch() {
        // The store works, so the fetch is the only thing that can fail.
        let result = WindowsBrowserHost::new(UNFETCHABLE, 320.0, 180.0, &memory_bookmarks);

        assert!(matches!(
            result,
            Err(BrowserCommandError::Load(BrowserLoadError::Fetch { .. }))
        ));
    }

    #[test]
    fn new_reporting_names_the_steps_of_the_real_constructor() {
        let log = Log::default();
        let result = WindowsBrowserHost::new_reporting(
            UNFETCHABLE,
            320.0,
            180.0,
            &memory_bookmarks,
            &|phase| log.push(phase),
        );

        assert!(result.is_err());
        assert_eq!(
            log.take(),
            [
                "bookmarks-path-resolving",
                "bookmarks-loading",
                "bookmarks-loaded",
                "text-backend-creating",
                "text-backend-created",
                "fetch-started ftp:",
                "fetch-failed url",
            ]
        );
    }

    #[test]
    fn a_failing_bookmark_store_is_reported_by_kind_without_its_path() {
        let unlocatable = || -> Result<Box<dyn BookmarkRepository>, BookmarkRepositoryError> {
            Err(BookmarkRepositoryError::Corrupt(
                "/home/someone/bookmarks.json: bad".to_string(),
            ))
        };
        let unreadable = || -> Result<Box<dyn BookmarkRepository>, BookmarkRepositoryError> {
            Ok(Box::new(UnreadableBookmarks))
        };
        let cases: [(BookmarkStoreProvider<'_>, &[&str]); 2] = [
            (
                &unlocatable,
                &[
                    "bookmarks-path-resolving",
                    "new-failed: bookmarks-failed corrupt",
                ],
            ),
            (
                &unreadable,
                &[
                    "bookmarks-path-resolving",
                    "bookmarks-loading",
                    "new-failed: bookmarks-failed unavailable",
                ],
            ),
        ];
        for (store, phases) in cases {
            let log = Log::default();
            let report = |phase: &str| log.push(phase);
            let host = construct_reporting(Some(UNFETCHABLE.to_string()), &report, |url| {
                WindowsBrowserHost::new_reporting(url, 320.0, 180.0, store, &report)
            });

            assert!(host.is_none());
            assert_eq!(log.take(), phases);
        }
    }

    /// What a recording callback was told.
    #[derive(Default)]
    struct Log(std::cell::RefCell<Vec<String>>);

    impl Log {
        fn push(&self, phase: &str) {
            self.0.borrow_mut().push(phase.to_string());
        }

        fn take(&self) -> Vec<String> {
            self.0.take()
        }
    }

    #[test]
    fn only_the_first_call_of_a_text_operation_is_reported() {
        let log = Log::default();
        let report = |phase: &str| log.push(phase);
        let first = FirstCall::new("first-thing", &report);

        assert_eq!(first.run(|| 1), 1);
        assert_eq!(first.run(|| 2), 2);
        assert_eq!(log.take(), ["first-thing-started", "first-thing-returned"]);
    }

    struct FakeMeasurer;

    impl TextMeasurer for FakeMeasurer {
        fn measure(&self, text: &str, _: &FontSpec, max_width: Option<f64>) -> MeasureResult {
            MeasureResult {
                width: text.len() as f64,
                height: max_width.unwrap_or(7.0),
                baseline: 3.0,
                line_count: 2,
            }
        }
    }

    struct FakeShaper;

    impl TextShaper for FakeShaper {
        type Handle = &'static str;

        fn shape(
            &self,
            text: &str,
            font: &Self::Handle,
            size: f32,
            _: &ShapeOptions,
        ) -> Result<ShapedText, ShapingError> {
            Err(ShapingError::ShapingFailed(format!("{text} {font} {size}")))
        }

        fn font_ref(&self, font: &Self::Handle) -> String {
            format!("fake:{font}")
        }
    }

    #[test]
    fn text_wrappers_forward_arguments_and_results_unchanged() {
        let log = Log::default();
        let report = |phase: &str| log.push(phase);
        let measurer = ReportingMeasurer {
            inner: FakeMeasurer,
            first: FirstCall::new("measure", &report),
        };
        let font = FontSpec {
            family: String::new(),
            size: 12.0,
            weight: 400,
            italic: false,
            stretch: layout_ir::FontStretch::Normal,
            line_height: 1.0,
        };
        for max_width in [None, Some(40.0)] {
            assert_eq!(
                measurer.measure("abcd", &font, max_width),
                FakeMeasurer.measure("abcd", &font, max_width)
            );
        }
        let shaper = ReportingShaper {
            inner: FakeShaper,
            first: FirstCall::new("shape", &report),
        };
        let options = ShapeOptions::default();
        for _ in 0..2 {
            assert_eq!(
                shaper.shape("ab", &"serif", 9.0, &options),
                Err(ShapingError::ShapingFailed("ab serif 9".to_string()))
            );
        }
        assert_eq!(shaper.font_ref(&"serif"), "fake:serif");
        assert_eq!(
            log.take(),
            [
                "measure-started",
                "measure-returned",
                "shape-started",
                "shape-returned"
            ]
        );
    }

    #[test]
    fn only_the_document_fetch_is_reported_and_all_are_forwarded() {
        let log = Log::default();
        let report = |phase: &str| log.push(phase);
        let inner = |url: &str| Ok(page(url, "Forwarded", "body"));
        for by_request in [false, true] {
            let fetcher = ReportingFetcher {
                inner: &inner,
                report: &report,
                seen: Cell::new(false),
            };
            let document = "http://example.test/";
            let image = "http://tracker.test/pixel?id=secret";
            for url in [document, image] {
                let result = if by_request {
                    fetcher.fetch_request(&BrowserFetchRequest::get(url))
                } else {
                    fetcher.fetch(url)
                };
                assert_eq!(result, inner(url));
            }
            let bytes = inner(document).map(|page| page.body.len()).unwrap_or(0);
            assert_eq!(
                log.take(),
                [
                    "fetch-started http://example.test/".to_string(),
                    format!("fetch-finished status=200 bytes={bytes}"),
                ]
            );
        }
    }

    #[test]
    fn a_pages_subresources_are_never_reported() {
        let log = Log::default();
        WindowsBrowserHost::new_with_fetcher_and_bookmarks_reporting(
            "http://example.test/",
            320.0,
            180.0,
            Box::new(|url: &str| match url {
                "http://example.test/" => Ok(page(
                    url,
                    "Images",
                    "<img src='http://images.test/a.png?who=me' alt='a'>",
                )),
                _ => Err("no such image".to_string()),
            }),
            Box::new(MemoryBookmarkRepository::default()),
            &|phase| log.push(phase),
        )
        .expect("a failed image does not fail the page");

        let log = log.take().join("\n");
        assert_eq!(log.matches("fetch-").count(), 2, "{log}");
        assert!(!log.contains("images.test"), "{log}");
    }

    #[test]
    fn the_reported_url_has_no_credentials_query_or_fragment() {
        for (url, reported) in [
            // Any `@`, wherever it is, leaves only the scheme.
            ("http://user:pass@host.test/a", "http:"),
            ("https://user@host.test", "https:"),
            ("http://user:12/34@host.test/", "http:"),
            ("http://user:1234\\@host/", "http:"),
            ("http://token/more@host.test/", "http:"),
            ("http://host.test/a?mail=a@b.test", "http:"),
            // A host that is followed by something other than a port number.
            ("http://user:pass/a", "http:"),
            ("http://host.test/a?token=1", "http://host.test/a"),
            ("http://host.test/a#part", "http://host.test/a"),
            ("http://host.test?token=1", "http://host.test"),
            ("http://host.test#x/y", "http://host.test"),
            ("HTTP://host.test:8080/a", "http://host.test:8080/a"),
            ("http://[::1]:80/a", "http://[::1]:80/a"),
            ("http://[::1]/a", "http://[::1]/a"),
            // Unclear where the host starts or ends.
            ("http://user:pa?ss@host.test/", "http:"),
            ("http://user:pa/ss@host.test/", "http:"),
            ("http:user:pass@host.test", "http:"),
            ("data:text/html,<p>secret</p>", "data:"),
            ("file:///home/someone/page.html", "file:"),
            ("about:blank", "about:"),
            ("no scheme here", "url-without-scheme"),
            (":nothing", "url-without-scheme"),
            ("not a/scheme:x", "url-without-scheme"),
            ("http://host.test/a\r\nb", "http://host.test/ab"),
        ] {
            assert_eq!(redacted_url(url), reported, "{url}");
        }

        let long = format!("http://host.test/{}", "a".repeat(500));
        assert_eq!(redacted_url(&long), long[..REPORTED_TEXT_LIMIT]);
        let long_scheme = format!("{}:x", "s".repeat(500));
        assert_eq!(redacted_url(&long_scheme).len(), REPORTED_TEXT_LIMIT);
    }

    #[test]
    fn a_fetch_error_is_reported_as_a_kind_only() {
        for (message, kind) in [
            ("TCP error: connect timed out after 30s", "timeout"),
            ("Timeout", "timeout"),
            ("TCP error: DNS resolution failed for 'h': x", "dns"),
            (
                "TCP error: connection refused by 127.0.0.1:1",
                "connection-refused",
            ),
            ("too many redirects", "redirect"),
            ("TCP error: connection reset by peer", "tcp"),
            ("URL error: missing host", "url"),
            ("bad scheme", "url"),
            ("unsupported URL scheme: ftp", "url"),
            ("incomplete HTTP response head", "http-response"),
            ("secret /home/someone", "other"),
        ] {
            assert_eq!(fetch_error_kind(message), kind, "{message}");
        }
    }

    #[test]
    fn a_failure_is_summarised_without_urls_paths_or_messages() {
        let url = "http://user:pass@host.test/?q=1".to_string();
        let message = "C:\\Users\\someone\\bookmarks.json".to_string();
        for (error, summary) in [
            (
                BrowserCommandError::Bookmark(BookmarkRepositoryError::Unavailable(
                    message.clone(),
                )),
                "bookmarks-failed unavailable",
            ),
            (
                BookmarkRepositoryError::Corrupt(message.clone()).into(),
                "bookmarks-failed corrupt",
            ),
            (
                BookmarkRepositoryError::UnsupportedSchema(9).into(),
                "bookmarks-failed unsupported-schema",
            ),
            (
                BrowserLoadError::Fetch {
                    url: url.clone(),
                    message: message.clone(),
                }
                .into(),
                "fetch other",
            ),
            (
                BrowserLoadError::HttpStatus {
                    url: url.clone(),
                    status: 503,
                }
                .into(),
                "http-status 503",
            ),
            (
                BrowserLoadError::UnsupportedMediaType {
                    url: url.clone(),
                    media_type: message.clone(),
                }
                .into(),
                "unsupported-media-type",
            ),
            (
                BrowserLoadError::Parse {
                    url,
                    message: message.clone(),
                }
                .into(),
                "parse",
            ),
            (BrowserLoadError::Form { message }.into(), "form"),
        ] {
            assert_eq!(failure_summary(&error), summary);
        }
    }

    /// A store whose failure message names a file.
    struct UnreadableBookmarks;

    impl BookmarkRepository for UnreadableBookmarks {
        fn load(
            &mut self,
        ) -> Result<venture_browser_core::BookmarkCatalog, BookmarkRepositoryError> {
            Err(BookmarkRepositoryError::Unavailable(
                "/home/someone/bookmarks.json: denied".to_string(),
            ))
        }

        fn save(
            &mut self,
            _: &venture_browser_core::BookmarkCatalog,
        ) -> Result<(), BookmarkRepositoryError> {
            self.load().map(drop)
        }
    }

    #[test]
    fn construction_reports_how_it_ended() {
        let run =
            |start_url: Option<&str>,
             build: &dyn Fn(&str) -> Result<WindowsBrowserHost, BrowserCommandError>| {
                let log = Log::default();
                let host = construct_reporting(
                    start_url.map(str::to_string),
                    &|phase| log.push(phase),
                    build,
                );
                (host.is_some(), log.take())
            };
        let loads = |url: &str| {
            WindowsBrowserHost::new_with_fetcher_and_bookmarks(
                url,
                320.0,
                180.0,
                Box::new(|url: &str| Ok(page(url, "Built", "text"))),
                Box::new(MemoryBookmarkRepository::default()),
            )
        };
        assert_eq!(
            run(Some("http://example.test/"), &loads),
            (true, vec!["new-succeeded".to_string()])
        );
        assert_eq!(
            run(None, &loads),
            (
                false,
                vec!["new-failed: start URL is null or not UTF-8".to_string()]
            )
        );

        let unreadable = |url: &str| {
            WindowsBrowserHost::new_with_fetcher_and_bookmarks(
                url,
                320.0,
                180.0,
                Box::new(|url: &str| Ok(page(url, "Unbuilt", "text"))),
                Box::new(UnreadableBookmarks),
            )
        };
        assert_eq!(
            run(Some("http://example.test/"), &unreadable),
            (
                false,
                vec!["new-failed: bookmarks-failed unavailable".to_string()]
            )
        );
        assert!(UnreadableBookmarks
            .save(&venture_browser_core::BookmarkCatalog::default())
            .is_err());

        assert_eq!(
            run(Some("x"), &|_| panic!("boom")),
            (false, vec!["new-panicked: boom".to_string()])
        );
    }

    #[test]
    fn a_panic_message_is_bounded_and_withheld_if_it_names_a_location() {
        assert_eq!(panic_summary(&"one\ntwo"), "onetwo");
        assert_eq!(panic_summary(&"x".repeat(500)).len(), REPORTED_TEXT_LIMIT);
        assert_eq!(panic_summary(&7_u8), "no panic message");
        for message in ["at /home/someone", "C:\\Users", "data:,x"] {
            assert_eq!(
                panic_summary(&message),
                "message withheld (it names a path or URL)"
            );
        }
    }

    thread_local! {
        static HEARD: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    }

    unsafe extern "C" fn hear(phase: *const std::ffi::c_char) {
        // SAFETY: `call_phase_callback` passes a live NUL-terminated string.
        let phase = unsafe { std::ffi::CStr::from_ptr(phase) };
        HEARD.with_borrow_mut(|heard| heard.push(phase.to_string_lossy().into_owned()));
    }

    #[test]
    fn a_c_callback_receives_each_step_as_a_c_string() {
        // SAFETY: `hear` has the declared ABI and does not unwind.
        unsafe { call_phase_callback(hear, "a\0b") };
        assert_eq!(HEARD.take(), ["a b"]);
    }

    #[test]
    fn construction_names_a_failed_fetch() {
        let phases = std::cell::RefCell::new(Vec::new());
        let result = WindowsBrowserHost::new_with_fetcher_and_bookmarks_reporting(
            "http://example.test/",
            320.0,
            180.0,
            Box::new(|_: &str| Err("refused".to_string())),
            Box::new(MemoryBookmarkRepository::default()),
            &|phase| phases.borrow_mut().push(phase.to_string()),
        );

        assert!(result.is_err());
        assert_eq!(
            phases.into_inner().last().map(String::as_str),
            Some("fetch-failed connection-refused")
        );
    }

    #[test]
    fn generated_chrome_and_content_share_one_browser_session() {
        let fetcher = |url: &str| match url {
            "http://example.test/" => Ok(page(
                url,
                "Home",
                "<a href='http://example.test/next'>Next</a>",
            )),
            "http://example.test/next" => Ok(page(url, "Next", "done")),
            _ => Err(format!("unexpected URL {url}")),
        };
        let mut host = WindowsBrowserHost::new_with_fetcher(
            "http://example.test/",
            320.0,
            180.0,
            Box::new(fetcher),
        )
        .expect("initial page loads");

        assert_eq!(host.props().page_title, "Home");
        let source = host
            .handle_event_with_effect(BrowserChromeEvent::ViewSource)
            .expect("view source succeeds");
        let Some(BrowserHostEffect::OpenAuxiliaryDocument(document)) = source.effect else {
            panic!("view source must request an auxiliary document");
        };
        assert!(document.html.contains("&lt;title&gt;Home&lt;/title&gt;"));
        let source_props = host.props();
        assert!(source_props.view_source_open);
        assert_eq!(
            source_props.view_source_title,
            "Source: http://example.test/"
        );
        assert_eq!(source_props.view_source_address, "http://example.test/");
        assert!(source_props
            .view_source_content
            .contains("<title>Home</title>"));
        let link = host
            .controller
            .session()
            .viewport()
            .unwrap()
            .page()
            .paint
            .links[0]
            .clone();
        assert!(host.update_hover(link.x + link.width / 2.0, link.y + link.height / 2.0));
        assert_eq!(host.props().status_text, "http://example.test/next");
        assert!(!host.update_hover(f64::NAN, f64::NAN));
        assert_eq!(host.props().status_text, "Page source shown");
        assert!(host
            .handle_event(BrowserChromeEvent::ViewSourceClose)
            .expect("source panel closes"));
        assert!(!host.props().view_source_open);
        assert_eq!(host.props().status_text, "Ready");
        host.handle_event(BrowserChromeEvent::AddressChange(
            "http://example.test/next".to_string(),
        ))
        .expect("address draft updates");
        assert!(host
            .handle_event(BrowserChromeEvent::Navigate)
            .expect("navigation succeeds"));
        let props = host.props();
        assert_eq!(props.address, "http://example.test/next");
        assert_eq!(props.page_title, "Next");
        assert!(!props.back_disabled);
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn production_direct2d_bridge_renders_the_real_page_visual_fixture() {
        let origin = "http://venture.test";
        let start_url = format!("{origin}{FIXTURE_PATH}");
        let fetcher = move |url: &str| fixture_response(origin, url);
        let mut host =
            WindowsBrowserHost::new_with_fetcher(&start_url, 240.0, 120.0, Box::new(fetcher))
                .expect("visual fixture loads through the production Direct2D bridge");
        let metrics = host.scroll_metrics().expect("fixture should scroll");
        let mut saw_link = false;
        let mut saw_image = false;
        let mut offset = 0.0;
        loop {
            host.scroll_to(offset);
            let scene = host
                .controller
                .session()
                .viewport()
                .unwrap()
                .viewport_scene();
            let pixels = paint_vm_direct2d::render(&scene);
            let probe = probe_rgba(pixels.width, pixels.height, &pixels.data)
                .expect("valid Direct2D RGBA frame");
            saw_link |= probe.blue_pixels > 0;
            saw_image |= probe.magenta_pixels > 0 && probe.cyan_pixels > 0;
            if offset >= metrics.max_offset_y {
                break;
            }
            offset = (offset + 48.0).min(metrics.max_offset_y);
        }
        assert!(saw_link, "Direct2D frames lost wrapped-link paint");
        assert!(saw_image, "Direct2D frames lost decoded image paint");
    }

    #[test]
    fn semantic_keyboard_scroll_commands_drive_the_windows_session() {
        let body = (0..80)
            .map(|index| format!("<p>Keyboard Venture paragraph {index}</p>"))
            .collect::<String>();
        let fetcher = move |url: &str| match url {
            "http://example.test/" => Ok(page(url, "Keyboard", &body)),
            _ => Err(format!("unexpected URL {url}")),
        };
        let mut host = WindowsBrowserHost::new_with_fetcher(
            "http://example.test/",
            320.0,
            180.0,
            Box::new(fetcher),
        )
        .expect("initial page loads");

        assert!(host.scroll_command(BrowserScrollCommand::LineDown));
        assert!(host.scroll_command(BrowserScrollCommand::DocumentEnd));
        assert!(host.scroll_command(BrowserScrollCommand::DocumentStart));
        assert!(!host.scroll_command(BrowserScrollCommand::DocumentStart));
    }

    #[test]
    fn native_control_input_routes_through_retained_editor_state() {
        let fetcher = |url: &str| match url {
            "http://example.test/" => Ok(page(
                url,
                "Controls",
                "<input id='q' value='venture'><button>Go</button>",
            )),
            _ => Err(format!("unexpected URL {url}")),
        };
        let mut host = WindowsBrowserHost::new_with_fetcher(
            "http://example.test/",
            320.0,
            180.0,
            Box::new(fetcher),
        )
        .expect("initial page loads");
        let input = host
            .controller
            .session()
            .viewport()
            .unwrap()
            .page()
            .paint
            .controls[0]
            .clone();

        assert!(host.activate_link(input.x + 1.0, input.y + 1.0).unwrap());
        assert!(host.control_key_down(ControlKey::Home, false).unwrap());
        assert!(host.control_text_input("native-"));
        assert_eq!(
            host.controller.session().controls().controls()[0].value,
            "native-venture"
        );
        assert!(host.control_key_down(ControlKey::Home, false).unwrap());
        assert!(host.control_key_down(ControlKey::ArrowRight, true).unwrap());
        assert_eq!(host.control_copy().as_deref(), Some("n"));
        assert_eq!(host.control_cut().as_deref(), Some("n"));
        assert!(host.control_paste("N"));
        assert_eq!(
            host.controller.session().controls().controls()[0].value,
            "Native-venture"
        );
    }

    #[test]
    fn native_resize_reflows_without_refetching_the_document() {
        use std::cell::Cell;
        use std::rc::Rc;

        let fetches = Rc::new(Cell::new(0usize));
        let observed_fetches = Rc::clone(&fetches);
        let body = (0..40)
            .map(|index| format!("<p>Resizable Venture paragraph {index} wraps.</p>"))
            .collect::<String>();
        let fetcher = move |url: &str| {
            observed_fetches.set(observed_fetches.get() + 1);
            match url {
                "http://example.test/" => Ok(page(url, "Resize", &body)),
                _ => Err(format!("unexpected URL {url}")),
            }
        };
        let mut host = WindowsBrowserHost::new_with_fetcher(
            "http://example.test/",
            320.0,
            180.0,
            Box::new(fetcher),
        )
        .expect("initial page loads");

        let metrics = host
            .scroll_metrics()
            .expect("scroll metrics should project");
        assert!(metrics.max_offset_y > 0.0);
        assert!(host.scroll_to(metrics.max_offset_y / 2.0));
        assert_eq!(
            host.scroll_metrics().unwrap().offset_y,
            metrics.max_offset_y / 2.0
        );

        assert_eq!(
            host.controller
                .session()
                .viewport()
                .unwrap()
                .viewport_scene()
                .width,
            320.0
        );
        assert!(host.resize(144.0, 96.0));
        let viewport = host
            .controller
            .session()
            .viewport()
            .expect("viewport remains loaded");
        assert_eq!(viewport.viewport_scene().width, 144.0);
        assert_eq!(viewport.viewport_scene().height, 96.0);
        assert_eq!(fetches.get(), 1, "resize must not refetch page HTML");
        assert!(!host.resize(144.0, 96.0));
    }
}

//! Backend-neutral Cairo page-content bridge for Venture's generated shells.
//!
//! Platform adapters own no browser behavior. Navigation, chrome projection,
//! scrolling, hover, link activation, and retained-page reflow all delegate to
//! `venture-browser-core::BrowserHostController`; this crate composes the
//! shared page pipeline and exposes one Cairo-rendered RGBA session through
//! thin Qt, Flutter, and Compose compatibility ABIs.

use browser_bookmarks_file::{default_bookmark_path, FileBookmarkRepository};
use html_to_layout::mosaic_html_theme;
use layout_text_measure_native::NativeMeasurer;
use text_native::{NativeMetrics, NativeResolver, NativeShaper};
use venture_browser_core::{
    browser_bridge_response_json, BookmarkRepository, BrowserChromeEvent, BrowserChromeProps,
    BrowserCommandError, BrowserFetchRequest, BrowserFetchResponse, BrowserHostController,
    BrowserHostEffect, BrowserHostEventOutcome, BrowserLoadError, BrowserNavigation,
    BrowserNavigationUpdate, BrowserPagePipeline, BrowserResourceFetcher, BrowserScrollCommand,
    BrowserScrollMetrics, BrowserSession, BrowserSubresourceCompletion, BrowserSubresourceUpdate,
    ControlKey, ControlSuggestionPickerAction, HostFileSelection, HttpBrowserFetcher,
    MemoryBookmarkRepository,
};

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

struct OwnedFetcher(Box<dyn BrowserResourceFetcher>);

impl BrowserResourceFetcher for OwnedFetcher {
    fn fetch(&self, url: &str) -> Result<BrowserFetchResponse, String> {
        self.0.fetch(url)
    }

    fn fetch_request(&self, request: &BrowserFetchRequest) -> Result<BrowserFetchResponse, String> {
        self.0.fetch_request(request)
    }
}

/// One browser session shared by generated Mosaic chrome and native surfaces.
pub struct CairoBrowserHost {
    controller: BrowserHostController,
    bookmarks: Box<dyn BookmarkRepository>,
    fetcher: OwnedFetcher,
    width: f64,
    height: f64,
}

impl CairoBrowserHost {
    pub fn new(start_url: &str, width: f64, height: f64) -> Result<Self, BrowserCommandError> {
        let path = default_bookmark_path()?;
        Self::new_with_fetcher_and_bookmarks(
            start_url,
            width,
            height,
            Box::new(HttpBrowserFetcher::default()),
            Box::new(FileBookmarkRepository::new(path)),
        )
    }

    pub fn new_with_fetcher(
        start_url: &str,
        width: f64,
        height: f64,
        fetcher: Box<dyn BrowserResourceFetcher>,
    ) -> Result<Self, BrowserLoadError> {
        let width = finite_positive_or(width, DEFAULT_VIEWPORT_WIDTH);
        let height = finite_positive_or(height, DEFAULT_VIEWPORT_HEIGHT);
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
        mut bookmarks: Box<dyn BookmarkRepository>,
    ) -> Result<Self, BrowserCommandError> {
        let width = finite_positive_or(width, DEFAULT_VIEWPORT_WIDTH);
        let height = finite_positive_or(height, DEFAULT_VIEWPORT_HEIGHT);
        let fetcher = OwnedFetcher(fetcher);
        let catalog = bookmarks.load()?;
        let mut session = BrowserSession::new(start_url, height);
        execute_navigation(
            &mut session,
            BrowserNavigation::Navigate(start_url.to_string()),
            width,
            height,
            &fetcher,
        )?;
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

    pub fn take_host_effect(&mut self) -> Option<BrowserHostEffect> {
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

    pub fn render_rgba(&self) -> Result<(u32, u32, Vec<u8>), String> {
        let scene = self
            .controller
            .session()
            .viewport()
            .ok_or_else(|| "Venture browser has no retained viewport".to_string())?
            .viewport_scene();
        let pixels = paint_vm_cairo::render(&scene).map_err(|error| format!("{error:?}"))?;
        Ok((pixels.width, pixels.height, pixels.data))
    }
}

/// Compatibility name retained for the thin Qt adapter crate and C ABI.
pub type QtBrowserHost = CairoBrowserHost;

mod ffi {
    use super::*;
    use std::ffi::{c_char, CStr, CString};
    use std::panic::{catch_unwind, AssertUnwindSafe};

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
        host: &CairoBrowserHost,
        effect: Option<&BrowserHostEffect>,
        error: Option<&str>,
    ) -> *mut c_char {
        let value = browser_bridge_response_json(&host.props(), effect, error);
        CString::new(value)
            .expect("JSON response contains no NUL")
            .into_raw()
    }

    #[no_mangle]
    pub extern "C" fn venture_browser_qt_new(
        start_url: *const c_char,
        width: f64,
        height: f64,
    ) -> *mut CairoBrowserHost {
        let Some(start_url) = string_arg(start_url) else {
            return std::ptr::null_mut();
        };
        match catch_unwind(|| CairoBrowserHost::new(&start_url, width, height)) {
            Ok(Ok(host)) => Box::into_raw(Box::new(host)),
            Ok(Err(error)) => {
                eprintln!("Venture browser startup failed: {error}");
                std::ptr::null_mut()
            }
            Err(_) => std::ptr::null_mut(),
        }
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_qt_free(host: *mut CairoBrowserHost) {
        if !host.is_null() {
            drop(Box::from_raw(host));
        }
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_qt_apply_props(
        host: *mut CairoBrowserHost,
    ) -> *mut c_char {
        host.as_ref()
            .map(|host| response(host, None, None))
            .unwrap_or(std::ptr::null_mut())
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_qt_handle_event(
        host: *mut CairoBrowserHost,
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
    pub unsafe extern "C" fn venture_browser_qt_scroll(
        host: *mut CairoBrowserHost,
        delta_y: f64,
    ) -> u8 {
        host.as_mut()
            .map(|host| host.scroll_by(delta_y) as u8)
            .unwrap_or(0)
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_qt_scroll_command(
        host: *mut CairoBrowserHost,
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
    pub unsafe extern "C" fn venture_browser_qt_control_key(
        host: *mut CairoBrowserHost,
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
    pub unsafe extern "C" fn venture_browser_qt_access_key(
        host: *mut CairoBrowserHost,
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
    pub unsafe extern "C" fn venture_browser_qt_control_text(
        host: *mut CairoBrowserHost,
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
    pub unsafe extern "C" fn venture_browser_qt_control_copy(
        host: *mut CairoBrowserHost,
    ) -> *mut c_char {
        host.as_ref()
            .and_then(CairoBrowserHost::control_copy)
            .and_then(|value| CString::new(value).ok())
            .map(CString::into_raw)
            .unwrap_or(std::ptr::null_mut())
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_qt_control_cut(
        host: *mut CairoBrowserHost,
    ) -> *mut c_char {
        host.as_mut()
            .and_then(CairoBrowserHost::control_cut)
            .and_then(|value| CString::new(value).ok())
            .map(CString::into_raw)
            .unwrap_or(std::ptr::null_mut())
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_qt_control_paste(
        host: *mut CairoBrowserHost,
        text: *const c_char,
    ) -> u8 {
        string_arg(text)
            .and_then(|text| host.as_mut().map(|host| host.control_paste(&text) as u8))
            .unwrap_or(0)
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_qt_caret_tick(
        host: *mut CairoBrowserHost,
        elapsed_ms: u64,
    ) -> u8 {
        host.as_mut()
            .map(|host| host.advance_caret_blink(elapsed_ms) as u8)
            .unwrap_or(0)
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_qt_ime_candidate_rect(
        host: *mut CairoBrowserHost,
    ) -> *mut c_char {
        host.as_mut()
            .and_then(CairoBrowserHost::ime_candidate_rect_json)
            .and_then(|value| CString::new(value).ok())
            .map(CString::into_raw)
            .unwrap_or(std::ptr::null_mut())
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_qt_file_picker_request(
        host: *mut CairoBrowserHost,
    ) -> *mut c_char {
        host.as_ref()
            .and_then(CairoBrowserHost::file_picker_request_json)
            .and_then(|value| CString::new(value).ok())
            .map(CString::into_raw)
            .unwrap_or(std::ptr::null_mut())
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_qt_suggestion_state(
        host: *mut CairoBrowserHost,
    ) -> *mut c_char {
        host.as_ref()
            .and_then(CairoBrowserHost::suggestion_state_json)
            .and_then(|value| CString::new(value).ok())
            .map(CString::into_raw)
            .unwrap_or(std::ptr::null_mut())
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_qt_live_value_states(
        host: *mut CairoBrowserHost,
    ) -> *mut c_char {
        host.as_ref()
            .map(CairoBrowserHost::live_value_states_json)
            .and_then(|value| CString::new(value).ok())
            .map(CString::into_raw)
            .unwrap_or(std::ptr::null_mut())
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_qt_suggestion_query(
        host: *mut CairoBrowserHost,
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
    pub unsafe extern "C" fn venture_browser_qt_suggestion_action(
        host: *mut CairoBrowserHost,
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
    pub unsafe extern "C" fn venture_browser_qt_control_file(
        host: *mut CairoBrowserHost,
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
    pub unsafe extern "C" fn venture_browser_qt_activate_link(
        host: *mut CairoBrowserHost,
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
    pub unsafe extern "C" fn venture_browser_qt_take_effect(
        host: *mut CairoBrowserHost,
    ) -> *mut c_char {
        let Some(host) = host.as_mut() else {
            return std::ptr::null_mut();
        };
        let effect = host.take_host_effect();
        response(host, effect.as_ref(), None)
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_qt_update_hover(
        host: *mut CairoBrowserHost,
        x: f64,
        y: f64,
    ) -> u8 {
        host.as_mut()
            .map(|host| host.update_hover(x, y) as u8)
            .unwrap_or(0)
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_qt_scroll_metrics(
        host: *mut CairoBrowserHost,
        offset_y: *mut f64,
        viewport_height: *mut f64,
        content_height: *mut f64,
        max_offset_y: *mut f64,
    ) -> u8 {
        let Some(metrics) = host.as_ref().and_then(CairoBrowserHost::scroll_metrics) else {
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
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_qt_scroll_to(
        host: *mut CairoBrowserHost,
        offset_y: f64,
    ) -> u8 {
        host.as_mut()
            .map(|host| host.scroll_to(offset_y) as u8)
            .unwrap_or(0)
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_qt_resize(
        host: *mut CairoBrowserHost,
        width: f64,
        height: f64,
    ) -> u8 {
        host.as_mut()
            .map(|host| host.resize(width, height) as u8)
            .unwrap_or(0)
    }

    /// Render RGBA8 pixels for a Qt `QImage::Format_RGBA8888` surface.
    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_qt_render_rgba(
        host: *mut CairoBrowserHost,
        output: *mut u8,
        capacity: usize,
        width: *mut u32,
        height: *mut u32,
    ) -> usize {
        catch_unwind(AssertUnwindSafe(|| {
            let Some(host) = host.as_ref() else {
                return 0;
            };
            let Ok((pixel_width, pixel_height, pixels)) = host.render_rgba() else {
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
    pub unsafe extern "C" fn venture_browser_qt_string_free(value: *mut c_char) {
        if !value.is_null() {
            drop(CString::from_raw(value));
        }
    }

    // Flutter and Qt both consume the same Cairo RGBA bridge. Keep a
    // backend-named ABI for each generated host while sharing the exact Rust
    // browser implementation above.
    #[no_mangle]
    pub extern "C" fn venture_browser_flutter_new(
        start_url: *const c_char,
        width: f64,
        height: f64,
    ) -> *mut CairoBrowserHost {
        venture_browser_qt_new(start_url, width, height)
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_flutter_free(host: *mut CairoBrowserHost) {
        unsafe { venture_browser_qt_free(host) }
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_flutter_apply_props(
        host: *mut CairoBrowserHost,
    ) -> *mut c_char {
        unsafe { venture_browser_qt_apply_props(host) }
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_flutter_handle_event(
        host: *mut CairoBrowserHost,
        name: *const c_char,
        value: *const c_char,
    ) -> *mut c_char {
        unsafe { venture_browser_qt_handle_event(host, name, value) }
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_flutter_scroll(
        host: *mut CairoBrowserHost,
        delta_y: f64,
    ) -> u8 {
        unsafe { venture_browser_qt_scroll(host, delta_y) }
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_flutter_control_key(
        host: *mut CairoBrowserHost,
        name: *const c_char,
        shift: u8,
    ) -> u8 {
        unsafe { venture_browser_qt_control_key(host, name, shift) }
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_flutter_access_key(
        host: *mut CairoBrowserHost,
        character: *const c_char,
    ) -> u8 {
        unsafe { venture_browser_qt_access_key(host, character) }
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_flutter_control_text(
        host: *mut CairoBrowserHost,
        text: *const c_char,
    ) -> u8 {
        unsafe { venture_browser_qt_control_text(host, text) }
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_flutter_control_copy(
        host: *mut CairoBrowserHost,
    ) -> *mut c_char {
        unsafe { venture_browser_qt_control_copy(host) }
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_flutter_control_cut(
        host: *mut CairoBrowserHost,
    ) -> *mut c_char {
        unsafe { venture_browser_qt_control_cut(host) }
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_flutter_control_paste(
        host: *mut CairoBrowserHost,
        text: *const c_char,
    ) -> u8 {
        unsafe { venture_browser_qt_control_paste(host, text) }
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_flutter_caret_tick(
        host: *mut CairoBrowserHost,
        elapsed_ms: u64,
    ) -> u8 {
        unsafe { venture_browser_qt_caret_tick(host, elapsed_ms) }
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_flutter_ime_candidate_rect(
        host: *mut CairoBrowserHost,
    ) -> *mut c_char {
        unsafe { venture_browser_qt_ime_candidate_rect(host) }
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_flutter_file_picker_request(
        host: *mut CairoBrowserHost,
    ) -> *mut c_char {
        unsafe { venture_browser_qt_file_picker_request(host) }
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_flutter_suggestion_state(
        host: *mut CairoBrowserHost,
    ) -> *mut c_char {
        unsafe { venture_browser_qt_suggestion_state(host) }
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_flutter_live_value_states(
        host: *mut CairoBrowserHost,
    ) -> *mut c_char {
        unsafe { venture_browser_qt_live_value_states(host) }
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_flutter_suggestion_query(
        host: *mut CairoBrowserHost,
        query: *const c_char,
        limit: usize,
    ) -> u8 {
        unsafe { venture_browser_qt_suggestion_query(host, query, limit) }
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_flutter_suggestion_action(
        host: *mut CairoBrowserHost,
        name: *const c_char,
        index: usize,
    ) -> u8 {
        unsafe { venture_browser_qt_suggestion_action(host, name, index) }
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_flutter_control_file(
        host: *mut CairoBrowserHost,
        key: *const c_char,
        opaque_id: *const c_char,
        name: *const c_char,
        media_type: *const c_char,
        bytes: *const u8,
        length: usize,
        append: u8,
    ) -> u8 {
        unsafe {
            venture_browser_qt_control_file(
                host, key, opaque_id, name, media_type, bytes, length, append,
            )
        }
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_flutter_activate_link(
        host: *mut CairoBrowserHost,
        x: f64,
        y: f64,
    ) -> u8 {
        unsafe { venture_browser_qt_activate_link(host, x, y) }
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_flutter_take_effect(
        host: *mut CairoBrowserHost,
    ) -> *mut c_char {
        unsafe { venture_browser_qt_take_effect(host) }
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_flutter_update_hover(
        host: *mut CairoBrowserHost,
        x: f64,
        y: f64,
    ) -> u8 {
        unsafe { venture_browser_qt_update_hover(host, x, y) }
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_flutter_scroll_metrics(
        host: *mut CairoBrowserHost,
        offset_y: *mut f64,
        viewport_height: *mut f64,
        content_height: *mut f64,
        max_offset_y: *mut f64,
    ) -> u8 {
        unsafe {
            venture_browser_qt_scroll_metrics(
                host,
                offset_y,
                viewport_height,
                content_height,
                max_offset_y,
            )
        }
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_flutter_resize(
        host: *mut CairoBrowserHost,
        width: f64,
        height: f64,
    ) -> u8 {
        unsafe { venture_browser_qt_resize(host, width, height) }
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_flutter_render_rgba(
        host: *mut CairoBrowserHost,
        output: *mut u8,
        capacity: usize,
        width: *mut u32,
        height: *mut u32,
    ) -> usize {
        unsafe { venture_browser_qt_render_rgba(host, output, capacity, width, height) }
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_flutter_string_free(value: *mut c_char) {
        unsafe { venture_browser_qt_string_free(value) }
    }

    // Compose Desktop uses JNA, whose primitive `Long` mapping is stable across
    // the supported 64-bit desktop targets. Keep the capacity/result width
    // explicit at this ABI boundary instead of exposing Rust's platform-sized
    // `usize` to Kotlin.
    #[no_mangle]
    pub extern "C" fn venture_browser_compose_new(
        start_url: *const c_char,
        width: f64,
        height: f64,
    ) -> *mut CairoBrowserHost {
        venture_browser_qt_new(start_url, width, height)
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_compose_free(host: *mut CairoBrowserHost) {
        unsafe { venture_browser_qt_free(host) }
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_compose_apply_props(
        host: *mut CairoBrowserHost,
    ) -> *mut c_char {
        unsafe { venture_browser_qt_apply_props(host) }
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_compose_handle_event(
        host: *mut CairoBrowserHost,
        name: *const c_char,
        value: *const c_char,
    ) -> *mut c_char {
        unsafe { venture_browser_qt_handle_event(host, name, value) }
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_compose_scroll(
        host: *mut CairoBrowserHost,
        delta_y: f64,
    ) -> u8 {
        unsafe { venture_browser_qt_scroll(host, delta_y) }
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_compose_control_key(
        host: *mut CairoBrowserHost,
        name: *const c_char,
        shift: u8,
    ) -> u8 {
        unsafe { venture_browser_qt_control_key(host, name, shift) }
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_compose_access_key(
        host: *mut CairoBrowserHost,
        character: *const c_char,
    ) -> u8 {
        unsafe { venture_browser_qt_access_key(host, character) }
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_compose_control_text(
        host: *mut CairoBrowserHost,
        text: *const c_char,
    ) -> u8 {
        unsafe { venture_browser_qt_control_text(host, text) }
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_compose_control_copy(
        host: *mut CairoBrowserHost,
    ) -> *mut c_char {
        unsafe { venture_browser_qt_control_copy(host) }
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_compose_control_cut(
        host: *mut CairoBrowserHost,
    ) -> *mut c_char {
        unsafe { venture_browser_qt_control_cut(host) }
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_compose_control_paste(
        host: *mut CairoBrowserHost,
        text: *const c_char,
    ) -> u8 {
        unsafe { venture_browser_qt_control_paste(host, text) }
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_compose_caret_tick(
        host: *mut CairoBrowserHost,
        elapsed_ms: u64,
    ) -> u8 {
        unsafe { venture_browser_qt_caret_tick(host, elapsed_ms) }
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_compose_ime_candidate_rect(
        host: *mut CairoBrowserHost,
    ) -> *mut c_char {
        unsafe { venture_browser_qt_ime_candidate_rect(host) }
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_compose_file_picker_request(
        host: *mut CairoBrowserHost,
    ) -> *mut c_char {
        unsafe { venture_browser_qt_file_picker_request(host) }
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_compose_suggestion_state(
        host: *mut CairoBrowserHost,
    ) -> *mut c_char {
        unsafe { venture_browser_qt_suggestion_state(host) }
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_compose_live_value_states(
        host: *mut CairoBrowserHost,
    ) -> *mut c_char {
        unsafe { venture_browser_qt_live_value_states(host) }
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_compose_suggestion_query(
        host: *mut CairoBrowserHost,
        query: *const c_char,
        limit: usize,
    ) -> u8 {
        unsafe { venture_browser_qt_suggestion_query(host, query, limit) }
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_compose_suggestion_action(
        host: *mut CairoBrowserHost,
        name: *const c_char,
        index: usize,
    ) -> u8 {
        unsafe { venture_browser_qt_suggestion_action(host, name, index) }
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_compose_control_file(
        host: *mut CairoBrowserHost,
        key: *const c_char,
        opaque_id: *const c_char,
        name: *const c_char,
        media_type: *const c_char,
        bytes: *const u8,
        length: usize,
        append: u8,
    ) -> u8 {
        unsafe {
            venture_browser_qt_control_file(
                host, key, opaque_id, name, media_type, bytes, length, append,
            )
        }
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_compose_activate_link(
        host: *mut CairoBrowserHost,
        x: f64,
        y: f64,
    ) -> u8 {
        unsafe { venture_browser_qt_activate_link(host, x, y) }
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_compose_take_effect(
        host: *mut CairoBrowserHost,
    ) -> *mut c_char {
        unsafe { venture_browser_qt_take_effect(host) }
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_compose_update_hover(
        host: *mut CairoBrowserHost,
        x: f64,
        y: f64,
    ) -> u8 {
        unsafe { venture_browser_qt_update_hover(host, x, y) }
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_compose_scroll_metrics(
        host: *mut CairoBrowserHost,
        offset_y: *mut f64,
        viewport_height: *mut f64,
        content_height: *mut f64,
        max_offset_y: *mut f64,
    ) -> u8 {
        unsafe {
            venture_browser_qt_scroll_metrics(
                host,
                offset_y,
                viewport_height,
                content_height,
                max_offset_y,
            )
        }
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_compose_resize(
        host: *mut CairoBrowserHost,
        width: f64,
        height: f64,
    ) -> u8 {
        unsafe { venture_browser_qt_resize(host, width, height) }
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_compose_render_rgba(
        host: *mut CairoBrowserHost,
        output: *mut u8,
        capacity: u64,
        width: *mut u32,
        height: *mut u32,
    ) -> u64 {
        let Ok(capacity) = usize::try_from(capacity) else {
            return 0;
        };
        let written =
            unsafe { venture_browser_qt_render_rgba(host, output, capacity, width, height) };
        u64::try_from(written).unwrap_or(0)
    }

    #[no_mangle]
    pub unsafe extern "C" fn venture_browser_compose_string_free(value: *mut c_char) {
        unsafe { venture_browser_qt_string_free(value) }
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
    use std::cell::RefCell;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};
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

    #[cfg(target_os = "linux")]
    #[test]
    fn pinned_cern_page_runs_through_venture_cairo_with_readable_links_and_scroll() {
        use text_native::text_interfaces::{FontQuery, FontResolver, ShapeOptions, TextShaper};
        const HISTORICAL_CERN_URL: &str = "http://info.cern.ch/hypertext/WWW/TheProject.html";
        const HISTORICAL_CERN_SOURCE: &[u8] =
            include_bytes!("../tests/fixtures/cern-theproject-2013.txt");

        let fetcher = |requested_url: &str| {
            if requested_url != HISTORICAL_CERN_URL {
                return Err(format!("unexpected URL {requested_url}"));
            }
            Ok(BrowserFetchResponse::new(
                HISTORICAL_CERN_URL,
                200,
                Some("text/html; charset=us-ascii".to_string()),
                HISTORICAL_CERN_SOURCE.to_vec(),
            ))
        };
        let mut host = CairoBrowserHost::new_with_fetcher(
            HISTORICAL_CERN_URL,
            800.0,
            600.0,
            Box::new(fetcher),
        )
        .expect("pinned historical page loads");

        assert_eq!(HISTORICAL_CERN_SOURCE.len(), 2_217);
        assert!(HISTORICAL_CERN_SOURCE.is_ascii());
        assert_eq!(host.props().address, HISTORICAL_CERN_URL);
        assert_eq!(host.props().page_title, "The World Wide Web project");
        let page = host
            .controller
            .session()
            .viewport()
            .expect("Venture retains the page")
            .page();
        assert_eq!(page.status, 200);
        assert_eq!(
            page.document.title.as_deref(),
            Some("The World Wide Web project")
        );
        let normalized_body_text = page
            .document
            .body_text
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        assert!(normalized_body_text.contains("wide-area hypermedia"));
        assert!(page
            .document
            .headings
            .iter()
            .any(|heading| heading.text == "World Wide Web"));
        const EXPECTED_HREFS: [&str; 25] = [
            "WhatIs.html",
            "Summary.html",
            "Administration/Mailing/Overview.html",
            "Policy.html",
            "News/9211.html",
            "FAQ/List.html",
            "../DataSources/Top.html",
            "../DataSources/bySubject/Overview.html",
            "../DataSources/WWW/Servers.html",
            "Help.html",
            "Status.html",
            "LineMode/Browser.html",
            "Status.html#35",
            "NeXT/WorldWideWeb.html",
            "Daemon/Overview.html",
            "Tools/Overview.html",
            "MailRobot/Overview.html",
            "Status.html#57",
            "Technical.html",
            "Bibliography.html",
            "People.html",
            "History.html",
            "Helping.html",
            "../README.html",
            "LineMode/Defaults/Distribution.html",
        ];
        const EXPECTED_TARGETS: [&str; 25] = [
            "http://info.cern.ch/hypertext/WWW/WhatIs.html",
            "http://info.cern.ch/hypertext/WWW/Summary.html",
            "http://info.cern.ch/hypertext/WWW/Administration/Mailing/Overview.html",
            "http://info.cern.ch/hypertext/WWW/Policy.html",
            "http://info.cern.ch/hypertext/WWW/News/9211.html",
            "http://info.cern.ch/hypertext/WWW/FAQ/List.html",
            "http://info.cern.ch/hypertext/DataSources/Top.html",
            "http://info.cern.ch/hypertext/DataSources/bySubject/Overview.html",
            "http://info.cern.ch/hypertext/DataSources/WWW/Servers.html",
            "http://info.cern.ch/hypertext/WWW/Help.html",
            "http://info.cern.ch/hypertext/WWW/Status.html",
            "http://info.cern.ch/hypertext/WWW/LineMode/Browser.html",
            "http://info.cern.ch/hypertext/WWW/Status.html#35",
            "http://info.cern.ch/hypertext/WWW/NeXT/WorldWideWeb.html",
            "http://info.cern.ch/hypertext/WWW/Daemon/Overview.html",
            "http://info.cern.ch/hypertext/WWW/Tools/Overview.html",
            "http://info.cern.ch/hypertext/WWW/MailRobot/Overview.html",
            "http://info.cern.ch/hypertext/WWW/Status.html#57",
            "http://info.cern.ch/hypertext/WWW/Technical.html",
            "http://info.cern.ch/hypertext/WWW/Bibliography.html",
            "http://info.cern.ch/hypertext/WWW/People.html",
            "http://info.cern.ch/hypertext/WWW/History.html",
            "http://info.cern.ch/hypertext/WWW/Helping.html",
            "http://info.cern.ch/hypertext/README.html",
            "http://info.cern.ch/hypertext/WWW/LineMode/Defaults/Distribution.html",
        ];
        assert_eq!(page.document.links.len(), EXPECTED_HREFS.len());
        assert_eq!(
            page.document
                .links
                .iter()
                .map(|link| link.href.as_deref().unwrap_or(""))
                .collect::<Vec<_>>(),
            EXPECTED_HREFS
        );
        assert!(page.paint.links.iter().all(|link| {
            link.width > 0.0 && link.height > 0.0 && link.accessible_name.is_some()
        }));
        for (href, target) in EXPECTED_HREFS.iter().zip(EXPECTED_TARGETS) {
            let expected_occurrences = EXPECTED_HREFS.iter().filter(|item| *item == href).count();
            let hit_regions = page
                .paint
                .links
                .iter()
                .filter(|region| region.url == target)
                .count();
            assert!(
                hit_regions >= expected_occurrences,
                "expected at least {expected_occurrences} positive hit region(s) for {target}, got {hit_regions}"
            );
        }
        let first_link = page
            .paint
            .links
            .iter()
            .find(|link| link.url.ends_with("/WhatIs.html"))
            .expect("the first hypermedia anchor should have a target");
        let theme = mosaic_html_theme();
        let font = NativeResolver::new()
            .resolve(&FontQuery::named("Times New Roman"))
            .expect("resolve the page's requested serif face");
        let shaper = NativeShaper::new();
        let prefix = "The WorldWideWeb (W3) is a wide-area";
        let prefix_width = shaper
            .shape(
                prefix,
                &font,
                theme.body_font.size as f32,
                &ShapeOptions::default(),
            )
            .expect("measure preceding inline text")
            .total_advance();
        let space = shaper
            .shape(
                " ",
                &font,
                theme.body_font.size as f32,
                &ShapeOptions::default(),
            )
            .expect("map ASCII space to a Cairo glyph")
            .runs[0]
            .glyphs[0];
        let expected_anchor_x = theme.page_padding + f64::from(prefix_width);
        assert!(
            (first_link.x - expected_anchor_x).abs() < 1.5,
            "anchor hit region begins at {} but its leading space starts at {expected_anchor_x}",
            first_link.x
        );
        fn collect_glyph_runs<'a>(
            instructions: &'a [paint_instructions::PaintInstruction],
            output: &mut Vec<&'a paint_instructions::PaintGlyphRun>,
        ) {
            for instruction in instructions {
                match instruction {
                    paint_instructions::PaintInstruction::GlyphRun(run) => output.push(run),
                    paint_instructions::PaintInstruction::Group(group) => {
                        collect_glyph_runs(&group.children, output)
                    }
                    paint_instructions::PaintInstruction::Layer(layer) => {
                        collect_glyph_runs(&layer.children, output)
                    }
                    paint_instructions::PaintInstruction::Clip(clip) => {
                        collect_glyph_runs(&clip.children, output)
                    }
                    _ => {}
                }
            }
        }
        let mut glyph_runs = Vec::new();
        collect_glyph_runs(&page.paint.scene.instructions, &mut glyph_runs);
        let first_anchor_run = glyph_runs
            .into_iter()
            .find(|run| {
                run.glyphs.first().is_some_and(|glyph| {
                    glyph.glyph_id == space.glyph_id && (glyph.x - expected_anchor_x).abs() < 1.5
                })
            })
            .expect("the hyperlink paint run retains its leading collapsed space glyph");
        assert_eq!(first_anchor_run.glyphs[0].glyph_id, space.glyph_id);
        assert_eq!(first_anchor_run.glyphs[0].x, expected_anchor_x);
        assert!(
            (first_anchor_run.glyphs[1].x
                - first_anchor_run.glyphs[0].x
                - f64::from(space.x_advance))
            .abs()
                < 1.5,
            "hypermedia starts after the shaped space advance"
        );

        let (width, height, top) = host.render_rgba().expect("paint initial page viewport");
        assert_eq!((width, height), (800, 600));
        assert_eq!(
            top,
            host.render_rgba().expect("repeat deterministic capture").2,
            "same host, page, viewport, and font recipe produce the same pixels"
        );
        let blue_text_pixels = top
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|pixel| pixel[2] > pixel[0] + 40 && pixel[2] > pixel[1] + 20)
            .count();
        let dark_text_pixels = top
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|pixel| pixel[0] < 80 && pixel[1] < 80 && pixel[2] < 80)
            .count();
        assert!(blue_text_pixels > 500, "real link glyphs must paint blue");
        assert!(
            dark_text_pixels > 500,
            "real page text must paint dark glyphs"
        );

        assert!(host.resize(800.0, 360.0), "resize reflows retained page");
        let before_scroll = host.render_rgba().expect("paint scrolled page top").2;
        let metrics = host.scroll_metrics().expect("page has scroll metrics");
        assert!(
            metrics.max_offset_y > 0.0,
            "short viewport exposes page scroll"
        );
        assert!(host.scroll_to(metrics.max_offset_y));
        let after_scroll = host.render_rgba().expect("paint scrolled page bottom").2;
        assert_ne!(
            before_scroll, after_scroll,
            "scroll changes visible page content"
        );
    }

    #[test]
    fn generated_chrome_and_cairo_surface_share_one_browser_session() {
        let fetcher = |url: &str| match url {
            "http://example.test/" => Ok(page(
                url,
                "Home",
                "<a href='http://example.test/next'>Next</a><p>Rendered by Cairo</p>",
            )),
            "http://example.test/next" => Ok(page(url, "Next", "done")),
            _ => Err(format!("unexpected URL {url}")),
        };
        let mut host = CairoBrowserHost::new_with_fetcher(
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
        assert_eq!(document.kind.name(), "view-source");
        assert!(document.html.contains("Rendered by Cairo"));
        let (width, height, pixels) = host.render_rgba().expect("Cairo renders the page");
        assert_eq!((width, height), (320, 180));
        assert_eq!(pixels.len(), width as usize * height as usize * 4);
        assert!(pixels.iter().any(|pixel| *pixel != 0));

        host.handle_event(BrowserChromeEvent::AddressChange(
            "http://example.test/next".to_string(),
        ))
        .expect("address draft updates");
        assert!(host
            .handle_event(BrowserChromeEvent::Navigate)
            .expect("navigation succeeds"));
        assert_eq!(host.props().page_title, "Next");
        assert!(!host.props().back_disabled);

        assert!(host
            .handle_event(BrowserChromeEvent::ZoomIn)
            .expect("zoom reflows retained page"));
        assert_eq!(host.props().zoom_label, "125%");
        let (width, height, _) = host.render_rgba().expect("zoomed page renders");
        assert_eq!((width, height), (320, 180));

        assert!(host.resize(240.0, 120.0));
        let (width, height, _) = host.render_rgba().expect("resized page renders");
        assert_eq!((width, height), (240, 120));
    }

    #[test]
    fn common_cairo_surface_activation_reflows_form_controls_before_links() {
        let fetcher = |url: &str| Ok(page(url, "Controls", "<input id='check' type='checkbox'>"));
        let mut host = CairoBrowserHost::new_with_fetcher(
            "http://example.test/",
            320.0,
            180.0,
            Box::new(fetcher),
        )
        .unwrap();
        let region = host
            .controller
            .session()
            .viewport()
            .unwrap()
            .page()
            .paint
            .controls[0]
            .clone();
        assert!(host.activate_link(region.x + 1.0, region.y + 1.0).unwrap());
        assert!(host.controller.session().controls().controls()[0].checked);
        assert_eq!(host.props().address, "http://example.test/");
    }

    #[test]
    fn common_cairo_surface_submits_forms_through_the_shared_request_boundary() {
        struct FormFetcher(RefCell<Vec<BrowserFetchRequest>>);

        impl BrowserResourceFetcher for FormFetcher {
            fn fetch(&self, url: &str) -> Result<BrowserFetchResponse, String> {
                self.fetch_request(&BrowserFetchRequest::get(url))
            }

            fn fetch_request(
                &self,
                request: &BrowserFetchRequest,
            ) -> Result<BrowserFetchResponse, String> {
                self.0.borrow_mut().push(request.clone());
                let body = if request.url == "http://example.test/form" {
                    "<title>Form</title><form method='post' action='/result'><input name='q' value='venture' required><button id='submit' type='submit' name='intent' value='search'>Search</button></form>"
                } else if request.url == "http://example.test/result" {
                    "<title>Result</title><p>accepted</p>"
                } else {
                    return Err(format!("unexpected URL {}", request.url));
                };
                Ok(BrowserFetchResponse::new(
                    request.url.clone(),
                    200,
                    Some("text/html; charset=utf-8".into()),
                    body.as_bytes().to_vec(),
                ))
            }
        }

        let mut host = CairoBrowserHost::new_with_fetcher(
            "http://example.test/form",
            320.0,
            180.0,
            Box::new(FormFetcher(RefCell::new(Vec::new()))),
        )
        .unwrap();
        let query = host
            .controller
            .session()
            .viewport()
            .unwrap()
            .page()
            .paint
            .controls[0]
            .clone();
        assert!(host.activate_link(query.x + 1.0, query.y + 1.0).unwrap());
        assert!(host.control_key_down(ControlKey::Home, false).unwrap());
        assert!(host.control_text_input("native-"));
        assert_eq!(
            host.controller.session().controls().controls()[0].value,
            "native-venture"
        );
        let submit = host
            .controller
            .session()
            .viewport()
            .unwrap()
            .page()
            .paint
            .controls[1]
            .clone();

        assert!(host.activate_link(submit.x + 1.0, submit.y + 1.0).unwrap());
        assert_eq!(host.props().page_title, "Result");
        assert_eq!(host.props().address, "http://example.test/result");
        assert!(!host.props().back_disabled);
    }

    #[test]
    fn production_cairo_bridge_renders_the_real_page_visual_fixture() {
        let origin = "http://venture.test";
        let start_url = format!("{origin}{FIXTURE_PATH}");
        let fetcher = move |url: &str| fixture_response(origin, url);
        let mut host =
            CairoBrowserHost::new_with_fetcher(&start_url, 240.0, 120.0, Box::new(fetcher))
                .expect("visual fixture loads through the production Cairo bridge");

        let metrics = host
            .scroll_metrics()
            .expect("fixture should project scroll metrics");
        assert!(metrics.content_height > metrics.viewport_height * 2.0);
        let mut saw_link = false;
        let mut saw_image = false;
        let mut distinct_hashes = std::collections::BTreeSet::new();
        let mut offset = 0.0;
        loop {
            host.scroll_to(offset);
            let (width, height, rgba) = host.render_rgba().expect("Cairo frame renders");
            let probe = probe_rgba(width, height, &rgba).expect("valid Cairo RGBA frame");
            distinct_hashes.insert(probe.hash);
            saw_link |= probe.blue_pixels > 0;
            saw_image |= probe.magenta_pixels > 0 && probe.cyan_pixels > 0;
            if offset >= metrics.max_offset_y {
                break;
            }
            offset = (offset + 48.0).min(metrics.max_offset_y);
        }

        assert!(saw_link, "native Cairo frames lost wrapped-link paint");
        assert!(saw_image, "native Cairo frames lost decoded image paint");
        assert!(
            distinct_hashes.len() >= 3,
            "scrolling should expose distinct frames"
        );
    }

    #[test]
    fn cairo_host_exposes_the_shared_incremental_subresource_lifecycle() {
        let origin = "http://venture.test";
        let start_url = format!("{origin}{FIXTURE_PATH}");
        let fetcher = move |url: &str| fixture_response(origin, url);
        let mut host =
            CairoBrowserHost::new_with_fetcher(&start_url, 240.0, 120.0, Box::new(fetcher))
                .expect("fixture loads");

        let navigation = host
            .begin_navigation(BrowserNavigation::Reload)
            .expect("document-first reload commits");
        assert_eq!(navigation.requests.len(), 3);
        let (_, _, pending_rgba) = host.render_rgba().expect("pending page renders");
        let pending = probe_rgba(240, 120, &pending_rgba).unwrap();
        assert_eq!(pending.magenta_pixels, 0);

        let mut requests = navigation.requests;
        while let Some(request) = requests.pop() {
            let completion = request.resolve(&|url: &str| fixture_response(origin, url));
            let update = host.complete_subresource(completion);
            requests.extend(update.requests);
        }
        let metrics = host.scroll_metrics().unwrap();
        let mut saw_image = false;
        let mut offset = 0.0;
        loop {
            host.scroll_to(offset);
            let (_, _, loaded_rgba) = host.render_rgba().expect("completed page renders");
            let loaded = probe_rgba(240, 120, &loaded_rgba).unwrap();
            saw_image |= loaded.magenta_pixels > 0 && loaded.cyan_pixels > 0;
            if offset >= metrics.max_offset_y {
                break;
            }
            offset = (offset + 48.0).min(metrics.max_offset_y);
        }
        assert!(
            saw_image,
            "incremental completion lost decoded image pixels"
        );
    }

    #[test]
    fn bookmark_event_survives_a_native_host_restart() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "venture-cairo-bookmarks-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir(&root).unwrap();
        let path = root.join("profile").join("bookmarks.json");
        let start_url = "http://example.test/#chapter";
        let make_fetcher = || {
            Box::new(move |url: &str| Ok(page(url, "Persistent chapter", "bookmark me")))
                as Box<dyn BrowserResourceFetcher>
        };

        {
            let mut host = CairoBrowserHost::new_with_fetcher_and_bookmarks(
                start_url,
                320.0,
                180.0,
                make_fetcher(),
                Box::new(FileBookmarkRepository::new(&path)),
            )
            .expect("first native host should load");
            assert_eq!(host.props().bookmark_label, "Bookmark");
            assert!(host
                .handle_event(BrowserChromeEvent::ToggleBookmark)
                .expect("bookmark should persist"));
            assert_eq!(host.props().bookmark_label, "Remove Bookmark");
        }

        let restored = CairoBrowserHost::new_with_fetcher_and_bookmarks(
            start_url,
            320.0,
            180.0,
            make_fetcher(),
            Box::new(FileBookmarkRepository::new(&path)),
        )
        .expect("restarted native host should load");
        assert_eq!(restored.props().bookmark_label, "Remove Bookmark");
        assert!(restored
            .controller
            .session()
            .bookmarks()
            .contains(start_url));
        assert!(fs::read_to_string(&path)
            .unwrap()
            .contains("Persistent chapter"));
        fs::remove_dir_all(root).unwrap();
    }
}

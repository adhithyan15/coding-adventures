//! Host-neutral HTML form submission and constraint validation.

use browser_form_controls::{
    BrowserControlModel, ControlBinding, CustomElementFormEntryValue, HostFileSelection,
};
use coding_adventures_html_parser::{
    BrowserDocument, BrowserForm, BrowserFormControl, DATALIST_ANCESTOR_BARRED,
    FORM_VALUE_UNAVAILABLE,
};
use layout_controls::{ControlKind, ControlState};
use regex::Regex;
use std::collections::{HashMap, HashSet};
use url_parser::Url;

pub const VERSION: &str = "0.1.0";
pub const MAX_FORM_ENTRIES: usize = 1_024;
pub const MAX_ENCODED_BYTES: usize = 1024 * 1024;
pub const MAX_MULTIPART_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_DIAGNOSTICS: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormMethod {
    Get,
    Post,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormEntry {
    pub name: String,
    pub value: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormFileEntry {
    pub name: String,
    pub file: HostFileSelection,
}

/// Image-submit coordinates normalized from a shared control-local point.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImageSubmitCoordinates {
    pub x: u32,
    pub y: u32,
}

impl ImageSubmitCoordinates {
    pub const KEYBOARD: Self = Self { x: 0, y: 0 };

    pub fn from_local_point(x: f64, y: f64) -> Self {
        Self {
            x: normalize_coordinate(x),
            y: normalize_coordinate(y),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormNavigation {
    pub method: FormMethod,
    pub url: String,
    pub target: Option<String>,
    pub rel_opener: bool,
    pub rel_noopener: bool,
    pub rel_noreferrer: bool,
    pub content_type: Option<String>,
    pub body: Vec<u8>,
    pub entries: Vec<FormEntry>,
    pub files: Vec<FormFileEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormDiagnostic {
    pub code: &'static str,
    pub key: Option<String>,
    pub message: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormValidationMode {
    Check,
    Report,
    Submit,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FormDataValue {
    Text(String),
    File(HostFileSelection),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormDataEntry {
    pub name: String,
    pub value: FormDataValue,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FormLifecycleEvent {
    Invalid {
        form_id: Option<String>,
        form_index: usize,
        diagnostic: FormDiagnostic,
        mode: FormValidationMode,
        cancelable: bool,
        default_prevented: bool,
    },
    Submit {
        form_id: Option<String>,
        form_index: usize,
        submitter_key: Option<String>,
        cancelable: bool,
        default_prevented: bool,
    },
    FormData {
        form_id: Option<String>,
        form_index: usize,
        submitter_key: Option<String>,
        entries: Vec<FormDataEntry>,
    },
    Reset {
        form_id: Option<String>,
        form_index: usize,
        cancelable: bool,
        default_prevented: bool,
    },
}

impl FormLifecycleEvent {
    pub fn prevent_default(&mut self) -> bool {
        match self {
            Self::Invalid {
                cancelable,
                default_prevented,
                ..
            }
            | Self::Submit {
                cancelable,
                default_prevented,
                ..
            }
            | Self::Reset {
                cancelable,
                default_prevented,
                ..
            } if *cancelable => {
                *default_prevented = true;
                true
            }
            _ => false,
        }
    }

    pub fn form_data_mut(&mut self) -> Option<&mut Vec<FormDataEntry>> {
        match self {
            Self::FormData { entries, .. } => Some(entries),
            _ => None,
        }
    }

    pub const fn default_prevented(&self) -> bool {
        match self {
            Self::Invalid {
                default_prevented, ..
            }
            | Self::Submit {
                default_prevented, ..
            }
            | Self::Reset {
                default_prevented, ..
            } => *default_prevented,
            Self::FormData { .. } => false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormValidationReport {
    pub valid: bool,
    pub diagnostics: Vec<FormDiagnostic>,
    pub events: Vec<FormLifecycleEvent>,
}

impl FormValidationReport {
    pub fn reportable_diagnostics(&self) -> Vec<FormDiagnostic> {
        self.events
            .iter()
            .filter_map(|event| match event {
                FormLifecycleEvent::Invalid {
                    diagnostic,
                    default_prevented: false,
                    ..
                } => Some(diagnostic.clone()),
                _ => None,
            })
            .collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormDispatchOutcome {
    pub activation: FormActivation,
    pub events: Vec<FormLifecycleEvent>,
}

impl FormDispatchOutcome {
    pub fn reportable_diagnostics(&self) -> Vec<FormDiagnostic> {
        self.events
            .iter()
            .filter_map(|event| match event {
                FormLifecycleEvent::Invalid {
                    diagnostic,
                    default_prevented: false,
                    ..
                } => Some(diagnostic.clone()),
                _ => None,
            })
            .collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FormActivation {
    None,
    Reset {
        form_id: Option<String>,
        form_index: usize,
    },
    Invalid(Vec<FormDiagnostic>),
    Navigate(FormNavigation),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FormPlanningError {
    UnknownControl(String),
    MissingForm(String),
    UnsupportedMethod(String),
    UnsupportedEncoding(String),
    InvalidAction(String),
    InvalidSubmitter(String),
    DisabledSubmitter(String),
    /// A value of the page's forms could not be read whole, so submitting
    /// would send something other than what the page holds.
    ValueUnavailable,
    TooManyEntries {
        limit: usize,
    },
    PayloadTooLarge {
        limit: usize,
    },
}

impl std::fmt::Display for FormPlanningError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownControl(key) => write!(formatter, "unknown form control {key}"),
            Self::MissingForm(key) => write!(formatter, "control {key} has no associated form"),
            Self::UnsupportedMethod(method) => {
                write!(formatter, "unsupported form method {method}")
            }
            Self::UnsupportedEncoding(encoding) => {
                write!(formatter, "unsupported form encoding {encoding}")
            }
            Self::InvalidAction(action) => write!(formatter, "invalid form action {action}"),
            Self::InvalidSubmitter(key) => write!(formatter, "invalid form submitter {key}"),
            Self::DisabledSubmitter(key) => write!(formatter, "disabled form submitter {key}"),
            Self::ValueUnavailable => {
                formatter.write_str("a form value is too large to be read whole")
            }
            Self::TooManyEntries { limit } => {
                write!(formatter, "form exceeds the {limit}-entry limit")
            }
            Self::PayloadTooLarge { limit } => {
                write!(formatter, "form payload exceeds the {limit}-byte limit")
            }
        }
    }
}

impl std::error::Error for FormPlanningError {}

/// Plan what activating the control `activated_key` does.
///
/// `document` and `controls` must be projections of the **same parse** of the
/// page, as must those given to every other function here that takes both.
/// Controls are paired by element index, which means nothing across parses:
/// mixing them submits one element's state as another's, without an error.
pub fn plan_activation(
    document: &BrowserDocument,
    controls: &BrowserControlModel,
    activated_key: &str,
    document_url: &str,
) -> Result<FormActivation, FormPlanningError> {
    plan_activation_with_image_coordinates(
        document,
        controls,
        activated_key,
        document_url,
        ImageSubmitCoordinates::KEYBOARD,
    )
}

pub fn plan_activation_with_image_coordinates(
    document: &BrowserDocument,
    controls: &BrowserControlModel,
    activated_key: &str,
    document_url: &str,
    image_coordinates: ImageSubmitCoordinates,
) -> Result<FormActivation, FormPlanningError> {
    Ok(dispatch_activation_with_image_coordinates(
        document,
        controls,
        activated_key,
        document_url,
        image_coordinates,
        |_| {},
    )?
    .activation)
}

pub fn dispatch_activation_with_image_coordinates<F>(
    document: &BrowserDocument,
    controls: &BrowserControlModel,
    activated_key: &str,
    document_url: &str,
    image_coordinates: ImageSubmitCoordinates,
    mut dispatch: F,
) -> Result<FormDispatchOutcome, FormPlanningError>
where
    F: FnMut(&mut FormLifecycleEvent),
{
    let binding = controls
        .binding(activated_key)
        .ok_or_else(|| FormPlanningError::UnknownControl(activated_key.to_string()))?;
    // A disabled button's activation behaviour does nothing: it neither
    // submits nor resets, and no events fire.
    if is_disabled(controls, activated_key) {
        return Ok(FormDispatchOutcome {
            activation: FormActivation::None,
            events: Vec::new(),
        });
    }
    let (form_index, form) = associated_form(document, binding)
        .ok_or_else(|| FormPlanningError::MissingForm(activated_key.to_string()))?;
    match binding.control_type.as_str() {
        "reset" => Ok(dispatch_reset(form, form_index, &mut dispatch)),
        "submit" | "image" => dispatch_submission(
            document,
            controls,
            (form_index, form),
            Some(binding),
            document_url,
            image_coordinates,
            &mut dispatch,
        ),
        _ => Ok(FormDispatchOutcome {
            activation: FormActivation::None,
            events: Vec::new(),
        }),
    }
}

pub fn plan_implicit_submission(
    document: &BrowserDocument,
    controls: &BrowserControlModel,
    focused_key: &str,
    document_url: &str,
) -> Result<FormActivation, FormPlanningError> {
    Ok(
        dispatch_implicit_submission(document, controls, focused_key, document_url, |_| {})?
            .activation,
    )
}

pub fn dispatch_implicit_submission<F>(
    document: &BrowserDocument,
    controls: &BrowserControlModel,
    focused_key: &str,
    document_url: &str,
    mut dispatch: F,
) -> Result<FormDispatchOutcome, FormPlanningError>
where
    F: FnMut(&mut FormLifecycleEvent),
{
    let focused = controls
        .binding(focused_key)
        .ok_or_else(|| FormPlanningError::UnknownControl(focused_key.to_string()))?;
    let (form_index, form) = associated_form(document, focused)
        .ok_or_else(|| FormPlanningError::MissingForm(focused_key.to_string()))?;
    let submitter = controls.bindings().iter().find(|binding| {
        associated_with(binding, form.id.as_deref(), form_index)
            && matches!(binding.control_type.as_str(), "submit" | "image")
            && !is_disabled(controls, &binding.key)
    });
    dispatch_submission(
        document,
        controls,
        (form_index, form),
        submitter,
        document_url,
        ImageSubmitCoordinates::KEYBOARD,
        &mut dispatch,
    )
}

pub fn dispatch_request_submit<F>(
    document: &BrowserDocument,
    controls: &BrowserControlModel,
    form_index: usize,
    submitter_key: Option<&str>,
    document_url: &str,
    mut dispatch: F,
) -> Result<FormDispatchOutcome, FormPlanningError>
where
    F: FnMut(&mut FormLifecycleEvent),
{
    let form = document
        .forms
        .get(form_index)
        .ok_or_else(|| FormPlanningError::MissingForm(format!("form:{form_index}")))?;
    let submitter = submitter_key
        .map(|key| request_submitter(controls, form, form_index, key))
        .transpose()?;
    dispatch_submission(
        document,
        controls,
        (form_index, form),
        submitter,
        document_url,
        ImageSubmitCoordinates::KEYBOARD,
        &mut dispatch,
    )
}

pub fn check_form_validity<F>(
    document: &BrowserDocument,
    controls: &BrowserControlModel,
    form_index: usize,
    dispatch: F,
) -> Result<FormValidationReport, FormPlanningError>
where
    F: FnMut(&mut FormLifecycleEvent),
{
    dispatch_form_validation(
        document,
        controls,
        form_index,
        FormValidationMode::Check,
        dispatch,
    )
}

pub fn report_form_validity<F>(
    document: &BrowserDocument,
    controls: &BrowserControlModel,
    form_index: usize,
    dispatch: F,
) -> Result<FormValidationReport, FormPlanningError>
where
    F: FnMut(&mut FormLifecycleEvent),
{
    dispatch_form_validation(
        document,
        controls,
        form_index,
        FormValidationMode::Report,
        dispatch,
    )
}

pub fn dispatch_form_reset<F>(
    document: &BrowserDocument,
    form_index: usize,
    mut dispatch: F,
) -> Result<FormDispatchOutcome, FormPlanningError>
where
    F: FnMut(&mut FormLifecycleEvent),
{
    let form = document
        .forms
        .get(form_index)
        .ok_or_else(|| FormPlanningError::MissingForm(format!("form:{form_index}")))?;
    Ok(dispatch_reset(form, form_index, &mut dispatch))
}

fn dispatch_form_validation<F>(
    document: &BrowserDocument,
    controls: &BrowserControlModel,
    form_index: usize,
    mode: FormValidationMode,
    mut dispatch: F,
) -> Result<FormValidationReport, FormPlanningError>
where
    F: FnMut(&mut FormLifecycleEvent),
{
    let form = document
        .forms
        .get(form_index)
        .ok_or_else(|| FormPlanningError::MissingForm(format!("form:{form_index}")))?;
    Ok(dispatch_validation_for_form(
        controls,
        form,
        form_index,
        mode,
        &mut dispatch,
    ))
}

fn dispatch_validation_for_form<F>(
    controls: &BrowserControlModel,
    form: &BrowserForm,
    form_index: usize,
    mode: FormValidationMode,
    dispatch: &mut F,
) -> FormValidationReport
where
    F: FnMut(&mut FormLifecycleEvent),
{
    let diagnostics = validate_controls(controls, form.id.as_deref(), form_index);
    let mut events = Vec::with_capacity(diagnostics.len());
    for diagnostic in &diagnostics {
        let mut event = FormLifecycleEvent::Invalid {
            form_id: form.id.clone(),
            form_index,
            diagnostic: diagnostic.clone(),
            mode,
            cancelable: true,
            default_prevented: false,
        };
        dispatch(&mut event);
        events.push(event);
    }
    FormValidationReport {
        valid: diagnostics.is_empty(),
        diagnostics,
        events,
    }
}

fn dispatch_reset<F>(form: &BrowserForm, form_index: usize, dispatch: &mut F) -> FormDispatchOutcome
where
    F: FnMut(&mut FormLifecycleEvent),
{
    let mut event = FormLifecycleEvent::Reset {
        form_id: form.id.clone(),
        form_index,
        cancelable: true,
        default_prevented: false,
    };
    dispatch(&mut event);
    let canceled = event.default_prevented();
    FormDispatchOutcome {
        activation: if canceled {
            FormActivation::None
        } else {
            FormActivation::Reset {
                form_id: form.id.clone(),
                form_index,
            }
        },
        events: vec![event],
    }
}

fn request_submitter<'a>(
    controls: &'a BrowserControlModel,
    form: &BrowserForm,
    form_index: usize,
    key: &str,
) -> Result<&'a ControlBinding, FormPlanningError> {
    let binding = controls
        .binding(key)
        .ok_or_else(|| FormPlanningError::UnknownControl(key.to_string()))?;
    if !matches!(binding.control_type.as_str(), "submit" | "image")
        || !associated_with(binding, form.id.as_deref(), form_index)
    {
        return Err(FormPlanningError::InvalidSubmitter(key.to_string()));
    }
    Ok(binding)
}

/// Whether the live control cannot act: disabled itself or through a
/// fieldset, or a key with no control behind it.
fn is_disabled(controls: &BrowserControlModel, key: &str) -> bool {
    controls.control(key).is_none_or(|control| control.disabled)
}

fn dispatch_submission<F>(
    document: &BrowserDocument,
    controls: &BrowserControlModel,
    (form_index, form): (usize, &BrowserForm),
    submitter: Option<&ControlBinding>,
    document_url: &str,
    image_coordinates: ImageSubmitCoordinates,
    dispatch: &mut F,
) -> Result<FormDispatchOutcome, FormPlanningError>
where
    F: FnMut(&mut FormLifecycleEvent),
{
    // Every route to a submission passes here, so this is where a disabled
    // control is refused as the submitter, before anything else happens.
    if let Some(binding) = submitter.filter(|binding| is_disabled(controls, &binding.key)) {
        return Err(FormPlanningError::DisabledSubmitter(binding.key.clone()));
    }
    // The document and the control model are projected apart, so either may
    // be the one that lost a value.
    if controls.values_unavailable()
        || document
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == FORM_VALUE_UNAVAILABLE)
    {
        return Err(FormPlanningError::ValueUnavailable);
    }
    let mut events = Vec::new();
    let skip_validation =
        form.novalidate || submitter.is_some_and(|binding| binding.form_novalidate);
    if !skip_validation {
        let report = dispatch_validation_for_form(
            controls,
            form,
            form_index,
            FormValidationMode::Submit,
            dispatch,
        );
        if !report.valid {
            return Ok(FormDispatchOutcome {
                activation: FormActivation::Invalid(report.diagnostics),
                events: report.events,
            });
        }
    }

    let submitter_key = submitter.map(|binding| binding.key.clone());
    let mut submit_event = FormLifecycleEvent::Submit {
        form_id: form.id.clone(),
        form_index,
        submitter_key: submitter_key.clone(),
        cancelable: true,
        default_prevented: false,
    };
    dispatch(&mut submit_event);
    let submit_canceled = submit_event.default_prevented();
    events.push(submit_event);
    if submit_canceled {
        return Ok(FormDispatchOutcome {
            activation: FormActivation::None,
            events,
        });
    }

    let method_name = submitter
        .and_then(|binding| binding.form_method.as_deref())
        .unwrap_or(&form.method)
        .to_ascii_lowercase();
    let method = match method_name.as_str() {
        "get" => FormMethod::Get,
        "post" => FormMethod::Post,
        _ => return Err(FormPlanningError::UnsupportedMethod(method_name)),
    };
    let encoding = submitter
        .and_then(|binding| binding.form_enctype.as_deref())
        .or(form.enctype.as_deref())
        .unwrap_or("application/x-www-form-urlencoded")
        .to_ascii_lowercase();
    if method == FormMethod::Post
        && !matches!(
            encoding.as_str(),
            "application/x-www-form-urlencoded" | "multipart/form-data"
        )
    {
        return Err(FormPlanningError::UnsupportedEncoding(encoding));
    }

    let data =
        collect_successful_controls(controls, form, form_index, submitter, image_coordinates)?;
    let mut form_data_event = FormLifecycleEvent::FormData {
        form_id: form.id.clone(),
        form_index,
        submitter_key,
        entries: data.iter().map(form_data_entry).collect(),
    };
    dispatch(&mut form_data_event);
    let data = match &form_data_event {
        FormLifecycleEvent::FormData { entries, .. } => form_data(entries)?,
        _ => data,
    };
    events.push(form_data_event);
    let entries = data
        .iter()
        .map(|datum| match datum {
            FormDatum::Text(entry) => entry.clone(),
            FormDatum::File(entry) => FormEntry {
                name: entry.name.clone(),
                value: entry.file.name.clone(),
            },
        })
        .collect::<Vec<_>>();
    let files = data
        .iter()
        .filter_map(|datum| match datum {
            FormDatum::File(entry) => Some(entry.clone()),
            FormDatum::Text(_) => None,
        })
        .collect::<Vec<_>>();
    // The submitter's own action comes before the form's. One the projection
    // did not resolve is resolved here against the page's `<base>`, which it
    // may have left unused to stay within its copy budget.
    let resolved_or_written = |resolved: Option<&str>, written: Option<&str>| match resolved {
        Some(url) => Some((url.to_string(), true)),
        None => written.map(|url| (url.to_string(), false)),
    };
    let chosen = submitter
        .and_then(|binding| {
            resolved_or_written(
                binding.resolved_form_action.as_deref(),
                binding.form_action.as_deref(),
            )
        })
        .or_else(|| resolved_or_written(form.resolved_action.as_deref(), form.action.as_deref()));
    let action = match chosen {
        Some((action, true)) => resolve_action(&action, document_url)?,
        Some((action, false)) if !action.is_empty() => {
            let base = match &document.base_href {
                Some(base) => resolve_action(base.trim(), document_url)?,
                None => document_url.to_string(),
            };
            resolve_action(&action, &base)?
        }
        _ => resolve_action(document_url, document_url)?,
    };
    let target = submitter
        .and_then(|binding| binding.form_target.clone())
        .or_else(|| form.effective_target.clone())
        .or_else(|| document.base_target.clone());
    let (url, content_type, body) = match (method, encoding.as_str()) {
        (FormMethod::Get, _) => {
            let encoded = bounded_urlencoded(&entries)?;
            (with_query(&action, &encoded)?, None, Vec::new())
        }
        (FormMethod::Post, "application/x-www-form-urlencoded") => {
            let encoded = bounded_urlencoded(&entries)?;
            (
                action,
                Some("application/x-www-form-urlencoded".to_string()),
                encoded.into_bytes(),
            )
        }
        (FormMethod::Post, "multipart/form-data") => {
            let boundary = multipart_boundary(&data);
            let body = encode_multipart(&data, &boundary)?;
            (
                action,
                Some(format!("multipart/form-data; boundary={boundary}")),
                body,
            )
        }
        (FormMethod::Post, _) => unreachable!("encoding checked above"),
    };
    Ok(FormDispatchOutcome {
        activation: FormActivation::Navigate(FormNavigation {
            method,
            url,
            target,
            rel_opener: form.rel_tokens.iter().any(|token| token == "opener"),
            rel_noopener: form.rel_noopener || form.rel_noreferrer,
            rel_noreferrer: form.rel_noreferrer,
            content_type,
            body,
            entries,
            files,
        }),
        events,
    })
}

fn form_data_entry(datum: &FormDatum) -> FormDataEntry {
    match datum {
        FormDatum::Text(entry) => FormDataEntry {
            name: entry.name.clone(),
            value: FormDataValue::Text(entry.value.clone()),
        },
        FormDatum::File(entry) => FormDataEntry {
            name: entry.name.clone(),
            value: FormDataValue::File(entry.file.clone()),
        },
    }
}

fn form_data(entries: &[FormDataEntry]) -> Result<Vec<FormDatum>, FormPlanningError> {
    if entries.len() > MAX_FORM_ENTRIES {
        return Err(FormPlanningError::TooManyEntries {
            limit: MAX_FORM_ENTRIES,
        });
    }
    Ok(entries
        .iter()
        .map(|entry| match &entry.value {
            FormDataValue::Text(value) => FormDatum::Text(FormEntry {
                name: entry.name.clone(),
                value: value.clone(),
            }),
            FormDataValue::File(file) => FormDatum::File(FormFileEntry {
                name: entry.name.clone(),
                file: file.clone(),
            }),
        })
        .collect())
}

fn bounded_urlencoded(entries: &[FormEntry]) -> Result<String, FormPlanningError> {
    let encoded = encode_form_entries(entries);
    if encoded.len() > MAX_ENCODED_BYTES {
        return Err(FormPlanningError::PayloadTooLarge {
            limit: MAX_ENCODED_BYTES,
        });
    }
    Ok(encoded)
}

fn validate_controls(
    model: &BrowserControlModel,
    form_id: Option<&str>,
    form_index: usize,
) -> Vec<FormDiagnostic> {
    let mut diagnostics = Vec::new();
    // Built once, for the radios that ask whether their group has a choice.
    let checked_groups: HashSet<&str> = model
        .controls()
        .iter()
        .zip(model.bindings())
        .filter(|(control, binding)| {
            control.kind == ControlKind::Radio
                && control.checked
                && associated_with(binding, form_id, form_index)
        })
        .filter_map(|(control, _)| control.name.as_deref())
        .collect();
    for (control, binding) in model.controls().iter().zip(model.bindings()) {
        if !associated_with(binding, form_id, form_index)
            || control.disabled
            // `readonly` bars a control from validation only where the
            // attribute applies: not on checkboxes, radios, selects or files.
            || (control.readonly
                && (control.kind.accepts_text() || control.kind.is_temporal()))
            || matches!(control.kind, ControlKind::Button)
        {
            continue;
        }
        if control.required {
            let missing = match control.kind {
                ControlKind::Checkbox => !control.checked,
                // A radio group needs a non-empty name; a nameless radio is
                // alone. A checked member satisfies the group even when it is
                // disabled.
                ControlKind::Radio => {
                    let grouped = control.name.as_deref().filter(|name| !name.is_empty());
                    !control.checked && !grouped.is_some_and(|name| checked_groups.contains(name))
                }
                ControlKind::Select => model
                    .selected_values(&binding.key)
                    .is_none_or(|values| values.is_empty()),
                _ => control.value.is_empty(),
            };
            if missing {
                push_diagnostic(
                    &mut diagnostics,
                    "value-missing",
                    control,
                    "required control has no value",
                );
            }
        }
        if let Some(value_state) = model.value_state(&binding.key) {
            for value_diagnostic in value_state.diagnostics {
                push_diagnostic(
                    &mut diagnostics,
                    value_diagnostic.code,
                    control,
                    value_diagnostic.message,
                );
            }
        }
        validate_pattern(control, binding, &mut diagnostics);
        if diagnostics.len() >= MAX_DIAGNOSTICS {
            break;
        }
    }
    for diagnostic in model.custom_element_diagnostics(form_id, form_index) {
        if diagnostics.len() >= MAX_DIAGNOSTICS {
            break;
        }
        diagnostics.push(FormDiagnostic {
            code: diagnostic.code,
            key: Some(diagnostic.key),
            message: diagnostic.message,
        });
    }
    diagnostics
}

fn validate_pattern(
    control: &ControlState,
    binding: &ControlBinding,
    diagnostics: &mut Vec<FormDiagnostic>,
) {
    let Some(pattern) = binding.pattern.as_deref() else {
        return;
    };
    if control.value.is_empty() {
        return;
    }
    let pattern = format!("^(?:{pattern})$");
    match Regex::new(&pattern) {
        Ok(pattern) if !pattern.is_match(&control.value) => push_diagnostic(
            diagnostics,
            "pattern-mismatch",
            control,
            "value does not match pattern",
        ),
        Err(_) => push_diagnostic(
            diagnostics,
            "invalid-pattern",
            control,
            "pattern could not be compiled",
        ),
        Ok(_) => {}
    }
}

fn push_diagnostic(
    diagnostics: &mut Vec<FormDiagnostic>,
    code: &'static str,
    control: &ControlState,
    message: &str,
) {
    if diagnostics.len() < MAX_DIAGNOSTICS {
        diagnostics.push(FormDiagnostic {
            code,
            key: Some(control.key.clone()),
            message: message.to_string(),
        });
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum FormDatum {
    Text(FormEntry),
    File(FormFileEntry),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct OrderedFormData {
    document_order: usize,
    sequence: usize,
    data: Vec<FormDatum>,
}

fn collect_successful_controls(
    model: &BrowserControlModel,
    form: &BrowserForm,
    form_index: usize,
    submitter: Option<&ControlBinding>,
    image_coordinates: ImageSubmitCoordinates,
) -> Result<Vec<FormDatum>, FormPlanningError> {
    // The rendered controls by their element, and the radio groups a rendered
    // button has checked. Both are read once per control, so they are built
    // once: a scan per control would make planning quadratic.
    let mut live: HashMap<usize, (&ControlState, &ControlBinding)> = HashMap::new();
    let mut checked_groups: HashSet<Option<&str>> = HashSet::new();
    for (control, binding) in model.controls().iter().zip(model.bindings()) {
        if let Some(node) = binding.source_node {
            live.insert(node, (control, binding));
        }
        if control.kind == ControlKind::Radio
            && control.checked
            && associated_with(binding, form.id.as_deref(), form_index)
        {
            checked_groups.insert(control.name.as_deref());
        }
    }
    let mut groups = Vec::new();
    for (sequence, source) in form.controls.iter().enumerate() {
        // A control inside a `<datalist>` is not part of the form data set.
        if source.validation_barred_reason.as_deref() == Some(DATALIST_ANCESTOR_BARRED) {
            continue;
        }
        // Live state belongs to the control's own element and to no other. A
        // control that is not rendered has none and submits what the document
        // wrote.
        let dynamic = source.source_node.and_then(|node| live.get(&node).copied());
        // A radio group has one checked button, and only the rendered ones can
        // have been chosen since the page was written.
        if dynamic.is_none()
            && source.control_type == "radio"
            && checked_groups.contains(&source.name.as_deref())
        {
            continue;
        }
        // Only a record built by hand has no element, and sorts after the rest.
        let document_order = source
            .source_node
            .unwrap_or(usize::MAX.saturating_sub(form.controls.len() - sequence));
        let mut data = Vec::new();
        append_control_entries(
            &mut data,
            model,
            source,
            dynamic,
            submitter,
            image_coordinates,
        );
        if !data.is_empty() {
            groups.push(OrderedFormData {
                document_order,
                sequence,
                data,
            });
        }
    }
    let native_count = groups.len();
    groups.extend(
        model
            .custom_element_submission_groups(form.id.as_deref(), form_index)
            .into_iter()
            .enumerate()
            .map(|(sequence, group)| OrderedFormData {
                document_order: group.document_order,
                sequence: native_count + sequence,
                data: group
                    .entries
                    .into_iter()
                    .map(|entry| match entry.value {
                        CustomElementFormEntryValue::Text(value) => FormDatum::Text(FormEntry {
                            name: entry.name,
                            value,
                        }),
                        CustomElementFormEntryValue::File(file) => FormDatum::File(FormFileEntry {
                            name: entry.name,
                            file,
                        }),
                    })
                    .collect(),
            }),
    );
    groups.sort_by_key(|group| (group.document_order, group.sequence));
    let data = groups
        .into_iter()
        .flat_map(|group| group.data)
        .collect::<Vec<_>>();
    if data.len() > MAX_FORM_ENTRIES {
        return Err(FormPlanningError::TooManyEntries {
            limit: MAX_FORM_ENTRIES,
        });
    }
    Ok(data)
}

fn append_control_entries(
    data: &mut Vec<FormDatum>,
    model: &BrowserControlModel,
    source: &BrowserFormControl,
    dynamic: Option<(&ControlState, &ControlBinding)>,
    submitter: Option<&ControlBinding>,
    image_coordinates: ImageSubmitCoordinates,
) {
    if source.disabled {
        return;
    }
    let active_submitter = dynamic
        .as_ref()
        .and_then(|(_, binding)| submitter.map(|submitter| binding.key == submitter.key))
        .unwrap_or(false);
    match source.control_type.as_str() {
        "button" | "reset" => return,
        "submit" | "image" if !active_submitter => return,
        "checkbox" | "radio"
            if !dynamic
                .as_ref()
                .map(|(control, _)| control.checked)
                .unwrap_or(source.checked) =>
        {
            return
        }
        _ => {}
    }
    if source.control_type == "image" {
        let prefix = source
            .name
            .as_deref()
            .filter(|name| !name.is_empty())
            .map(|name| format!("{name}."))
            .unwrap_or_default();
        data.push(FormDatum::Text(FormEntry {
            name: format!("{prefix}x"),
            value: image_coordinates.x.to_string(),
        }));
        data.push(FormDatum::Text(FormEntry {
            name: format!("{prefix}y"),
            value: image_coordinates.y.to_string(),
        }));
        return;
    }
    let Some(name) = source.name.as_ref().filter(|name| !name.is_empty()) else {
        append_dirname_entry(data, model, source, dynamic);
        return;
    };
    if source.control_type == "file" {
        let mut files = dynamic
            .and_then(|(_, binding)| model.selected_files(&binding.key))
            .unwrap_or_default()
            .to_vec();
        // With nothing selected HTML still sends one entry: an empty file with
        // no name, typed `application/octet-stream` on the wire.
        if files.is_empty() {
            files.push(HostFileSelection {
                opaque_id: String::new(),
                name: String::new(),
                media_type: None,
                bytes: Vec::new(),
            });
        }
        data.extend(files.into_iter().map(|file| {
            FormDatum::File(FormFileEntry {
                name: name.clone(),
                file,
            })
        }));
        return;
    }
    let values = match source.control_type.as_str() {
        "select" => dynamic
            .as_ref()
            .map(|(control, _)| {
                control
                    .selected_indices
                    .iter()
                    .filter(|index| {
                        !control
                            .option_disabled
                            .get(**index)
                            .copied()
                            .unwrap_or(false)
                    })
                    .filter_map(|index| control.options.get(*index))
                    .cloned()
                    .collect()
            })
            .unwrap_or_else(|| unrendered_selection(source)),
        "checkbox" | "radio" => vec![source.value.clone().unwrap_or_else(|| "on".into())],
        "submit" => vec![source.value.clone().unwrap_or_default()],
        // A hidden field named `_charset_` is the page asking which encoding
        // the submission uses. Submissions here are always UTF-8.
        "hidden" if name.eq_ignore_ascii_case("_charset_") => vec!["UTF-8".to_string()],
        _ => dynamic
            .as_ref()
            .map(|(control, _)| vec![normalize_line_breaks(&control.value)])
            .unwrap_or_else(|| {
                if source.submission_values.is_empty() {
                    vec![normalize_line_breaks(source.value.as_deref().unwrap_or(""))]
                } else {
                    source
                        .submission_values
                        .iter()
                        .map(|value| normalize_line_breaks(value))
                        .collect()
                }
            }),
    };
    data.extend(values.into_iter().map(|value| {
        FormDatum::Text(FormEntry {
            name: name.clone(),
            value,
        })
    }));
    append_dirname_entry(data, model, source, dynamic);
}

/// The values an unrendered select was written with.
fn unrendered_selection(source: &BrowserFormControl) -> Vec<String> {
    let options = &source.option_items;
    if source.multiple {
        return options
            .iter()
            .filter(|option| option.selected && !option.disabled)
            .map(|option| option.value.clone())
            .collect();
    }
    // The selectedness setting algorithm: the last option marked `selected`
    // wins, and only a drop-down (display size 1) picks one when none is.
    let list_box = source
        .size
        .as_deref()
        .and_then(|size| size.trim().parse::<usize>().ok())
        .is_some_and(|size| size > 1);
    options
        .iter()
        .rfind(|option| option.selected)
        .or_else(|| {
            options
                .iter()
                .find(|option| !option.disabled)
                .filter(|_| !list_box)
        })
        .filter(|option| !option.disabled)
        .map(|option| option.value.clone())
        .into_iter()
        .collect()
}

fn append_dirname_entry(
    data: &mut Vec<FormDatum>,
    model: &BrowserControlModel,
    source: &BrowserFormControl,
    dynamic: Option<(&ControlState, &ControlBinding)>,
) {
    if !matches!(source.control_type.as_str(), "text" | "search" | "textarea") {
        return;
    }
    let dirname = dynamic
        .as_ref()
        .and_then(|(_, binding)| binding.dirname.as_deref())
        .or(source.dirname.as_deref())
        .filter(|dirname| !dirname.is_empty());
    let Some(dirname) = dirname else {
        return;
    };
    let direction = dynamic
        .and_then(|(_, binding)| model.directionality(&binding.key))
        .unwrap_or_default();
    data.push(FormDatum::Text(FormEntry {
        name: dirname.to_string(),
        value: direction.as_str().to_string(),
    }));
}

fn normalize_coordinate(value: f64) -> u32 {
    if !value.is_finite() || value <= 0.0 {
        0
    } else if value >= u32::MAX as f64 {
        u32::MAX
    } else {
        value.floor() as u32
    }
}

fn associated_form<'a>(
    document: &'a BrowserDocument,
    binding: &ControlBinding,
) -> Option<(usize, &'a BrowserForm)> {
    if let Some(owner) = binding.form_owner.as_deref() {
        return document
            .forms
            .iter()
            .enumerate()
            .find(|(_, form)| form.id.as_deref() == Some(owner));
    }
    binding
        .form_index
        .and_then(|index| document.forms.get(index).map(|form| (index, form)))
}

fn associated_with(binding: &ControlBinding, form_id: Option<&str>, form_index: usize) -> bool {
    match binding.form_owner.as_deref() {
        Some(owner) => form_id == Some(owner),
        None => binding.form_index == Some(form_index),
    }
}

fn resolve_action(action: &str, document_url: &str) -> Result<String, FormPlanningError> {
    if action.is_empty() {
        return Ok(document_url.to_string());
    }
    if Url::parse(action).is_ok() {
        return Ok(action.to_string());
    }
    Url::parse(document_url)
        .and_then(|base| base.resolve(action))
        .map(|url| url.to_url_string())
        .map_err(|_| FormPlanningError::InvalidAction(action.to_string()))
}

fn with_query(action: &str, query: &str) -> Result<String, FormPlanningError> {
    let mut url =
        Url::parse(action).map_err(|_| FormPlanningError::InvalidAction(action.to_string()))?;
    // HTML's "mutate action URL" replaces the query even with an empty string,
    // so a form with nothing to send still navigates to `action?`.
    url.query = Some(query.to_string());
    Ok(url.to_url_string())
}

pub fn encode_form_entries(entries: &[FormEntry]) -> String {
    entries
        .iter()
        .map(|entry| {
            // Every name and value goes out with CRLF line breaks, however
            // the page or a script wrote them.
            format!(
                "{}={}",
                encode_component(&normalize_line_breaks(&entry.name)),
                encode_component(&normalize_line_breaks(&entry.value))
            )
        })
        .collect::<Vec<_>>()
        .join("&")
}

fn multipart_boundary(data: &[FormDatum]) -> String {
    let mut hash = 0xcbf29ce484222325_u64;
    for datum in data {
        match datum {
            FormDatum::Text(entry) => {
                hash_bytes(&mut hash, entry.name.as_bytes());
                hash_bytes(&mut hash, entry.value.as_bytes());
            }
            FormDatum::File(entry) => {
                hash_bytes(&mut hash, entry.name.as_bytes());
                hash_bytes(&mut hash, entry.file.opaque_id.as_bytes());
                hash_bytes(&mut hash, entry.file.name.as_bytes());
                hash_bytes(&mut hash, &entry.file.bytes);
            }
        }
    }
    for salt in 0_u64.. {
        let candidate = format!("----venture-{hash:016x}-{salt:x}");
        if !data.iter().any(|datum| match datum {
            FormDatum::Text(entry) => entry
                .value
                .as_bytes()
                .windows(candidate.len())
                .any(|part| part == candidate.as_bytes()),
            FormDatum::File(entry) => entry
                .file
                .bytes
                .windows(candidate.len())
                .any(|part| part == candidate.as_bytes()),
        }) {
            return candidate;
        }
    }
    unreachable!("u64 boundary salt is exhaustive")
}

fn hash_bytes(hash: &mut u64, bytes: &[u8]) {
    for byte in bytes {
        *hash ^= u64::from(*byte);
        *hash = hash.wrapping_mul(0x100000001b3);
    }
    *hash ^= 0xff;
    *hash = hash.wrapping_mul(0x100000001b3);
}

fn encode_multipart(data: &[FormDatum], boundary: &str) -> Result<Vec<u8>, FormPlanningError> {
    let mut body = Vec::new();
    for datum in data {
        append_multipart(&mut body, format!("--{boundary}\r\n").as_bytes())?;
        match datum {
            FormDatum::Text(entry) => {
                let name = multipart_quoted(&normalize_line_breaks(&entry.name));
                append_multipart(
                    &mut body,
                    format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n").as_bytes(),
                )?;
                append_multipart(&mut body, normalize_line_breaks(&entry.value).as_bytes())?;
            }
            FormDatum::File(entry) => {
                let name = multipart_quoted(&normalize_line_breaks(&entry.name));
                let filename = multipart_quoted(&entry.file.name);
                let media_type = entry
                    .file
                    .media_type
                    .as_deref()
                    .unwrap_or("application/octet-stream");
                append_multipart(
                    &mut body,
                    format!(
                        "Content-Disposition: form-data; name=\"{name}\"; filename=\"{filename}\"\r\nContent-Type: {media_type}\r\n\r\n"
                    )
                    .as_bytes(),
                )?;
                append_multipart(&mut body, &entry.file.bytes)?;
            }
        }
        append_multipart(&mut body, b"\r\n")?;
    }
    append_multipart(&mut body, format!("--{boundary}--\r\n").as_bytes())?;
    Ok(body)
}

fn append_multipart(body: &mut Vec<u8>, bytes: &[u8]) -> Result<(), FormPlanningError> {
    if body.len().saturating_add(bytes.len()) > MAX_MULTIPART_BYTES {
        return Err(FormPlanningError::PayloadTooLarge {
            limit: MAX_MULTIPART_BYTES,
        });
    }
    body.extend_from_slice(bytes);
    Ok(())
}

fn multipart_quoted(value: &str) -> String {
    value
        .replace('%', "%25")
        .replace('\r', "%0D")
        .replace('\n', "%0A")
        .replace('"', "%22")
}

fn encode_component(value: &str) -> String {
    let mut encoded = String::new();
    for byte in value.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'*' | b'-' | b'.' | b'_' => {
                encoded.push(char::from(*byte));
            }
            b' ' => encoded.push('+'),
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    encoded
}

fn normalize_line_breaks(value: &str) -> String {
    value
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\n', "\r\n")
}

#[cfg(test)]
mod tests;

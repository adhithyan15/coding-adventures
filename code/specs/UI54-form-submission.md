# UI54: Form Submission and Validation

## Status

Accepted for Venture's reusable browser stack.

## Ownership

`browser-form-controls` owns retained visible control state and initial reset
baselines. `browser-form-submission` owns form association, constraint
validation, successful-control collection, and request planning. The Venture
session owns transactional navigation and diagnostics. Network and UI hosts
remain replaceable adapters.

## Activation

- Pointer or keyboard activation of a submit control validates its associated
  form unless the form or submitter disables validation.
- A disabled button's activation behaviour does nothing, and a disabled
  control cannot be the submitter.
- Enter in a single-line text control activates the first enabled submitter in
  the associated form, or submits without a submitter when none exists.
- Reset restores initial values, checked states, and selected options, then
  runs the ordinary retained-document reflow without navigation.

## Successful Controls

Controls are serialized in document order, each with its own value. The
document projection and the render projection record each element's preorder
index in the parsed source, and live state is paired with a source control by
that number alone, never by id, name, type or position among namesakes. The
render tree leaves some controls out (inside a `button`, `progress`, `meter` or
`output`, for example); they have no live state and submit what was written. A
form's index is recorded the same way, so an omitted form shifts no other.
`template` contents are not in the document: their controls belong to no form.
A control with a `datalist` ancestor is left out of the form data set and of
constraint validation.
`html-parser` ends the document at its depth limit and moves nothing (BR03), so
content past the limit is not moved out of a disabled `fieldset`, `template` or
`datalist`. A control whose `form` attribute names a form that is not in the
document belongs to no form, not to the form around it.

The control model and the document projection must come from the same parse.
Element indices mean nothing across parses, and nothing detects a mix: the
wrong state would be submitted silently.

A `select` without `multiple` keeps the last option marked `selected`; with
none marked, only one of display size 1 selects its first enabled option. ARIA
states change nothing here: only HTML attributes disable or require a
control.

Disabled and unnamed controls are excluded. Checkboxes and radios contribute only when checked; select controls
contribute selected option values; only the activated submitter contributes
its name and value. A hidden field named `_charset_` sends `UTF-8`. Every name
and string value is encoded with CRLF line breaks.

## Validation

The first 32 failures are retained as typed diagnostics. Required controls,
radio groups, email and URL syntax, length, pattern, finite numeric min/max,
and step alignment are checked before request planning. Typed value checks
consume the same `ControlValueState` used by live editing and accessibility;
invalid forms do not mutate history or fetch.

## Navigation

GET replaces the action query with UTF-8
`application/x-www-form-urlencoded` data, keeping the `?` when it is empty.
POST sends the same encoding as a bounded body with explicit content type and
byte length. Both use the existing transactional page pipeline: failed loads
leave page and history untouched, while successful final URLs replace the new
history entry after redirects.

## Bounds

Planning accepts at most 1,024 entries, a 1 MiB encoded payload, and 32
diagnostics. Unsupported methods or POST encodings fail with structured errors
instead of silently changing semantics.

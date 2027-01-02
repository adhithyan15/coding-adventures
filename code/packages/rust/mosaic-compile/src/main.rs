//! # mosaic-compile — CLI for compiling .mosaic files to platform-specific output.
//!
//! This binary wires together the Mosaic compiler's System A pipeline:
//!
//! ```text
//! .mosaic source
//!      │
//!      ▼
//! mosaic-analyzer  →  MosaicFile (IR)
//!      │
//!      ▼
//! MosaicVM  (drives MosaicRenderer callbacks)
//!      │
//!      ├── --backend webcomponent  →  MyComponent.js   (Custom Element)
//!      ├── --backend html          →  MyComponent.html (static snapshot)
//!      ├── --backend react         →  MyComponent.jsx  (React functional component)
//!      └── --backend paint         →  MyComponent.png  (raster PNG via Paint VM)
//! ```
//!
//! The CLI surface is driven by the spec at `code/specs/mosaic-compile.json`
//! and parsed by the `cli-builder` crate.  All help text, flag validation, and
//! version output are generated from that spec — there is no hand-rolled help
//! string in this file.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

// Package composition is delegated to mosaic-package-artifact-builder so the
// standalone and package CLI entry points share layout resolution and style
// merging before any backend sees the component.
use cli_builder::types::ParserOutput;
use cli_builder::{load_spec_from_file, write_output, Parser, utf8_args};
use mosaic_analyzer::analyze;
use mosaic_emit_html::HtmlRenderer;
use mosaic_emit_react::ReactRenderer;
use mosaic_emit_webcomponent::WebComponentRenderer;
use mosaic_package_artifact_builder::{
    build_package_with_experiments, compose_component_with_model,
    compose_component_with_model_in_package, Backend, BuildExperiments, BuildOptions, BuildProfile,
};
use mosaic_package_manifest::MosaicPackage;
use mosaic_vm::MosaicVM;

// ===========================================================================
// Repo-root discovery
// ===========================================================================

/// Walk up to find the repo root, identified by the sentinel file
/// `code/specs/mosaic-compile.json`.
///
/// Searches from two starting points in order:
/// 1. The current working directory — works when the user runs the binary from
///    inside the repo (the most common development workflow).
/// 2. The directory containing the binary itself — works when the binary is
///    invoked by an absolute path from an unrelated directory (e.g. `/tmp`),
///    because `target/debug/mosaic-compile` lives inside the repo tree.
///
/// Falls back to cwd if neither search finds the sentinel.
fn find_root() -> PathBuf {
    const SENTINEL: &str = "code/specs/mosaic-compile.json";

    let search_starts: Vec<PathBuf> = [
        std::env::current_dir().ok(),
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|p| p.to_path_buf())),
    ]
    .into_iter()
    .flatten()
    .collect();

    for start in search_starts {
        let mut curr = start;
        for _ in 0..20 {
            if curr.join(SENTINEL).exists() {
                return curr;
            }
            match curr.parent() {
                Some(p) => curr = p.to_path_buf(),
                None => break,
            }
        }
    }

    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

// ===========================================================================
// Main
// ===========================================================================

fn main() {
    // ---- Locate the CLI spec and parse arguments via cli-builder -------------

    let root = find_root();
    let spec_path = root.join("code/specs/mosaic-compile.json");
    let spec = load_spec_from_file(
        spec_path
            .to_str()
            .unwrap_or("code/specs/mosaic-compile.json"),
    )
    .unwrap_or_else(|e| {
        eprintln!("mosaic-compile: failed to load CLI spec: {e}");
        std::process::exit(1);
    });

    let parser = Parser::new(spec);
    // Not `args()`: that panics on an argument that is not UTF-8.
    let parsed = utf8_args(
        std::env::args_os().enumerate().map(|(position, arg)| {
            arg.into_string()
                .map_err(|bad| (position, bad.to_string_lossy().into_owned()))
        }),
    ).and_then(|argv| parser.parse(&argv));

    match parsed {
        // --help
        Ok(ParserOutput::Help(h)) => {
            // `print!` would panic if the reader has closed the pipe.
            std::process::exit(write_output(&mut std::io::stdout(), &h.text).into());
        }

        // --version
        Ok(ParserOutput::Version(v)) => {
            let line = format!("{}\n", v.version);
            std::process::exit(write_output(&mut std::io::stdout(), &line).into());
        }

        // Normal invocation
        Ok(ParserOutput::Parse(result)) => {
            run(result);
        }

        // Bad flags / missing required args — cli-builder formats the error
        Err(e) => {
            eprintln!("{e}");
            eprintln!("Run 'mosaic-compile --help' for usage.");
            std::process::exit(1);
        }
    }
}

// ===========================================================================
// Core logic
// ===========================================================================

/// Execute the compilation after cli-builder has parsed and validated argv.
fn run(result: cli_builder::types::ParseResult) {
    // ---- Subcommand dispatch ------------------------------------------------
    //
    // cli-builder reports the resolved command path as
    // `["mosaic-compile"]` for the root invocation and
    // `["mosaic-compile", "pkg"]` (etc.) for subcommands. We branch up front
    // because the package-build flow shares no logic with the single-file
    // compile path — different inputs, different outputs, different errors.
    if result.command_path.iter().any(|c| c == "pkg") {
        run_pkg(&result);
        return;
    }
    if result.command_path.iter().any(|c| c == "backends") {
        let native_only = result
            .flags
            .get("native")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        print!("{}", backends_listing(native_only));
        return;
    }

    let flags = &result.flags;
    let args = &result.arguments;

    // `--describe` runs before the --backend requirement: describing a
    // component's declared surface needs no backend, and demanding one
    // would be a papercut for every consumer of this output.
    //
    // `--describe` answers "what does this component declare?" from the real
    // mosmodel parser and exits. It needs only the interface, so it runs before
    // pipeline mode's three-flag requirement.
    //
    // It exists so that consumers stop re-deriving the answer. The component
    // docs site (#14026) needs every slot and its closed `one-of` value set to
    // generate a page; story-fixture validation (#14435) needs the same slot
    // names to reject a fixture naming a slot that does not exist. The
    // tempting shortcut for both is a regex over the .mil -- which would
    // re-implement part of mosmodel-compiler in a second language and drift
    // the moment the grammar changes, as it did twice recently (`one-of`, and
    // the slot_type ordering repair in #14067).
    if flags
        .get("describe")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        let interface =
            require_pipeline_flag("interface", flags.get("interface").and_then(|v| v.as_str()));
        let src = read_file_or_die(interface);
        let out = mosmodel_compiler::compile(&src).unwrap_or_else(|errs| {
            eprintln!("mosaic-compile: mosmodel error(s) in {interface}:");
            for e in errs {
                eprintln!("  {e:?}");
            }
            std::process::exit(1);
        });
        match describe_component_json(&out.component) {
            Ok(json) => println!("{json}"),
            Err(e) => {
                eprintln!("mosaic-compile: could not serialise component: {e}");
                std::process::exit(1);
            }
        }
        return;
    }

    // Required: --backend
    let backend = flags
        .get("backend")
        .and_then(|v| v.as_str())
        .unwrap_or_else(|| {
            eprintln!("mosaic-compile: --backend is required");
            std::process::exit(1);
        });

    // UI30: pipeline mode supports every emit-only backend. Paint also keeps
    // its legacy single-file SOURCE mode for back-compat, while pipeline mode
    // renders typed components directly to PNG bytes.
    //
    // Derived, not copied: the package backends (Electron reuses React's
    // component artifacts and has no pipeline form of its own) plus Paint.
    let allowed_backends: Vec<&str> = Backend::ALL
        .into_iter()
        .filter(|candidate| *candidate != Backend::Electron)
        .map(Backend::dir_name)
        .chain(["paint"])
        .collect();
    if !allowed_backends.contains(&backend) {
        eprintln!(
            "mosaic-compile: --backend must be one of {allowed:?}, got '{backend}'",
            allowed = allowed_backends,
        );
        std::process::exit(1);
    }

    // ---- Mode detection: legacy (.mosaic) vs. three-file pipeline -----------
    //
    // The CLI supports two mutually exclusive modes:
    //   * Legacy: a single positional SOURCE file (a `.mosaic` document).
    //   * Pipeline (UI23 / UI24): `--interface` and `--layout` point at `.mil`
    //     and `.mll` files; `--style` may additionally point at an `.msl` file.
    //
    // We detect the mode here. If both are present we reject the invocation;
    // if neither is present we reject as well. This keeps the user honest about
    // intent and produces a clearer error than "SOURCE file is required" when
    // they meant to use the pipeline flags.

    let interface_path = flags.get("interface").and_then(|v| v.as_str());
    let layout_path = flags.get("layout").and_then(|v| v.as_str());
    let style_path = flags.get("style").and_then(|v| v.as_str());
    let source_path = args.get("source").and_then(|v| v.as_str());
    let output_path = flags.get("output").and_then(|v| v.as_str());
    // UI30 --variant: layout-variant selector. Only used when --layout
    // points at a directory; resolved via resolve_layout_path() below.
    let variant = flags.get("variant").and_then(|v| v.as_str());
    // --emit-project: when set on a pipeline xaml build, emit a full
    // WinUI 3 host shell (csproj + App + MainWindow + manifest +
    // build.ps1 + README) alongside the component triple. Fix B1.
    let emit_project = flags
        .get("emit-project")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    // --strict-style: escalate the "style part matches no layout part" warning
    // (emitted for every build) into a hard error — for CI that wants to fail on
    // stale stylesheets. Off by default.
    let strict_style = flags
        .get("strict-style")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    // --strict-fixtures: a fixture value the backend cannot render is an error
    // rather than a warning (#15428). The MosaicBook story check passes it.
    let strict_fixtures = flags
        .get("strict-fixtures")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    // --package-manifest: when set, the .mll's component-reference
    // resolver auto-registers every name in [components].exports so
    // intra-package references work (e.g. Field → Input in
    // mosaic-pkg-toolkit). UI29-§4.4-style external dependencies
    // are NOT loaded yet — only the self-package's exports.
    let package_manifest_path = flags
        .get("package-manifest")
        .and_then(|v| v.as_str())
        .map(str::to_string);
    // UI34 --package-search-path: a list of directories (see
    // `split_package_search_path` for the separators)
    // to search for `mosaic-package.toml` manifests.  Used by the
    // package-reference resolver (resolver.rs) to locate packages
    // named in `pkg::P::C` references inside the consumer's layout.
    let package_search_path = flags
        .get("package-search-path")
        .and_then(|v| v.as_str())
        .map(str::to_string);

    let pipeline_any = interface_path.is_some() || layout_path.is_some() || style_path.is_some();

    if pipeline_any && source_path.is_some() {
        eprintln!(
            "mosaic-compile: cannot mix SOURCE (legacy mode) with \
             --interface/--layout/--style (pipeline mode); use one or the other"
        );
        std::process::exit(1);
    }

    if pipeline_any {
        // Pipeline mode — interface and layout are required; style is optional.
        let interface = require_pipeline_flag("interface", interface_path);
        let layout = require_pipeline_flag("layout", layout_path);
        run_pipeline(
            backend,
            interface,
            layout,
            style_path,
            variant,
            output_path,
            emit_project,
            strict_style,
            package_manifest_path.as_deref(),
            package_search_path.as_deref(),
            // Read here rather than reusing the binding below: that one is
            // declared after this branch returns, and it belongs to the legacy
            // single-file path.
            FixtureSource {
                path: flags.get("fixtures").and_then(|v| v.as_str()),
                strict: strict_fixtures,
            },
        );
        return;
    }

    // ---- Legacy mode -------------------------------------------------------
    let source_path = source_path.unwrap_or_else(|| {
        eprintln!(
            "mosaic-compile: provide either a SOURCE file (legacy single-file \
             mode) or both --interface and --layout (--style is optional in \
             pipeline mode); see --help"
        );
        std::process::exit(1);
    });

    // Optional flags
    let fixtures_path = flags.get("fixtures").and_then(|v| v.as_str());
    let css_path = flags.get("css").and_then(|v| v.as_str());

    // ---- Read and analyze the source file ------------------------------------

    let source_text = read_file_or_die(source_path);

    let mosaic_file = analyze(&source_text).unwrap_or_else(|e| {
        eprintln!("mosaic-compile: error analyzing {source_path}: {e}");
        std::process::exit(1);
    });

    let component_name = mosaic_file.component.name.clone();
    let vm = MosaicVM::new(mosaic_file);

    // ---- Dispatch to the selected backend ------------------------------------

    match backend {
        "webcomponent" => {
            let out = output_path
                .map(str::to_string)
                .unwrap_or_else(|| format!("{component_name}.js"));

            let renderer = WebComponentRenderer::new();
            let result = vm.run(renderer).unwrap_or_else(|e| {
                eprintln!("mosaic-compile: webcomponent backend error: {e}");
                std::process::exit(1);
            });

            write_file_or_die(&out, &result.output);
            eprintln!("Written: {out}");
        }

        "html" => {
            let out = output_path
                .map(str::to_string)
                .unwrap_or_else(|| format!("{component_name}.html"));

            // Load optional fixture JSON.
            let fixtures = if let Some(path) = fixtures_path {
                let raw = read_file_or_die(path);
                let val: serde_json::Value = serde_json::from_str(&raw).unwrap_or_else(|e| {
                    eprintln!("mosaic-compile: error parsing fixtures file {path}: {e}");
                    std::process::exit(1);
                });
                val.as_object().cloned().unwrap_or_default()
            } else {
                serde_json::Map::new()
            };

            // Load optional CSS, rejecting content that would break out of <style>.
            let css = css_path.map(|path| {
                let raw = read_file_or_die(path);
                mosaic_emit_html::sanitize_css(&raw).unwrap_or_else(|e| {
                    eprintln!(
                        "mosaic-compile: CSS file '{path}' rejected for security reasons: {e}"
                    );
                    std::process::exit(1);
                })
            });

            let renderer = HtmlRenderer::new(fixtures, css);
            let result = vm.run(renderer).unwrap_or_else(|e| {
                eprintln!("mosaic-compile: html backend error: {e}");
                std::process::exit(1);
            });

            write_file_or_die(&out, &result.output);
            eprintln!("Written: {out}");
        }

        "react" => {
            let out = output_path
                .map(str::to_string)
                .unwrap_or_else(|| format!("{component_name}.jsx"));

            let renderer = ReactRenderer::new();
            let result = vm.run(renderer).unwrap_or_else(|e| {
                eprintln!("mosaic-compile: react backend error: {e}");
                std::process::exit(1);
            });

            write_file_or_die(&out, &result.output);
            eprintln!("Written: {out}");
        }

        "paint" => {
            // The paint backend bypasses MosaicVM and calls mosaic-emit-paint
            // directly: Mosaic source → PaintScene → raster PNG bytes.
            //
            // Unlike the text-based backends (html, react, webcomponent), this
            // path produces binary output, so we use write_bytes_or_die instead
            // of write_file_or_die.
            let out = output_path
                .map(str::to_string)
                .unwrap_or_else(|| format!("{component_name}.png"));

            let png_bytes = mosaic_emit_paint::render_png_with_defaults(&source_text)
                .unwrap_or_else(|e| {
                    eprintln!("mosaic-compile: paint backend error: {e}");
                    std::process::exit(1);
                });

            write_bytes_or_die(&out, &png_bytes);
            eprintln!("Written: {out}");
        }

        other => {
            // Should not reach here — caught above.
            eprintln!("mosaic-compile: unknown backend '{other}'");
            std::process::exit(1);
        }
    }
}

// ===========================================================================
// Three-file pipeline (UI23 / UI24)
// ===========================================================================

/// Enforce that a pipeline flag is present; bail with a clear error otherwise.
///
/// The other two flags' presence is checked here too so the user gets one
/// message rather than three serial complaints.
fn require_pipeline_flag<'a>(name: &str, value: Option<&'a str>) -> &'a str {
    value.unwrap_or_else(|| {
        eprintln!(
            "mosaic-compile: --{name} is required in pipeline mode (with --interface and --layout; --style is optional)"
        );
        std::process::exit(1);
    })
}

/// Load the manifest named by `--package-manifest`.
///
/// A manifest that was asked for and cannot be loaded is an error, never
/// skipped: the reader's job is to refuse a misspelled key, and compiling
/// without the manifest would throw that refusal away.
fn load_package_manifest(path: &str) -> Result<MosaicPackage, String> {
    mosaic_package_manifest::parse_path(Path::new(path))
        .map_err(|error| format!("mosaic-compile: --package-manifest {path}: {error}"))
}

/// Build a `mosaic_emit_xaml::ComponentRegistry` that registers every
/// component exported by the active package's manifest — minus the
/// component currently being compiled (a component shouldn't reference
/// itself).
///
/// Returns `None` when there is no manifest (the user didn't pass
/// `--package-manifest`), or it exports nothing besides the current component.
///
/// The xmlns prefix derives from the manifest's `package.name`
/// (lowercase, drops the `mosaic-pkg-` prefix). `mosaic-pkg-toolkit`
/// → `toolkit`. The xmlns value derives from the active emitter's
/// C# namespace, since all components in the same package share a
/// generated namespace.
///
/// Fix for the self-reference gap that blocked Field from
/// referencing Input cleanly in `mosaic-pkg-toolkit`.
fn build_self_package_registry(
    manifest: Option<&MosaicPackage>,
    current_component: &str,
    csharp_namespace: &str,
) -> Option<mosaic_emit_xaml::ComponentRegistry> {
    let manifest = manifest?;
    let xmlns_prefix = manifest
        .package
        .name
        .strip_prefix("mosaic-pkg-")
        .unwrap_or(&manifest.package.name)
        .to_lowercase();
    let xmlns_value = format!("using:{csharp_namespace}");

    let mut reg = mosaic_emit_xaml::ComponentRegistry::new();
    for export in &manifest.components.exports {
        if export == current_component {
            // Self-self-reference is meaningless and would mask
            // recursion bugs at parse time.
            continue;
        }
        reg.register(
            export.as_str(),
            xmlns_prefix.as_str(),
            xmlns_value.as_str(),
            manifest.package.name.as_str(),
        );
    }
    if reg.is_empty() {
        // A single-export package, or every export is the current
        // component — no point handing the emitter an empty registry.
        None
    } else {
        Some(reg)
    }
}

/// Run the pipeline path: compile required `.mil` and `.mll` inputs plus an
/// optional `.msl` stylesheet using the pipeline-aware backend emitter.
///
/// Currently `--backend react` and `--backend xaml` are wired here; the
/// other backends (swiftui, qt) will follow when they're added. The legacy
/// `--backend X SOURCE.mosaic` path continues to work unchanged for any of
/// the four backends.
/// UI30 multi-layout — resolve `--layout` to a concrete file path.
///
/// **Decision table:**
///
/// | `--layout` is | `--variant` is | Result                                                        |
/// |---|---|---|
/// | file path     | any / none     | unchanged (back-compat; warn if variant is set)               |
/// | directory     | None           | `<dir>/<Component>.mll`                                       |
/// | directory     | `Some("desktop")` | `<dir>/<Component>.desktop.mll`, fallback `<Component>.mll`|
/// | directory     | `Some("touch")`   | `<dir>/<Component>.touch.mll`, fallback `<Component>.mll`  |
///
/// **Fallback rationale.** Per UI30 §3.1, a missing variant file falls
/// back to the bare `<Component>.mll` (the default variant). This lets
/// a touch host gracefully degrade to the desktop layout when no
/// touch-specific layout was authored. If BOTH the variant file AND
/// the bare default are missing, this function `std::process::exit(1)`s
/// with a clear error listing both paths tried.
///
/// **Why not just always exit on missing variant.** The fallback rule
/// is the multi-layout equivalent of CSS's `@media` cascade — most
/// components don't need every form factor, and forcing authors to
/// duplicate the desktop layout into every variant would defeat the
/// purpose. Authors who DO want strict-mode behavior can omit the
/// bare `<Component>.mll` and ship only the variant files; the
/// fallback then provably can't fire.
/// Report a stylesheet whose declared component name does not match the
/// interface it is being compiled against.
///
/// See `code/specs/mosstyle-slot-variants.md` §3.0.1. `StyleDef`'s own doc
/// comment already claims this invariant — "matches the `.mil` and `.mll`
/// component name" — but nothing enforced it, so a stylesheet naming the
/// wrong component compiled cleanly and produced an UNSTYLED component:
/// every part lookup misses, the build stays green, the output is wrong.
///
/// Returns `None` when the names agree, or the full diagnostic when they do
/// not. Split out from the caller so the message is unit-testable rather than
/// trapped behind a `process::exit`.
fn style_component_name_error(
    style_name: &str,
    component_name: &str,
    interface_path: &str,
    style_path: &str,
) -> Option<String> {
    if style_name == component_name {
        return None;
    }
    Some(format!(
        "mosaic-compile: stylesheet declares `style {style_name}` but the interface declares \
         `component {component_name}`.\n  interface:  {interface_path}\n  stylesheet: {style_path}\n\
         The names must match — a mismatched stylesheet styles nothing, because every part \
         lookup misses."
    ))
}

fn resolve_layout_path(layout_arg: &str, component_name: &str, variant: Option<&str>) -> String {
    // Defense-in-depth: validate component_name + variant against a
    // strict identifier shape before interpolating into path joins.
    // The mosmodel grammar already enforces PascalCase on component
    // declarations (`NAME` token = `[A-Za-z_][A-Za-z0-9_]*`) and the
    // CLI spec describes variant as a kebab-case identifier. Re-
    // checking here costs essentially nothing and would catch:
    //   - a grammar regression that admitted slashes / `..`
    //   - a future codepath that passed a synthetic component name
    //   - hostile `.mil` files in a hypothetical multi-tenant build
    //     server (out of scope today but cheap to guard against)
    // The shape we accept: ASCII letters, digits, `_`, `-`. No `/`,
    // no `.`, no null bytes, no `..`, no shell metacharacters.
    fn is_safe_segment(s: &str) -> bool {
        !s.is_empty()
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    }
    if !is_safe_segment(component_name) {
        eprintln!(
            "mosaic-compile: refusing to resolve layout for component name \
             '{component_name}' — must be ASCII alphanumeric / _ / -. This \
             usually means the .mil grammar admitted a name it shouldn't \
             have; please file a bug."
        );
        std::process::exit(1);
    }
    if let Some(v) = variant {
        if v != "default" && !is_safe_segment(v) {
            eprintln!(
                "mosaic-compile: --variant '{v}' contains characters outside \
                 the allowed ASCII alphanumeric / _ / - set"
            );
            std::process::exit(1);
        }
    }

    let path = Path::new(layout_arg);

    // File-path mode — unchanged behavior. If --variant is set we warn
    // (it's ignored when --layout points at a file) but proceed normally.
    if path.is_file() {
        if variant.is_some() {
            eprintln!(
                "mosaic-compile: warning: --variant is ignored when --layout \
                 points at a file (only meaningful with directory --layout); \
                 using {layout_arg} verbatim"
            );
        }
        return layout_arg.to_string();
    }

    // Directory mode — UI30 resolution.
    if !path.is_dir() {
        eprintln!(
            "mosaic-compile: --layout '{layout_arg}' is neither a file nor a \
             directory (does it exist?)"
        );
        std::process::exit(1);
    }

    // The reserved variant string `default` is the same as omitting
    // --variant entirely; per spec §3.2 it cannot appear in a filename
    // (`Grid.default.mll` would be redundant with `Grid.mll`).
    let want_variant = variant.filter(|v| *v != "default");

    // Try `<dir>/<Component>.<variant>.mll` first.
    if let Some(v) = want_variant {
        let candidate = path.join(format!("{component_name}.{v}.mll"));
        if candidate.is_file() {
            return candidate.to_string_lossy().into_owned();
        }
    }

    // Fallback: bare `<dir>/<Component>.mll`.
    let bare = path.join(format!("{component_name}.mll"));
    if bare.is_file() {
        return bare.to_string_lossy().into_owned();
    }

    // Neither found — error with a clear "looked for these paths" message.
    let tried: Vec<String> = match want_variant {
        Some(v) => vec![
            format!("{component_name}.{v}.mll"),
            format!("{component_name}.mll"),
        ],
        None => vec![format!("{component_name}.mll")],
    };
    eprintln!(
        "mosaic-compile: no layout file for component '{component_name}'\
         {variant_suffix} in {layout_arg}\n  looked for: {tried}",
        variant_suffix = match want_variant {
            Some(v) => format!(" with variant '{v}'"),
            None => String::new(),
        },
        tried = tried.join(", "),
    );
    std::process::exit(1);
}

// The pipeline entry point threads all CLI-derived inputs (backend selector, the
// source paths, output path, and emit flags) into one call; a struct would
// only relocate the same set of independent CLI arguments.
#[allow(clippy::too_many_arguments)]
fn run_pipeline(
    backend: &str,
    interface_path: &str,
    layout_path: &str,
    style_path: Option<&str>,
    variant: Option<&str>,
    output_path: Option<&str>,
    emit_project: bool,
    strict_style: bool,
    package_manifest_path: Option<&str>,
    package_search_path: Option<&str>,
    fixtures: FixtureSource<'_>,
) {
    // -- 0. Load the package manifest ---------------------------------------
    //
    // Once, up front and for every backend, including those that do not yet
    // read it: a typo in it should not wait for a particular target.
    let package_manifest = package_manifest_path.map(|path| {
        load_package_manifest(path).unwrap_or_else(|error| {
            eprintln!("{error}");
            std::process::exit(1);
        })
    });

    // -- 1. Compile the mosmodel interface ----------------------------------
    //
    // The mosmodel compiler emits a JSON descriptor that the moslayout
    // compiler uses to validate slot/emit references.
    let interface_src = read_file_or_die(interface_path);
    let mosmodel_out = mosmodel_compiler::compile(&interface_src).unwrap_or_else(|errs| {
        eprintln!("mosaic-compile: mosmodel error(s) in {interface_path}:");
        for e in errs {
            eprintln!("  {e:?}");
        }
        std::process::exit(1);
    });

    // -- 1b. Resolve the layout file (UI30 multi-layout) -------------------
    //
    // When `--layout` is a file path, this is a no-op (back-compat with
    // every existing build script). When it's a directory, we resolve
    // <Component>.<variant>.mll inside it with fallback to bare
    // <Component>.mll. See `resolve_layout_path` for the rules.
    let resolved_layout_path =
        resolve_layout_path(layout_path, &mosmodel_out.component.component, variant);

    // -- 2. Compile the moslayout file --------------------------------------
    //
    // We pass the descriptor JSON so the moslayout compiler can check that
    // every `@slot` and `emit onX` reference resolves correctly.
    let layout_path = resolved_layout_path.as_str();
    let layout_src = read_file_or_die(layout_path);

    // -- 2b. UI34 — resolve `pkg::P::C` qualified references -------------
    //
    // Walk the freshly-parsed `LayoutDef` and substitute every qualified
    // reference with the package's resolved sub-tree.  After this pass
    // the layout contains only kernel primitives and same-file local
    // references — exactly the surface every backend emitter already
    // handles.  The resolver is a no-op when the consumer's layout
    // contains zero `pkg::` references, so unqualified-only builds
    // (every pre-UI34 demo) are byte-identical to before.
    //
    // Search paths: explicit `--package-search-path` wins; otherwise
    // we default to `code/packages/` (and, if present, `code/packages/mosaic/`
    // — where the mosaic-pkg-* component family lives) relative to the cwd,
    // which makes monorepo builds work out of the box.  The default is empty
    // (no search) only when neither directory exists, so single-file
    // projects without any packages do not pay an I/O cost.
    let search_paths: Vec<PathBuf> = match package_search_path {
        Some(s) => split_package_search_path(s, cfg!(windows)),
        None => {
            let base = PathBuf::from("code/packages");
            let mut paths = Vec::new();
            if base.is_dir() {
                paths.push(base.clone());
            }
            let mosaic = base.join("mosaic");
            if mosaic.is_dir() {
                paths.push(mosaic);
            }
            paths
        }
    };
    // -- 3. Compose package layout + style ----------------------------------
    //
    // The shared package-composition path resolves qualified dependency
    // layouts, rebuilds the resolved part map, and merges dependency styles
    // before any backend sees the component. Package and standalone builds
    // therefore consume identical composed IR.
    let component_name = mosmodel_out.component.component.clone();
    // A Mosaic component's visual style is optional. Keep the composition and
    // emitter contracts uniform by supplying an empty, correctly named style
    // definition when the caller omits --style. Dependency styles can still be
    // merged by the shared package-composition path below.
    let style_src = style_path
        .map(read_file_or_die)
        .unwrap_or_else(|| format!("style {component_name} {{ }}"));
    let style_label = style_path.unwrap_or("<implicit empty stylesheet>");

    // -- 3a-pre. The stylesheet must name the same component as the .mil ----
    //
    // See code/specs/mosstyle-slot-variants.md §3.0.1. `StyleDef`'s own doc
    // comment already claims this invariant ("matches the `.mil` and `.mll`
    // component name") — nothing enforced it.
    //
    // A stylesheet naming the wrong component compiles cleanly and produces an
    // UNSTYLED component, because every part lookup misses. Green build, wrong
    // output: the same failure shape as a silently dropped style property.
    //
    // Checked against the RAW stylesheet, before package composition merges in
    // dependency styles, so the error names what the author actually wrote.
    // A parse failure here is left alone — the real compile below reports it
    // with proper diagnostics.
    if let Some(style_path) = style_path {
        if let Ok(raw_style) = mosstyle_compiler::compile(&style_src, None) {
            if let Some(error) = style_component_name_error(
                &raw_style.def.component_name,
                &component_name,
                interface_path,
                style_path,
            ) {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
    }
    let local_package = if matches!(backend, "html" | "webcomponent" | "react" | "paint") {
        package_manifest_path
            .zip(package_manifest.clone())
            .map(|(path, manifest)| {
                let root = Path::new(path)
                    .parent()
                    .filter(|parent| !parent.as_os_str().is_empty())
                    .unwrap_or_else(|| Path::new("."))
                    .to_path_buf();
                // Package composition currently has no Paint artifact target. Its
                // backend selector is used to choose platform token overrides,
                // while Paint consumes the composed typed tree directly. Use the
                // HTML token profile as the defined Paint snapshot fallback;
                // this does not claim that Paint renders HTML artifacts.
                let backend = if backend == "paint" {
                    Backend::Html
                } else {
                    pkg_backend_from_str(backend)
                        .expect("pipeline backend must map to package backend")
                };
                (manifest, root, backend)
            })
    } else {
        None
    };
    let composed = match &local_package {
        Some((manifest, package_root, package_backend)) => compose_component_with_model_in_package(
            &component_name,
            mosmodel_out,
            &layout_src,
            &style_src,
            &search_paths,
            None,
            package_root,
            manifest,
            *package_backend,
        ),
        None => compose_component_with_model(
            &component_name,
            mosmodel_out,
            &layout_src,
            &style_src,
            &search_paths,
            None,
        ),
    }
    .unwrap_or_else(|error| {
        eprintln!("mosaic-compile: package composition failed for {component_name}: {error}");
        std::process::exit(1);
    });
    let mosmodel_out = composed.model;
    let layout_out = composed.layout;
    let style_def = composed.style;

    // -- 3b. Warn on style parts that match no layout part ------------------
    //
    // `mosstyle_compiler::validate` (run inside `compile` above) is deliberately
    // lenient about sub-path part names: it only checks the top-level segment,
    // so a stylesheet that writes `sheet/cell` when the resolved composition
    // exports a flat `cell` compiles cleanly — yet the emitter styles `cell`, so
    // `sheet/cell` targets nothing and the element renders UNSTYLED. That is
    // exactly how the VisiCalc light-theme grid silently lost its gridlines
    // (Grid.light.msl used the legacy `sheet/cell` naming). Surface it here so
    // the typo can't hide: a warning by default, a hard error under
    // --strict-style for CI that wants to fail on stale stylesheets.
    let unmatched = mosstyle_compiler::unmatched_parts(&style_def, Some(&layout_out.part_map_json));
    if !unmatched.is_empty() {
        let component = &layout_out.def.component_name;
        for u in &unmatched {
            let hint = match &u.suggestion {
                Some(s) => format!(
                    " — did you mean `{s}`? (`{s}` is an exported part; the emitter targets flat part names)"
                ),
                None => String::new(),
            };
            eprintln!(
                "mosaic-compile: warning: style part `{}` in {style_label} matches no part \
                 exported by component `{component}` — it will not be styled{hint}",
                u.name
            );
        }
        if strict_style {
            eprintln!(
                "mosaic-compile: --strict-style: {} unmatched style part(s) — failing.",
                unmatched.len()
            );
            std::process::exit(1);
        }
    }

    // -- 4. Branch on backend. React emits one .tsx file; XAML emits a
    // triple (.xaml, .xaml.cs, .Event.cs) plus zero-or-more RowVm .cs
    // files (one per `For` block).
    match backend {
        "react" => {
            // UI32-K-react: route through `from_pipeline_with_options`
            // so the `--emit-project` flag activates the Vite shell
            // emission. Bare invocation (emit_project: false) is
            // behaviourally identical to the pre-UI32 single-file
            // path — same TSX bytes, same exit code.
            let react_opts = mosaic_emit_react::pipeline::EmitOptions {
                emit_project,
                // Fixtures replace the generated fallback props in main.tsx --
                // what the project renders before a host supplies anything,
                // and therefore what a component page or demo app shows
                // (#14459).
                slot_values: pipeline_slot_values(fixtures, ListFixtures::Json),
                ..Default::default()
            };
            let result = mosaic_emit_react::pipeline::from_pipeline_with_options(
                &mosmodel_out.component,
                &layout_out.def,
                &style_def,
                &react_opts,
            )
            .unwrap_or_else(|e| {
                eprintln!("mosaic-compile: react pipeline emit error: {e}");
                std::process::exit(1);
            });
            let out = output_path
                .map(str::to_string)
                .unwrap_or_else(|| format!("{}.tsx", result.component_name));
            write_file_or_die(&out, &result.output);
            eprintln!("Written: {out}");

            // UI32-K-react: when --emit-project is on, write the
            // five Vite shell side-files into the same directory
            // as the component TSX. Mirrors the XAML path below.
            if let Some(proj) = &result.project {
                let side_file_path = |relative: &str| -> String {
                    match std::path::Path::new(&out).parent() {
                        Some(p) if !p.as_os_str().is_empty() => {
                            p.join(relative).to_string_lossy().into_owned()
                        }
                        _ => relative.to_string(),
                    }
                };
                // Flat side-files: package.json / vite.config.ts /
                // tsconfig.json / index.html / README.md sit next to the .tsx.
                let flat: [(String, &str); 5] = [
                    (side_file_path("package.json"), &proj.package_json),
                    (side_file_path("vite.config.ts"), &proj.vite_config),
                    (side_file_path("tsconfig.json"), &proj.tsconfig_json),
                    (side_file_path("index.html"), &proj.index_html),
                    (side_file_path("README.md"), &proj.readme),
                ];
                for (path, src) in &flat {
                    write_file_or_die(path, src);
                    eprintln!("Written: {path}");
                }
                // src/main.tsx is nested per Vite convention.
                let main_tsx_path = side_file_path("src/main.tsx");
                if let Some(parent) = std::path::Path::new(&main_tsx_path).parent() {
                    if !parent.as_os_str().is_empty() {
                        if let Err(e) = std::fs::create_dir_all(parent) {
                            eprintln!("mosaic-compile: failed to create {}: {e}", parent.display());
                            std::process::exit(1);
                        }
                    }
                }
                write_file_or_die(&main_tsx_path, &proj.main_tsx);
                eprintln!("Written: {main_tsx_path}");
            }
        }
        "xaml" => {
            let opts = mosaic_emit_xaml::EmitOptions {
                emit_project,
                slot_values: pipeline_slot_values(fixtures, ListFixtures::Json),
                ..Default::default()
            };
            // Build the component registry: auto-register every name
            // in the active package's [components].exports so the .mll
            // can reference its siblings (UI29 §4.4 ish — but for the
            // SELF package, not external dependencies). Skips the
            // currently-being-compiled component to avoid a useless
            // self-self-reference.
            let registry = build_self_package_registry(
                package_manifest.as_ref(),
                &mosmodel_out.component.component,
                &opts.namespace,
            );
            let result = mosaic_emit_xaml::from_pipeline(
                &mosmodel_out.component,
                &layout_out.def,
                &style_def,
                registry.as_ref(),
                &opts,
            )
            .unwrap_or_else(|e| {
                eprintln!("mosaic-compile: xaml pipeline emit error: {e}");
                std::process::exit(1);
            });
            // `output_path` is treated as a *base* for the three (or
            // more) generated files. Default base = the component name.
            let base = output_path
                .map(str::to_string)
                .unwrap_or_else(|| result.component_name.clone());
            // Strip a trailing `.xaml` if the user passed e.g. `Grid.xaml`
            // so the C# files don't end up as `Grid.xaml.xaml.cs`.
            let base = base
                .strip_suffix(".xaml")
                .map(str::to_string)
                .unwrap_or(base);

            let xaml_path = format!("{base}.xaml");
            let cs_path = format!("{base}.xaml.cs");
            let evt_path = format!("{base}.Event.cs");
            write_file_or_die(&xaml_path, &result.xaml);
            write_file_or_die(&cs_path, &result.code_behind);
            write_file_or_die(&evt_path, &result.events);
            eprintln!("Written: {xaml_path}");
            eprintln!("Written: {cs_path}");
            eprintln!("Written: {evt_path}");
            // Per-For RowVm files (PR-2). One side-file per For block.
            //
            // Helper: place a side-file next to the .xaml file (same
            // directory as `base`).
            let side_file_path = |filename: &str| -> String {
                match base.rfind(['/', '\\']) {
                    Some(idx) => format!("{}/{}", &base[..idx], filename),
                    None => filename.to_string(),
                }
            };
            for vm in &result.for_view_models {
                let rv_path = side_file_path(&vm.filename);
                write_file_or_die(&rv_path, &vm.source);
                eprintln!("Written: {rv_path}");
            }
            // PR-2 (Fix A5): if BoolToVisibilityConverter.cs was
            // emitted, write it alongside.
            for helper in &result.if_helpers {
                let path = side_file_path(&helper.filename);
                write_file_or_die(&path, &helper.source);
                eprintln!("Written: {path}");
            }
            // Fix B1: --emit-project — full WinUI 3 host shell.
            if let Some(proj) = &result.project {
                let component = &result.component_name;
                let writes: [(String, &str); 8] = [
                    (side_file_path("global.json"), &proj.global_json),
                    (side_file_path(&format!("{component}.csproj")), &proj.csproj),
                    (side_file_path("App.xaml"), &proj.app_xaml),
                    (side_file_path("App.xaml.cs"), &proj.app_xaml_cs),
                    (side_file_path("MainWindow.xaml"), &proj.main_window_xaml),
                    (side_file_path("MainWindow.xaml.cs"), &proj.main_window_cs),
                    (side_file_path("app.manifest"), &proj.package_manifest),
                    (side_file_path("build.ps1"), &proj.build_script),
                ];
                for (path, src) in &writes {
                    write_file_or_die(path, src);
                    eprintln!("Written: {path}");
                }
                let readme_path = side_file_path("README.md");
                write_file_or_die(&readme_path, &proj.readme);
                eprintln!("Written: {readme_path}");
            }
        }
        "paint" => {
            // Paint is the binary counterpart to the text emitters above. The
            // typed entry point lets repository components and their authored
            // story fixtures render without reconstructing legacy .mosaic
            // source or requiring a native platform toolchain.
            let slot_values = pipeline_slot_values(fixtures, ListFixtures::NotRendered);
            let png_bytes = mosaic_emit_paint::render_png_from_pipeline_with_slot_values(
                &mosmodel_out.component,
                &layout_out.def,
                &style_def,
                &slot_values,
                400.0,
                300.0,
            )
            .unwrap_or_else(|e| {
                eprintln!("mosaic-compile: paint pipeline emit error: {e}");
                std::process::exit(1);
            });
            let out = output_path
                .map(str::to_string)
                .unwrap_or_else(|| format!("{}.png", mosmodel_out.component.component));
            write_bytes_or_die(&out, &png_bytes);
            eprintln!("Written: {out}");
        }
        // -------- HTML / WebComponent / SwiftUI / Qt / Flutter -------------
        //
        // All five share the same "single-file output" shape: each
        // backend's `pipeline::from_pipeline` returns one string, we
        // write it to `output_path` (or `<Component>.<ext>` if omitted).
        // Output extensions per backend match the artifact-builder.
        "html" => {
            // UI32-K-html: route through `from_pipeline_with_options`
            // so the `--emit-project` flag activates the standalone-
            // HTML shell emission. Bare invocation (emit_project:
            // false) is byte-identical to pre-UI32 behaviour — same
            // .html fragment, same exit code.
            // Fixtures (#14459). Pipeline mode ignored --fixtures entirely
            // until now: the flag was read at the top of main but only ever
            // consumed by the LEGACY single-file html arm, so a three-file
            // component -- which is every component in this repository --
            // could not be given slot values at all. MosaicBook could load a
            // story and never make it render.
            let html_opts = mosaic_emit_html::pipeline::EmitOptions {
                emit_project,
                slot_values: pipeline_slot_values(fixtures, ListFixtures::Json),
            };
            let result = mosaic_emit_html::pipeline::from_pipeline_with_options(
                &mosmodel_out.component,
                &layout_out.def,
                &style_def,
                &html_opts,
            )
            .unwrap_or_else(|e| {
                eprintln!("mosaic-compile: html pipeline emit error: {e}");
                std::process::exit(1);
            });
            let out = output_path
                .map(str::to_string)
                .unwrap_or_else(|| format!("{}.html", result.component_name));
            write_file_or_die(&out, &result.output);
            eprintln!("Written: {out}");

            // UI32-K-html: when --emit-project is on, write the two
            // shell side-files (index.html + README.md) flat next to
            // the component .html fragment.
            if let Some(proj) = &result.project {
                let side_file_path = |relative: &str| -> String {
                    match std::path::Path::new(&out).parent() {
                        Some(p) if !p.as_os_str().is_empty() => {
                            p.join(relative).to_string_lossy().into_owned()
                        }
                        _ => relative.to_string(),
                    }
                };
                // Same defect the webcomponent arm had: index.html loads
                // `<script type="module" src="./main.js">` and main.js was built and
                // never written, so an emitted html project 404'd on its own entry point
                // and never hydrated its {{slot}} markers. Missed on the first pass
                // because only the webcomponent arm was checked.
                let flat: [(String, &str); 3] = [
                    (side_file_path("index.html"), &proj.index_html),
                    (side_file_path("main.js"), &proj.main_js),
                    (side_file_path("README.md"), &proj.readme),
                ];
                for (path, src) in &flat {
                    write_file_or_die(path, src);
                    eprintln!("Written: {path}");
                }
            }
        }
        "webcomponent" => {
            // UI32-K-webcomp: route through `from_pipeline_with_options`
            // so the `--emit-project` flag activates the standalone-
            // HTML shell. Bare invocation (emit_project: false) is
            // byte-identical to pre-UI32 behaviour — same .js, no
            // new files.
            let wc_opts = mosaic_emit_webcomponent::pipeline::EmitOptions {
                emit_project,
                // Fixtures replace the per-slot fallbacks in the emitted slot
                // table, so a story changes what the element renders (#14459).
                slot_values: pipeline_slot_values(fixtures, ListFixtures::Json),
            };
            let result = mosaic_emit_webcomponent::pipeline::from_pipeline_with_options(
                &mosmodel_out.component,
                &layout_out.def,
                &style_def,
                &wc_opts,
            )
            .unwrap_or_else(|e| {
                eprintln!("mosaic-compile: webcomponent pipeline emit error: {e}");
                std::process::exit(1);
            });
            let out = output_path
                .map(str::to_string)
                .unwrap_or_else(|| format!("{}.js", result.component_name));
            write_file_or_die(&out, &result.output);
            eprintln!("Written: {out}");

            // UI32-K-webcomp: when --emit-project is on, write the
            // two shell side-files (index.html + README.md) flat
            // next to the component .js.
            if let Some(proj) = &result.project {
                let side_file_path = |relative: &str| -> String {
                    match std::path::Path::new(&out).parent() {
                        Some(p) if !p.as_os_str().is_empty() => {
                            p.join(relative).to_string_lossy().into_owned()
                        }
                        _ => relative.to_string(),
                    }
                };
                // main.js was built and then never written, while the emitted index.html
                // loads it with `<script type="module" src="./main.js">` -- so an emitted
                // project 404'd on its own entry point and the custom element never
                // initialised. The artifact builder writes all three; this path wrote two.
                // Found while wiring story fixtures into the slot table main.js carries.
                let flat: [(String, &str); 3] = [
                    (side_file_path("index.html"), &proj.index_html),
                    (side_file_path("main.js"), &proj.main_js),
                    (side_file_path("README.md"), &proj.readme),
                ];
                for (path, src) in &flat {
                    write_file_or_die(path, src);
                    eprintln!("Written: {path}");
                }
            }
        }
        "swiftui" => {
            // UI32-K-swiftui: route through from_pipeline_with_options
            // so --emit-project activates the SwiftPM macOS shell.
            // Bare invocation is byte-identical to pre-UI32.
            let sw_opts = mosaic_emit_swiftui::pipeline::EmitOptions {
                // Fixtures replace the generated fallback the app uses before a
                // host attaches, so a story changes what a demo app shows (#14459).
                slot_values: pipeline_slot_values(fixtures, ListFixtures::Json),
                emit_project,
                ..Default::default()
            };
            let result = mosaic_emit_swiftui::pipeline::from_pipeline_with_options(
                &mosmodel_out.component,
                &layout_out.def,
                &style_def,
                &sw_opts,
            )
            .unwrap_or_else(|e| {
                eprintln!("mosaic-compile: swiftui pipeline emit error: {e}");
                std::process::exit(1);
            });
            let out = output_path
                .map(str::to_string)
                .unwrap_or_else(|| format!("{}.swift", result.component_name));
            write_file_or_die(&out, &result.output);
            eprintln!("Written: {out}");

            // UI32-K-swiftui: emit Package.swift + README.md flat;
            // Sources/App/App.swift nested per SwiftPM convention.
            if let Some(proj) = &result.project {
                let side_file_path = |relative: &str| -> String {
                    match std::path::Path::new(&out).parent() {
                        Some(p) if !p.as_os_str().is_empty() => {
                            p.join(relative).to_string_lossy().into_owned()
                        }
                        _ => relative.to_string(),
                    }
                };
                let flat: [(String, &str); 2] = [
                    (side_file_path("Package.swift"), &proj.package_swift),
                    (side_file_path("README.md"), &proj.readme),
                ];
                for (path, src) in &flat {
                    write_file_or_die(path, src);
                    eprintln!("Written: {path}");
                }
                let app_swift_path = side_file_path("Sources/App/App.swift");
                if let Some(parent) = std::path::Path::new(&app_swift_path).parent() {
                    if !parent.as_os_str().is_empty() {
                        if let Err(e) = std::fs::create_dir_all(parent) {
                            eprintln!("mosaic-compile: failed to create {}: {e}", parent.display());
                            std::process::exit(1);
                        }
                    }
                }
                write_file_or_die(&app_swift_path, &proj.app_swift);
                eprintln!("Written: {app_swift_path}");
            }
        }
        "qt" => {
            // UI32-K-qt: route through `from_pipeline_with_options`
            // so --emit-project activates the Qt6 + CMake shell.
            // Bare invocation is byte-identical to pre-UI32.
            let qt_opts = mosaic_emit_qt::pipeline::EmitOptions {
                emit_project,
                slot_values: pipeline_slot_values(fixtures, ListFixtures::Json),
                ..Default::default()
            };
            let result = mosaic_emit_qt::pipeline::from_pipeline_with_options(
                &mosmodel_out.component,
                &layout_out.def,
                &style_def,
                &qt_opts,
            )
            .unwrap_or_else(|e| {
                eprintln!("mosaic-compile: qt pipeline emit error: {e}");
                std::process::exit(1);
            });
            let out = output_path
                .map(str::to_string)
                .unwrap_or_else(|| format!("{}.qml", result.component_name));
            write_file_or_die(&out, &result.output);
            eprintln!("Written: {out}");

            // UI32-K-qt: emit CMakeLists.txt + main.cpp + qmldir +
            // README.md flat next to the .qml.
            if let Some(proj) = &result.project {
                let side_file_path = |relative: &str| -> String {
                    match std::path::Path::new(&out).parent() {
                        Some(p) if !p.as_os_str().is_empty() => {
                            p.join(relative).to_string_lossy().into_owned()
                        }
                        _ => relative.to_string(),
                    }
                };
                let flat: [(String, &str); 4] = [
                    (side_file_path("CMakeLists.txt"), &proj.cmake_lists),
                    (side_file_path("main.cpp"), &proj.main_cpp),
                    (side_file_path("qmldir"), &proj.qmldir),
                    (side_file_path("README.md"), &proj.readme),
                ];
                for (path, src) in &flat {
                    write_file_or_die(path, src);
                    eprintln!("Written: {path}");
                }
            }
        }
        "flutter" => {
            // UI32-K-flutter: route through `from_pipeline_with_options`
            // so --emit-project activates the Flutter app shell.
            // Bare invocation is byte-identical to pre-UI32.
            let fl_opts = mosaic_emit_flutter::pipeline::EmitOptions {
                emit_project,
                slot_values: pipeline_slot_values(fixtures, ListFixtures::Json),
                ..Default::default()
            };
            let result = mosaic_emit_flutter::pipeline::from_pipeline_with_options(
                &mosmodel_out.component,
                &layout_out.def,
                &style_def,
                &fl_opts,
            )
            .unwrap_or_else(|e| {
                eprintln!("mosaic-compile: flutter pipeline emit error: {e}");
                std::process::exit(1);
            });
            let out = output_path
                .map(str::to_string)
                .unwrap_or_else(|| format!("{}.dart", result.component_name));
            write_file_or_die(&out, &result.output);
            eprintln!("Written: {out}");

            // UI32-K-flutter: emit pubspec.yaml + README.md flat
            // next to .dart; lib/main.dart nested per Flutter
            // convention.
            if let Some(proj) = &result.project {
                let side_file_path = |relative: &str| -> String {
                    match std::path::Path::new(&out).parent() {
                        Some(p) if !p.as_os_str().is_empty() => {
                            p.join(relative).to_string_lossy().into_owned()
                        }
                        _ => relative.to_string(),
                    }
                };
                let flat: [(String, &str); 3] = [
                    (side_file_path("pubspec.yaml"), &proj.pubspec_yaml),
                    (
                        side_file_path("analysis_options.yaml"),
                        &proj.analysis_options_yaml,
                    ),
                    (side_file_path("README.md"), &proj.readme),
                ];
                for (path, src) in &flat {
                    write_file_or_die(path, src);
                    eprintln!("Written: {path}");
                }
                let main_dart_path = side_file_path("lib/main.dart");
                if let Some(parent) = std::path::Path::new(&main_dart_path).parent() {
                    if !parent.as_os_str().is_empty() {
                        if let Err(e) = std::fs::create_dir_all(parent) {
                            eprintln!("mosaic-compile: failed to create {}: {e}", parent.display());
                            std::process::exit(1);
                        }
                    }
                }
                write_file_or_die(&main_dart_path, &proj.main_dart);
                eprintln!("Written: {main_dart_path}");
                let widget_test_path = side_file_path("test/widget_test.dart");
                if let Some(parent) = std::path::Path::new(&widget_test_path).parent() {
                    if !parent.as_os_str().is_empty() {
                        if let Err(e) = std::fs::create_dir_all(parent) {
                            eprintln!("mosaic-compile: failed to create {}: {e}", parent.display());
                            std::process::exit(1);
                        }
                    }
                }
                write_file_or_die(&widget_test_path, &proj.widget_test_dart);
                eprintln!("Written: {widget_test_path}");
            }
        }
        "compose" => {
            // mosaic-emit-compose v0.1.0 — Jetpack Compose /
            // Compose Multiplatform Kotlin codegen.  Targets both
            // Android (Jetpack Compose) and Desktop / iOS / Web
            // (Compose Multiplatform) from the same `.kt` output.
            //
            // EM-6 (#14704): `--fixtures` reach the `--emit-project` shell,
            // as on every other pipeline backend (#14459). The shell is the
            // permissive desktop project `pkg --emit-project` writes, built by
            // the same generator. The values are computed even without the
            // shell, so `--strict-fixtures` refuses a value that cannot apply.
            let slot_values = pipeline_slot_values(fixtures, ListFixtures::Json);
            let result = mosaic_emit_compose::from_pipeline(
                &mosmodel_out.component,
                &layout_out.def,
                &style_def,
            )
            .unwrap_or_else(|e| {
                eprintln!("mosaic-compile: compose pipeline emit error: {e}");
                std::process::exit(1);
            });
            let out = output_path
                .map(str::to_string)
                .unwrap_or_else(|| format!("{}.kt", result.component_name));
            write_file_or_die(&out, &result.output);
            eprintln!("Written: {out}");

            if emit_project {
                let base = std::path::Path::new(&out)
                    .parent()
                    .filter(|p| !p.as_os_str().is_empty())
                    .map(std::path::Path::to_path_buf);
                for (relative, contents) in
                    mosaic_package_artifact_builder::compose_pipeline_project_files(
                        &result.component_name,
                        &result.output,
                        &mosmodel_out.component.slots,
                        &slot_values,
                    )
                    .unwrap_or_else(|e| {
                        eprintln!("mosaic-compile: compose project shell error: {e}");
                        std::process::exit(1);
                    })
                {
                    let path = match &base {
                        Some(dir) => dir.join(&relative),
                        None => std::path::PathBuf::from(&relative),
                    };
                    if let Some(parent) = path.parent() {
                        if !parent.as_os_str().is_empty() {
                            if let Err(e) = std::fs::create_dir_all(parent) {
                                eprintln!(
                                    "mosaic-compile: failed to create {}: {e}",
                                    parent.display()
                                );
                                std::process::exit(1);
                            }
                        }
                    }
                    let path = path.to_string_lossy().into_owned();
                    write_file_or_die(&path, &contents);
                    eprintln!("Written: {path}");
                }
            }
        }
        _ => {
            eprintln!("mosaic-compile: unsupported pipeline backend '{backend}'");
            std::process::exit(1);
        }
    }
}

/// Shared helper for backends whose pipeline emit produces a single
/// output file. Resolves the output path (override or default
/// `<Component>.<ext>`), writes the bytes, and logs to stderr.
///
/// Splitting this out keeps the per-backend match arms one-liner-like
/// — pre-UI30 the React arm was the only single-file path, but with
/// HTML/WebComponent/SwiftUI/Qt/Flutter all wired the same way, a
/// shared helper avoids five copies of the same write+log boilerplate.
// Currently unused: the per-backend match arms still inline their write+log.
// Kept as the intended shared single-file emit helper for those arms to adopt.
#[allow(dead_code)]
fn emit_single_file<E: std::fmt::Display>(
    backend: &str,
    output_path: Option<&str>,
    component_name: &str,
    ext: &str,
    result: Result<String, E>,
) {
    let body = result.unwrap_or_else(|e| {
        eprintln!("mosaic-compile: {backend} pipeline emit error: {e}");
        std::process::exit(1);
    });
    let out = output_path
        .map(str::to_string)
        .unwrap_or_else(|| format!("{component_name}.{ext}"));
    write_file_or_die(&out, &body);
    eprintln!("Written: {out}");
}

// ===========================================================================
// `pkg` subcommand — package-artifact build (UI29 §4.3)
// ===========================================================================

/// The `--backend` names, `|`-joined for error messages: derived from
/// `Backend::ALL`, never a copy (the CLI spec's `enum_values` is pinned to
/// the same list by `cli_spec_backend_values_are_backend_all`).
fn pkg_backends() -> String {
    Backend::ALL.map(Backend::dir_name).join("|")
}

/// `mosaic-compile backends [--native]`: one backend name per line, in
/// `Backend::ALL` order. Build scripts read this so their matrices cannot
/// drift from the compiler's (Venture's and Engram's each kept a copy).
fn backends_listing(native_only: bool) -> String {
    Backend::ALL
        .into_iter()
        .filter(|backend| !native_only || backend.is_native())
        .map(|backend| format!("{}\n", backend.dir_name()))
        .collect()
}

fn pkg_backend_from_str(value: &str) -> Option<Backend> {
    Backend::from_dir_name(value)
}

fn pkg_profile_from_str(value: &str) -> Option<BuildProfile> {
    match value {
        "permissive" => Some(BuildProfile::Permissive),
        "native-complete" => Some(BuildProfile::NativeComplete),
        _ => None,
    }
}

/// Drive `mosaic_package_artifact_builder::build_package` from the CLI.
///
/// Spec (mosaic-compile.json):
///
/// ```text
/// mosaic-compile pkg <PACKAGE_ROOT> --backend <react|electron|swiftui|qt|webcomponent|html|xaml|flutter|compose> --output <DIR> [--emit-project] [--profile permissive|native-complete] [--ios-ui-test <FILE.swift>]...
/// ```
///
/// Required: `package_root` positional, `--backend`, `--output`. cli-builder
/// already enforces presence; we re-check defensively and produce friendly
/// messages because cli-builder's errors are formatted before this function
/// is called.
fn run_pkg(result: &cli_builder::types::ParseResult) {
    let flags = &result.flags;
    let args = &result.arguments;

    let package_root = args
        .get("package_root")
        .and_then(|v| v.as_str())
        .unwrap_or_else(|| {
            eprintln!("mosaic-compile pkg: PACKAGE_ROOT is required");
            std::process::exit(1);
        });

    let backend_str = flags
        .get("backend")
        .and_then(|v| v.as_str())
        .unwrap_or_else(|| {
            eprintln!("mosaic-compile pkg: --backend is required");
            std::process::exit(1);
        });

    let output = flags
        .get("output")
        .and_then(|v| v.as_str())
        .unwrap_or_else(|| {
            eprintln!("mosaic-compile pkg: --output is required");
            std::process::exit(1);
        });

    // UI32-M: read the same `--emit-project` flag that the single-
    // component path uses. When on, the artifact-builder will write
    // a per-backend project shell mounting the first component
    // alongside the per-component artifacts.
    let emit_project = flags
        .get("emit-project")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let profile = flags
        .get("profile")
        .and_then(|v| v.as_str())
        .unwrap_or("permissive");
    let profile = pkg_profile_from_str(profile).unwrap_or_else(|| {
        eprintln!("mosaic-compile pkg: --profile must be 'permissive' or 'native-complete'");
        std::process::exit(1);
    });

    let runtime_library = flags
        .get("runtime-library")
        .and_then(|value| value.as_str())
        .map(PathBuf::from);

    // XCUITest sources for the iOS app (UI89 §4.3), in the order given. The
    // builder checks each name and where it may be used.
    let ios_ui_tests: Vec<PathBuf> = flags
        .get("ios-ui-test")
        .and_then(|value| value.as_array())
        .map(|values| {
            values
                .iter()
                .filter_map(|value| value.as_str())
                .map(PathBuf::from)
                .collect()
        })
        .unwrap_or_default();

    let token_palette = flags
        .get("token-palette")
        .and_then(|value| value.as_str())
        .map(|path| {
            let source = fs::read_to_string(path).unwrap_or_else(|error| {
                eprintln!("mosaic-compile pkg: cannot read token palette {path}: {error}");
                std::process::exit(1);
            });
            mosstyle_compiler::parse_token_palette(&source, Some(backend_str)).unwrap_or_else(
                |error| {
                    eprintln!("mosaic-compile pkg: invalid token palette {path}: {error}");
                    std::process::exit(1);
                },
            )
        })
        .unwrap_or_default();

    // Theme selector for style (`.msl`) resolution — the style analogue of
    // the layout `--variant` flag. `--theme light` makes the builder read
    // each component's `<Component>.light.msl` (with fallback to the bare
    // `.msl`). Omitted → theme-agnostic resolution (historical dark default).
    //
    // The theme string is interpolated into a filename
    // (`<Component>.<theme>.msl`) that is then joined onto the package src
    // directory, so — exactly like `--variant` — it must be a single safe
    // path segment. Without this guard a value like `../../etc/passwd` could
    // escape `src/` and coax the compiler into reading an arbitrary file.
    let theme = flags.get("theme").and_then(|v| v.as_str());
    if let Some(t) = theme {
        // Same safe-segment rule the layout resolver applies to component
        // names and `--variant`: ASCII alphanumeric / `_` / `-`, non-empty.
        // No `/`, `.`, `..`, or null bytes — so the value cannot escape `src/`.
        let safe = !t.is_empty()
            && t.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
        if !safe {
            eprintln!(
                "mosaic-compile pkg: --theme '{t}' contains characters outside \
                 the allowed ASCII alphanumeric / _ / - set"
            );
            std::process::exit(1);
        }
    }

    // Map the string to the typed `Backend`.
    let backend = pkg_backend_from_str(backend_str).unwrap_or_else(|| {
        eprintln!(
            "mosaic-compile pkg: --backend must be one of {}, got '{backend_str}'",
            pkg_backends()
        );
        std::process::exit(1);
    });

    let opts = BuildOptions {
        package_root: PathBuf::from(package_root),
        output_root: PathBuf::from(output),
        backend,
        // UI32-M: forward the CLI's --emit-project flag into the
        // artifact-builder. When on, the builder writes a per-
        // backend project shell mounting the first component
        // alongside the per-component artifacts.
        emit_project,
        theme: theme.map(|s| s.to_string()),
    };

    match build_package_with_experiments(
        &opts,
        profile,
        runtime_library.as_deref(),
        &token_palette,
        &ios_ui_tests,
        &BuildExperiments {
            xaml_deferred_conditionals: result
                .flags
                .get("experimental-deferred-conditionals")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
        },
    ) {
        Ok(result) => {
            for path in &result.artifacts {
                eprintln!("Written: {}", path.display());
            }
            eprintln!(
                "mosaic-compile pkg: built {} component(s)",
                result.components_built.len()
            );
            // UI90 §4 step 1: a v1 package compiles as before and is told,
            // in one line, how far it is from v2. The full list is printed
            // when MOSAIC_STYLE_FINDINGS=1, so CI logs stay readable.
            if !result.style_findings.is_empty() {
                eprintln!(
                    "mosaic-compile pkg: mosstyle v{}: {} warning(s) against the v2 property \
                     table (UI90 §3.1); set MOSAIC_STYLE_FINDINGS=1 to list them",
                    result.style_version,
                    result.style_findings.len()
                );
                if std::env::var_os("MOSAIC_STYLE_FINDINGS").is_some_and(|v| v == "1") {
                    for finding in &result.style_findings {
                        eprintln!("  {finding}");
                    }
                }
            }
        }
        Err(e) => {
            eprintln!("mosaic-compile pkg: {e}");
            std::process::exit(1);
        }
    }
}

// ===========================================================================
// File I/O helpers
// ===========================================================================

/// Read a fixtures file into slot values for pipeline-mode emitters (#14459).
///
/// The file is a flat JSON object of slot name to value, the same shape the
/// legacy single-file path has always accepted and the same shape MosaicBook
/// stores per story.
///
/// Scalars are stringified because that is what the emitters' slot-value maps
/// hold. A non-scalar (array or object) is skipped with a warning rather than
/// rendered as `[object Object]`: list- and node-typed slots need real
/// support, and silently substituting nonsense is exactly the
/// accepted-and-dropped behaviour this change exists to end.
/// Where a pipeline build's `--fixtures` come from, and how strictly to
/// treat values that cannot be rendered.
#[derive(Clone, Copy)]
struct FixtureSource<'a> {
    path: Option<&'a str>,
    strict: bool,
}

/// What a backend can do with a list-typed fixture (#15428).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ListFixtures {
    /// The backend renders it: the list is passed on as compact JSON text,
    /// which the emitter turns into its own literal.
    Json,
    /// The backend never renders fixture content (paint uses fixtures only to
    /// pick style states), so a list is not a loss and is skipped silently.
    NotRendered,
}

/// Read `--fixtures` into the `slot -> value` map every emitter takes.
///
/// Scalars travel as their text. A list of text, or a list of lists of text,
/// travels as compact JSON (`["a","b"]`, `[["a","b"]]`) to backends that can
/// render it. Before #15428 every list was dropped with a warning, so each
/// list-driven component (ButtonGroup, Tabs, SegmentedControl, most of
/// Engram) previewed empty in every story, and the story check still passed.
///
/// Every backend that renders fixture content takes `Json`; only paint,
/// which uses fixtures just to pick style states, takes `NotRendered`.
///
/// | value                          | Json backend | NotRendered |
/// |--------------------------------|--------------|-------------|
/// | string / number / bool         | text         | text        |
/// | null                           | omitted      | omitted     |
/// | list of text / list of lists   | JSON text    | skipped     |
/// | object, mixed or deeper list   | dropped (!)  | dropped (!) |
///
/// (!) warns, and exits 1 under `--strict-fixtures`.
fn pipeline_slot_values(
    fixtures: FixtureSource<'_>,
    lists: ListFixtures,
) -> HashMap<String, String> {
    let Some(path) = fixtures.path else {
        return HashMap::new();
    };
    let raw = read_file_or_die(path);
    let value: serde_json::Value = serde_json::from_str(&raw).unwrap_or_else(|e| {
        eprintln!("mosaic-compile: error parsing fixtures file {path}: {e}");
        std::process::exit(1);
    });
    let Some(object) = value.as_object() else {
        eprintln!("mosaic-compile: fixtures file {path} must be a JSON object of slot values");
        std::process::exit(1);
    };

    let mut out = HashMap::new();
    let mut dropped = 0usize;
    let mut drop_value = |name: &str, why: &str| {
        let level = if fixtures.strict { "error" } else { "warning" };
        eprintln!(
            "mosaic-compile: {level}: fixtures file {path}: slot `{name}` {why}; it was not applied"
        );
        dropped += 1;
    };
    for (name, v) in object {
        match v {
            serde_json::Value::String(s) => {
                out.insert(name.clone(), s.clone());
            }
            serde_json::Value::Number(n) => {
                out.insert(name.clone(), n.to_string());
            }
            serde_json::Value::Bool(b) => {
                out.insert(name.clone(), b.to_string());
            }
            serde_json::Value::Null => {}
            serde_json::Value::Array(_) if is_text_list_fixture(v) => match lists {
                ListFixtures::Json => {
                    out.insert(name.clone(), v.to_string());
                }
                ListFixtures::NotRendered => {}
            },
            serde_json::Value::Array(_) => drop_value(
                name,
                "is a list of something other than text or lists of text, which no backend renders as a fixture",
            ),
            serde_json::Value::Object(_) => drop_value(
                name,
                "has a node-typed (object) value, which no backend renders as a fixture",
            ),
        }
    }
    if fixtures.strict && dropped > 0 {
        eprintln!(
            "mosaic-compile: --strict-fixtures: {dropped} fixture value(s) could not be applied; failing."
        );
        std::process::exit(1);
    }
    out
}

/// `true` for `["a", ...]` or `[["a", ...], ...]`: the only list fixtures the
/// emitters render. An empty list qualifies.
fn is_text_list_fixture(value: &serde_json::Value) -> bool {
    let Some(items) = value.as_array() else {
        return false;
    };
    items.iter().all(serde_json::Value::is_string)
        || items.iter().all(|item| {
            item.as_array()
                .is_some_and(|inner| inner.iter().all(serde_json::Value::is_string))
        })
}

/// Serialise a component's declared surface as JSON (#14026, #14435).
///
/// The `MosmodelComponent` struct is the contract, so it is serialised
/// directly rather than projected into a hand-written shape. That way this
/// output cannot drift from what the compiler actually parsed, and a slot type
/// the compiler learns later appears here without a second edit.
///
/// Split out of the CLI branch so it is testable without spawning a process or
/// reaching a `process::exit`.
fn describe_component_json(
    component: &mosmodel_compiler::MosmodelComponent,
) -> Result<String, serde_json::Error> {
    serde_json::to_string_pretty(component)
}

/// Read a file to a String, or print an error and exit with code 1.
fn read_file_or_die(path: &str) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| {
        eprintln!("mosaic-compile: cannot read {path}: {e}");
        std::process::exit(1);
    })
}

/// Write a string to a file, creating parent directories as needed.
fn write_file_or_die(path: &str, content: &str) {
    if let Some(parent) = Path::new(path).parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).unwrap_or_else(|e| {
                eprintln!(
                    "mosaic-compile: cannot create directory {}: {e}",
                    parent.display()
                );
                std::process::exit(1);
            });
        }
    }
    fs::write(path, content).unwrap_or_else(|e| {
        eprintln!("mosaic-compile: cannot write {path}: {e}");
        std::process::exit(1);
    });
}

/// Write raw bytes to a file, creating parent directories as needed.
///
/// Used for binary backends (e.g. `--backend paint`) that produce PNG output
/// rather than UTF-8 text.  Mirrors `write_file_or_die` but accepts `&[u8]`
/// so the caller doesn't need to round-trip bytes through a String.
fn write_bytes_or_die(path: &str, content: &[u8]) {
    if let Some(parent) = Path::new(path).parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).unwrap_or_else(|e| {
                eprintln!(
                    "mosaic-compile: cannot create directory {}: {e}",
                    parent.display()
                );
                std::process::exit(1);
            });
        }
    }
    fs::write(path, content).unwrap_or_else(|e| {
        eprintln!("mosaic-compile: cannot write {path}: {e}");
        std::process::exit(1);
    });
}

/// Split a `--package-search-path` value into directories (#16931).
///
/// On Unix the list is `:`-separated, as it always was. On Windows the list
/// may come `;`-separated (the OS convention, and what Git Bash makes of a
/// `:`-joined POSIX list) or `:`-separated (what the repo's scripts and
/// MosaicBook write), and every absolute path carries a drive colon. So on
/// Windows both separators split, except the colon of a drive letter: a `:`
/// right after a lone letter at the start of an entry belongs to it.
///
/// ```text
///   value                                  windows   entries
///   code/packages:code/packages/mosaic     either    code/packages, code/packages/mosaic
///   C:\repo\a;C:\repo\b                  yes       C:\repo\a, C:\repo\b
///   C:\repo\a:D:\repo\b                  yes       C:\repo\a, D:\repo\b
///   C:\repo\a                            no        C, \repo\a   (Unix: ':' always splits)
///   a:b                                  yes       a:b   (a lone letter reads as a drive)
/// ```
///
/// Empty entries are kept, exactly as `split(':')` kept them, so Unix
/// behaviour is unchanged (an empty entry resolves against the cwd).
fn split_package_search_path(value: &str, windows: bool) -> Vec<PathBuf> {
    let mut entries = Vec::new();
    let mut current = String::new();
    for ch in value.chars() {
        let separator = if windows {
            match ch {
                ';' => true,
                // A drive colon: the entry so far is one ASCII letter.
                ':' => !(current.len() == 1 && current.as_bytes()[0].is_ascii_alphabetic()),
                _ => false,
            }
        } else {
            ch == ':'
        };
        if separator {
            entries.push(PathBuf::from(std::mem::take(&mut current)));
        } else {
            current.push(ch);
        }
    }
    entries.push(PathBuf::from(current));
    entries
}

#[cfg(test)]
mod tests {
    /// `backends` lists every package backend, and `--native` the native
    /// ones, each in `Backend::ALL` order.
    #[test]
    fn backends_listing_follows_backend_all() {
        assert_eq!(
            backends_listing(false),
            "react\nelectron\nswiftui\nqt\nwebcomponent\nhtml\nxaml\nflutter\ncompose\n"
        );
        assert_eq!(
            backends_listing(true),
            "swiftui\nqt\nxaml\nflutter\ncompose\n"
        );
    }

    /// The CLI spec's `--backend` values are exactly the package backends,
    /// in `Backend::ALL` order, so the help text cannot drift from them.
    #[test]
    fn cli_spec_backend_values_are_backend_all() {
        let spec: serde_json::Value =
            serde_json::from_str(include_str!("../../../../specs/mosaic-compile.json"))
                .expect("the CLI spec is JSON");
        let backend_flag = spec["commands"]
            .as_array()
            .unwrap()
            .iter()
            .find(|command| command["id"] == "pkg")
            .unwrap()["flags"]
            .as_array()
            .unwrap()
            .iter()
            .find(|flag| flag["id"] == "backend")
            .unwrap()
            .clone();
        let values: Vec<&str> = backend_flag["enum_values"]
            .as_array()
            .unwrap()
            .iter()
            .map(|value| value.as_str().unwrap())
            .collect();
        assert_eq!(values, Backend::ALL.map(Backend::dir_name).to_vec());
    }

    /// A scratch-name nonce that is unique for every call in this process.
    ///
    /// The clock alone is not: macOS reports `SystemTime` in whole microseconds,
    /// so two tests running in parallel threads could read the same "nanos" and
    /// be handed the same directory, each seeing the other's files (this made
    /// `compose_fixtures` fail about one run in five). The counter makes every
    /// call distinct; the clock keeps names from a previous run apart.
    fn unique_nonce() -> String {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("system clock after epoch")
            .as_nanos();
        format!("{nanos}-{n}")
    }

    // --- --package-search-path splitting (#16931) ----------------------

    #[test]
    fn package_search_path_splits_per_platform() {
        use std::path::PathBuf;
        let paths = |v: &str, windows: bool| -> Vec<String> {
            super::split_package_search_path(v, windows)
                .into_iter()
                .map(|p: PathBuf| p.to_string_lossy().into_owned())
                .collect()
        };
        // Unix: ':' separates, as it always has.
        assert_eq!(
            paths("code/packages:code/packages/mosaic", false),
            ["code/packages", "code/packages/mosaic"]
        );
        // Byte-identical to the old `split(':')`, empty entries included.
        for value in ["/a::/b:", ":x", "", "a:b:c"] {
            let old: Vec<String> = value.split(':').map(str::to_string).collect();
            assert_eq!(paths(value, false), old, "{value:?}");
        }
        // Windows: ';' and ':' both separate, but a drive colon stays.
        assert_eq!(
            paths("code/packages:code/packages/mosaic", true),
            ["code/packages", "code/packages/mosaic"]
        );
        assert_eq!(
            paths(r"C:\repo\a;C:\repo\b", true),
            [r"C:\repo\a", r"C:\repo\b"]
        );
        assert_eq!(
            paths(r"C:\repo\a:D:\repo\b", true),
            [r"C:\repo\a", r"D:\repo\b"]
        );
        assert_eq!(paths(r"C:\repo\a", true), [r"C:\repo\a"]);
        assert_eq!(paths("c:/x;;", true), ["c:/x", "", ""]);
        // Only a lone letter before the colon is a drive.
        assert_eq!(paths("ab:cd", true), ["ab", "cd"]);
    }

    // --- --describe (#14026, #14435) ------------------------------------

    /// The JSON carries every `one-of` value set, machine-readably.
    ///
    /// This is the whole reason the flag exists. The docs site needs each
    /// slot's closed value set to generate a variant gallery, and fixture
    /// validation needs it to reject a value outside the set. Both were
    /// otherwise going to regex the .mil -- re-implementing part of
    /// mosmodel-compiler in a second language, which would drift the moment
    /// the grammar changes. It changed twice recently.
    #[test]
    fn describe_emits_one_of_value_sets() {
        let src = "component Button {\n  \
                   slot label : text ;\n  \
                   slot variant : one-of primary danger ;\n  \
                   emit onClick ;\n}\n";
        let out = mosmodel_compiler::compile(src).expect("fixture should compile");
        let json = super::describe_component_json(&out.component).expect("serialises");
        let v: serde_json::Value = serde_json::from_str(&json).expect("valid JSON");

        assert_eq!(v["component"], "Button");
        let slots = v["slots"].as_array().expect("slots array");
        assert_eq!(slots.len(), 2);

        let variant = slots
            .iter()
            .find(|s| s["name"] == "variant")
            .expect("variant slot present");
        let values: Vec<&str> = variant["type"]["oneOf"]
            .as_array()
            .expect("one-of carries its values")
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        assert_eq!(values, vec!["primary", "danger"]);

        // Scalar types stay simple strings, so a consumer can switch on them.
        let label = slots.iter().find(|s| s["name"] == "label").unwrap();
        assert_eq!(label["type"], "text");

        // Emits are described too: a consumer generating a demo app needs to
        // know what the component fires, not only what it accepts.
        assert_eq!(v["emits"][0]["name"], "onClick");
    }

    /// A component with no slots is describable rather than an error --
    /// "declares nothing" is a real answer and a page still needs generating.
    #[test]
    fn describe_handles_a_component_with_no_slots() {
        let out = mosmodel_compiler::compile("component Spacer {}\n").expect("compiles");
        let json = super::describe_component_json(&out.component).expect("serialises");
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(v["component"], "Spacer");
        assert!(v["slots"].as_array().unwrap().is_empty());
    }

    use super::*;

    /// A stylesheet naming the wrong component must fail the build.
    ///
    /// Before this check it compiled cleanly and produced an unstyled
    /// component, because every part lookup missed — a green build with wrong
    /// output, the same shape as a silently dropped style property.
    #[test]
    fn style_component_name_mismatch_is_reported() {
        // Matching names: no diagnostic.
        assert_eq!(
            style_component_name_error("Button", "Button", "Button.mil", "Button.light.msl"),
            None
        );

        // Mismatch: the message must name BOTH sides and BOTH files, since
        // the whole failure mode is not knowing which of the pair is wrong.
        let err = style_component_name_error("Buton", "Button", "Button.mil", "Button.light.msl")
            .expect("a mismatch must produce a diagnostic");
        assert!(err.contains("Buton"), "should name the stylesheet's: {err}");
        assert!(err.contains("Button"), "should name the interface's: {err}");
        assert!(
            err.contains("Button.mil"),
            "should name the interface: {err}"
        );
        assert!(
            err.contains("Button.light.msl"),
            "should name the stylesheet: {err}"
        );

        // Case differences are mismatches — component names are PascalCase
        // and part lookups are case-sensitive.
        assert!(
            style_component_name_error("button", "Button", "a.mil", "a.msl").is_some(),
            "case-differing names must not be treated as equal"
        );
    }

    #[test]
    fn pkg_backend_mapping_exposes_native_and_web_package_backends() {
        assert_eq!(pkg_backend_from_str("react"), Some(Backend::React));
        assert_eq!(pkg_backend_from_str("electron"), Some(Backend::Electron));
        assert_eq!(pkg_backend_from_str("swiftui"), Some(Backend::SwiftUI));
        assert_eq!(pkg_backend_from_str("qt"), Some(Backend::Qt));
        assert_eq!(pkg_backend_from_str("xaml"), Some(Backend::Xaml));
        assert_eq!(
            pkg_backend_from_str("webcomponent"),
            Some(Backend::WebComponent)
        );
        assert_eq!(pkg_backend_from_str("html"), Some(Backend::Html));
        assert_eq!(pkg_backend_from_str("flutter"), Some(Backend::Flutter));
        assert_eq!(pkg_backend_from_str("compose"), Some(Backend::Compose));
        assert_eq!(pkg_backend_from_str("paint"), None);
    }

    #[test]
    fn pkg_profile_mapping_accepts_the_documented_values() {
        assert_eq!(
            pkg_profile_from_str("permissive"),
            Some(BuildProfile::Permissive)
        );
        assert_eq!(
            pkg_profile_from_str("native-complete"),
            Some(BuildProfile::NativeComplete)
        );
        assert_eq!(pkg_profile_from_str("strict"), None);
    }

    /// `build_self_package_registry` returns None when no manifest
    /// path is provided.
    #[test]
    fn registry_is_none_without_manifest() {
        let r = build_self_package_registry(None, "Field", "Mosaic.Generated");
        assert!(r.is_none());
    }

    /// Given a manifest path that points at a valid manifest, the
    /// registry contains every export except the current component.
    #[test]
    fn registry_registers_sibling_exports() {
        let tmp = std::env::temp_dir().join(format!("self-ref-test-{}", unique_nonce()));
        std::fs::create_dir(&tmp).unwrap();
        let mpath = tmp.join("mosaic-package.toml");
        std::fs::write(
            &mpath,
            r#"
[package]
name = "mosaic-pkg-toolkit"
version = "0.1.0"
description = "test"
license = "MIT"
[components]
exports = ["Button", "Field", "Input"]
[dependencies]
[kernel]
version = "1"
"#,
        )
        .unwrap();

        let r = build_self_package_registry(Some(&loaded(&mpath)), "Field", "Mosaic.Generated");
        let reg = r.expect("registry built from valid manifest");
        assert!(
            reg.lookup("Button").is_some(),
            "Button should be registered"
        );
        assert!(reg.lookup("Input").is_some(), "Input should be registered");
        assert!(
            reg.lookup("Field").is_none(),
            "current component should NOT self-reference"
        );

        let entry = reg.lookup("Button").unwrap();
        assert_eq!(entry.xmlns_prefix, "toolkit");
        assert_eq!(entry.xmlns_value, "using:Mosaic.Generated");
        assert_eq!(entry.package_name, "mosaic-pkg-toolkit");

        std::fs::remove_dir_all(&tmp).ok();
    }

    /// A package that exports only the current component returns None
    /// — no point handing the emitter an empty registry.
    #[test]
    fn registry_is_none_when_only_export_is_current_component() {
        let tmp = std::env::temp_dir().join(format!("self-ref-test2-{}", unique_nonce()));
        std::fs::create_dir(&tmp).unwrap();
        let mpath = tmp.join("mosaic-package.toml");
        std::fs::write(
            &mpath,
            r#"
[package]
name = "mosaic-pkg-card"
version = "0.1.0"
description = "test"
license = "MIT"
[components]
exports = ["Card"]
[dependencies]
[kernel]
version = "1"
"#,
        )
        .unwrap();
        let r = build_self_package_registry(Some(&loaded(&mpath)), "Card", "Mosaic.Generated");
        assert!(r.is_none());
        std::fs::remove_dir_all(&tmp).ok();
    }

    fn loaded(path: &std::path::Path) -> MosaicPackage {
        load_package_manifest(path.to_str().unwrap()).expect("valid manifest")
    }

    /// A missing manifest is an error that names the path.
    #[test]
    fn a_missing_manifest_is_an_error() {
        let path = "/this/path/definitely/does/not/exist.toml";
        let error = load_package_manifest(path).expect_err("refused");
        assert!(
            error.contains(path) && error.contains("io error"),
            "{error}"
        );
    }

    // -- UI30 multi-layout — resolve_layout_path tests ----------------------
    //
    // The error paths in resolve_layout_path() call std::process::exit(1)
    // which would terminate the test runner. We only cover the happy
    // paths here; error behaviour is verified in CHANGELOG via manual
    // smoke tests + would deserve an integration-test harness using
    // std::process::Command in a follow-up if we wanted full coverage.

    fn unique_tmpdir(label: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!("ui30-resolve-{label}-{}", unique_nonce()));
        std::fs::create_dir(&p).unwrap();
        p
    }

    /// File-path mode: `resolve_layout_path` returns the path
    /// unchanged regardless of variant. This is the back-compat
    /// guarantee for every existing build script.
    #[test]
    fn resolve_file_path_returns_unchanged() {
        let dir = unique_tmpdir("file-mode");
        let file = dir.join("Grid.desktop.mll");
        std::fs::write(&file, "layout Grid { Box }").unwrap();
        let s = file.to_str().unwrap();

        // Without --variant.
        let r1 = resolve_layout_path(s, "Grid", None);
        assert_eq!(r1, s);

        // With --variant (warning logged; flag ignored).
        let r2 = resolve_layout_path(s, "Grid", Some("touch"));
        assert_eq!(r2, s);

        std::fs::remove_dir_all(&dir).ok();
    }

    /// Directory mode with the requested variant file present: the
    /// variant file is preferred over the bare default.
    #[test]
    fn resolve_directory_picks_variant_file_when_present() {
        let dir = unique_tmpdir("variant-present");
        std::fs::write(dir.join("Grid.touch.mll"), "layout Grid { Box }").unwrap();
        std::fs::write(dir.join("Grid.mll"), "layout Grid { Box }").unwrap();

        let r = resolve_layout_path(dir.to_str().unwrap(), "Grid", Some("touch"));
        assert!(
            r.ends_with("Grid.touch.mll"),
            "expected variant-suffixed path, got {r}"
        );

        std::fs::remove_dir_all(&dir).ok();
    }

    /// Directory mode with no variant file: falls back to bare
    /// `<Component>.mll` (the default variant). Mirrors CSS's
    /// `@media` cascade — touch host gracefully degrades to desktop.
    #[test]
    fn resolve_directory_falls_back_to_bare_default() {
        let dir = unique_tmpdir("fallback");
        std::fs::write(dir.join("Grid.mll"), "layout Grid { Box }").unwrap();

        let r = resolve_layout_path(dir.to_str().unwrap(), "Grid", Some("touch"));
        // Path should end with `/Grid.mll` (not `Grid.touch.mll`).
        let pb = std::path::PathBuf::from(&r);
        assert_eq!(
            pb.file_name().unwrap().to_str().unwrap(),
            "Grid.mll",
            "expected fallback to bare Grid.mll, got {r}"
        );

        std::fs::remove_dir_all(&dir).ok();
    }

    /// Directory mode without `--variant` looks only at the bare
    /// default file. The string `default` is reserved per spec §3.2
    /// — supplying it explicitly is equivalent to omitting the flag.
    #[test]
    fn resolve_directory_no_variant_uses_bare_default() {
        let dir = unique_tmpdir("no-variant");
        std::fs::write(dir.join("Grid.mll"), "layout Grid { Box }").unwrap();
        // Decoy: a variant file exists but isn't requested.
        std::fs::write(dir.join("Grid.touch.mll"), "layout Grid { Box }").unwrap();

        let r1 = resolve_layout_path(dir.to_str().unwrap(), "Grid", None);
        let r2 = resolve_layout_path(dir.to_str().unwrap(), "Grid", Some("default"));
        assert!(r1.ends_with("Grid.mll") && !r1.ends_with("Grid.touch.mll"));
        assert_eq!(r1, r2, "--variant default must equal omitting --variant");

        std::fs::remove_dir_all(&dir).ok();
    }
}

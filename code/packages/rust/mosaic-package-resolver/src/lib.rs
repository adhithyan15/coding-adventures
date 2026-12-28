//! # mosaic-package-resolver
//!
//! Component-reference resolver for Mosaic packages, implementing
//! **UI29 §4.4** (Mosaic Primitive Kernel — "Resolving a component
//! reference").
//!
//! ## The one question this crate answers
//!
//! Given a tag name from some user's `.mll` file — e.g. `Grid` or `Row`
//! or `Floof` — what *is* it?
//!
//! ```text
//!                       resolve("Grid")
//!                              │
//!         ┌────────────────────┼────────────────────┐
//!         ▼                    ▼                    ▼
//!     Resolution::         Resolution::            None
//!     Kernel               Component { … }      (unknown tag —
//!     (Row, Box, …)        (declared by a       compiler will
//!                          dependency)          surface a "no
//!                                                such tag" error)
//! ```
//!
//! The resolver is a precomputed `HashMap` plus a `HashSet` of kernel
//! names, so `resolve` is O(1).  The cost is paid once in [`build`].
//!
//! ## What `build` does, in order
//!
//! 1. Tries to read `<package_root>/mosaic-package.toml`.  Absent is
//!    fine — a manifest-less user package can still consult the kernel
//!    primitives.
//! 2. For each `(dep_name, requirement)` in the manifest's `[dependencies]`,
//!    in name order:
//!    a. Search each path in `search_paths` for a child directory.  We
//!    try `mosaic-pkg-<dep_name>` first (the UI29 §4.1 convention),
//!    then fall back to the literal `<dep_name>`.
//!    b. Read that dep's `mosaic-package.toml` via
//!    `mosaic_package_manifest::parse_path`.
//!    c. Check its `[package].version` against `requirement` → else
//!    `VersionMismatch` (see "Version requirements" below).
//!    d. For each entry in its `[components].exports`, register a
//!    `Resolution::Component { … }` keyed by the component name.
//!    e. If two dependencies export the same name → `DuplicateExport`.
//! 3. Build the kernel set from [`KERNEL_PRIMITIVES`].
//!
//! ## Why two name forms (`mosaic-pkg-<name>` and `<name>`)?
//!
//! In production a user's manifest will say
//! `mosaic-pkg-grid = "0.1.0"`, and on disk the package is at
//! `code/packages/mosaic/mosaic-pkg-grid/`.  The literal-name fallback exists
//! for tests and ad-hoc packages where the directory just happens to be
//! named the same as the dep key.  Trying both is cheap and keeps the
//! UX forgiving.
//!
//! ## Version requirements (mosaic-package-publishing-v1 §7.4)
//!
//! A requirement is a bare version (caret: `"0.16.0"` accepts
//! `>=0.16.0, <0.17.0`) or `=version` (exact); the manifest parser has
//! already refused every other form. Both locators compare it with the
//! `[package].version` of the package they actually found, and a miss is
//! an error, never a warning:
//!
//! ```text
//!   consumer                         dependency on disk
//!   mosaic-pkg-toolkit = "0.11.0"    mosaic-pkg-toolkit 0.16.0
//!            │                                 │
//!            └──── >=0.11.0, <0.12.0 ∌ 0.16.0 ─┘ → VersionMismatch
//! ```
//!
//! A requirement that does not describe what the build compiles against
//! is a comment that looks like a promise. Failing loudly is what keeps
//! the strings truthful.
//!
//! **One version per package per build.** Lookup is by name and returns
//! one directory, so a build never holds two versions of one package;
//! every requirer is checked against that one.
//!
//! - [`build`] checks the consumer's direct dependencies.
//! - [`LayoutPackageResolver`] checks every package it inlines from against
//!   that package's own `[dependencies]`, so a requirement anywhere in the
//!   `pkg::` graph is checked. [`LayoutPackageResolver::check_dependencies`]
//!   checks the consuming package itself, which the inliner never sees.
//!
//! ## Declared dependencies (publishing-v1 §10 Phase 1b)
//!
//! A version check is only as good as the declaration it checks. The
//! inliner finds `pkg::P::C`'s package by manifest name anywhere on the
//! search path, so it also refuses a reference to a `P` that the
//! referencing package does not declare:
//! [`LayoutResolveError::UndeclaredPackageReference`]. A package
//! component's references are checked against its own manifest. The
//! layout being resolved is checked against the manifest passed to
//! [`LayoutPackageResolver::with_consumer`], when one is.
//!
//! ## Error surface
//!
//! ```text
//!     build(...)
//!         │
//!         ├── DependencyNotFound    ← name not in any search path
//!         ├── BadDependencyManifest ← dep's TOML didn't parse
//!         ├── VersionMismatch       ← dep's version fails the requirement
//!         ├── DuplicateExport       ← two deps export same name
//!         └── Io                    ← read_dir / canonicalize failed
//! ```
//!
//! Resolving a *tag* never errors — unknown is `None`.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use mosaic_package_manifest::{MosaicPackage, Version, VersionReq};
use moslayout_compiler::{LayoutDef, LayoutNode, LayoutProp, LayoutPropValue};
use mosmodel_compiler::SlotDefault;

// ---------------------------------------------------------------------------
// Kernel set
// ---------------------------------------------------------------------------

/// The frozen Mosaic primitive kernel.  See **UI29 §2.1**.
///
/// UI29 §2.1 enumerates *15* primitives.  We list 16 here because the
/// `moslayout-compiler` tokenizer treats `Else` as a separate tag even
/// though UI29 describes it as the second half of an `If/Else` pair
/// (the parser stitches the two together at AST-construction time).
/// Treating `Else` as a kernel-known tag here means the resolver never
/// flags a perfectly valid `Else { … }` block as "unknown tag" simply
/// because the spec table didn't list it on its own row.  All 15 of the
/// UI29 §2.1 names are present, plus `Else`.
pub const KERNEL_PRIMITIVES: &[&str] = &[
    // Containers
    "Box",
    "Row",
    "Column",
    "Stack",
    // Leaves
    "Text",
    "Image",
    "Spacer",
    "Divider",
    "Icon",
    // Control flow (§3)
    "If",
    "Else",
    "For",
    // Host primitives (§2.1 "Host*" rows + UI29-1's HostDialog +
    // UI29-2's HostCheckbox/HostRadio + UI29-3's HostSlider + UI29-4's
    // HostLink/HostTooltip/HostNumberInput + UI38's HostSwitch).
    // HostDialog was added in UI29-1 after mosaic-pkg-dialog v0.1.0
    // demonstrated that composing a dialog from Box+Column+Text loses
    // modal/focus/top-layer/accessibility semantics that only the
    // host's native dialog primitive (DOM <dialog>, Qt Popup, SwiftUI
    // .sheet, XAML ContentDialog) provides.
    // HostCheckbox + HostRadio were added in UI29-2 after a
    // mosaic-pkg-toolkit audit found Checkbox/Radio were fake
    // HostButton wrappers, losing the platform-native a11y role,
    // checked-state visuals (tri-state, focus ring), and keyboard
    // semantics that only the real checkbox/radio widget provides.
    // HostLink, HostTooltip, HostNumberInput were added in UI29-4
    // after the post-UI29-2 audit found Breadcrumb and Nav still
    // faked `<a>` via HostButton (losing role="link", Ctrl-click
    // open-new-tab, visited-state styling). HostTooltip and
    // HostNumberInput were promoted in the same batch — the
    // tooltip's a11y wiring (aria-describedby + hover/long-press
    // trigger heuristics) and the number-input's mobile-numeric-
    // keyboard / SpinBox-with-stepper-buttons are not reachable
    // via composition from existing kernel primitives.
    // HostSlider preserves the native adjustable role, announced
    // range/value, keyboard increments, drag behavior, and platform
    // thumb/track rendering that layout composition cannot reproduce.
    // HostSwitch similarly preserves the native switch role, announced
    // on/off state, keyboard/touch behavior, and platform rendering.
    "HostInput",
    "HostButton",
    "HostTable",
    "HostScroll",
    "HostDialog",
    "HostSurface",
    "HostCheckbox",
    "HostRadio",
    "HostLink",
    "HostTooltip",
    "HostNumberInput",
    "HostSlider",
    "HostSwitch",
    // UI31 — `HostTable` sibling primitives. The structural sub-tags
    // (HostTableColGroup / HostTableHead / HostTableBody /
    // HostTableFoot) plus the cell-defining `Col` lower together with
    // HostTable into a real semantic-HTML `<table>` (and the matching
    // native widgets on every other backend). Pre-UI31 these were
    // recognised only by the React emitter's HostTable dispatcher and
    // sat outside KERNEL_PRIMITIVES — UI31 makes them first-class so
    // future backends don't need to special-case them and so
    // package-resolver-driven validation accepts them at parse time.
    "HostTableColGroup",
    "HostTableHead",
    "HostTableBody",
    "HostTableFoot",
    "Col",
    // UI35 — the drag-and-drop family. The kernel previously had no drag
    // primitive at all, which made the defining gesture of board software
    // ("drag a card to another column") inexpressible in a `.mll`.
    // Composition cannot supply it: every backend has its own native drag
    // system, and the keyboard-equivalent path, screen-reader
    // announcements, and touch support that make dragging usable are
    // per-platform concerns. Two primitives because a drag has two ends —
    // a source and a sink — and a card is typically both. The drag payload
    // is an opaque key + kind the kernel never interprets, and a drop
    // reports `before | after | into` relative to the target, which is what
    // lets one family express list reorder, cross-container moves, outline
    // nesting, and calendar drops. See `code/specs/UI35-host-drag-drop.md`.
    "HostDraggable",
    "HostDropTarget",
    // UI39 — the kernel drawing primitive. Four parametric shape kinds
    // (`circle`/`line`/`curve`/`arc`) rather than an arbitrary SVG path
    // string or a structured path-command list — see UI39 §3.1/§2 for the
    // inclusion-criteria reasoning (every platform has a native vector-
    // drawing surface; no CSS-only composition survives native lowering).
    "Path",
    // #13176 — `HostProgressRing` preserves the platform's native
    // determinate progress-ring role (`progressbar`, announced
    // `aria-valuenow`/value-changed live region), the real
    // accessibility surface a `Box`+`Box` CSS conic-gradient trick
    // can't provide on native backends at all — those backends
    // silently ignore a slot-bound `background` on a plain `Box`.
    "HostProgressRing",
    // UI29-6 (#15481) — `HostNavigationSplit`, the adaptive navigation
    // container. A pane beside a detail area is two `Column`s underneath,
    // and four layouts build it that way today with four different answers
    // to pane width. What composition cannot supply is the platform's own
    // collapse (`NavigationSplitView`, WinUI `NavigationView`,
    // `NavigationSuiteScaffold` adapt inside their own layout pass, which
    // UI48 §5.6 rules out routing through an event) and the pane landmark a
    // screen reader navigates by. Exactly two children, pane then detail.
    "HostNavigationSplit",
];

// ---------------------------------------------------------------------------
// Public types
// ---------------------------------------------------------------------------

/// What a tag resolves to.
///
/// `PartialEq` is implemented so tests can compare resolutions directly.
/// Equality on `PathBuf` is byte-wise; tests that need canonicalization-
/// independent comparison should compare the `package` + `component`
/// fields instead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolution {
    /// A UI29 kernel primitive.  No package to look up — the backend
    /// emitter handles it directly.
    Kernel,
    /// A component exported by a Mosaic package this user depends on.
    Component {
        /// The package's `[package].name`, e.g. `"mosaic-pkg-grid"`.
        package: String,
        /// Absolute path to the package's root directory on disk
        /// (the directory containing its `mosaic-package.toml`).
        package_path: PathBuf,
        /// The component name as it appears in the package's
        /// `[components].exports`, e.g. `"Grid"`.
        component: String,
    },
}

/// A dependency's version does not satisfy the requirement a package
/// declared for it (mosaic-package-publishing-v1 §7.4).
///
/// Shared by both locators' error types, so the diagnostic reads the same
/// whichever one found the package:
///
/// ```text
/// task-app requires mosaic-pkg-toolkit "0.15.0" (>=0.15.0, <0.16.0), but found
/// mosaic-pkg-toolkit 0.16.0 at …/mosaic-pkg-toolkit; help: update the
/// requirement in …/task-app/mosaic-package.toml
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VersionMismatch {
    /// The requiring package's `[package].name`.
    pub dependent: String,
    /// The requiring package's `mosaic-package.toml`, where the fix goes.
    pub dependent_manifest: PathBuf,
    /// The dependency's name, as written under `[dependencies]`.
    pub dependency: String,
    /// The requirement as written there.
    pub requirement: VersionReq,
    /// The `[package].version` of the package the locator found.
    pub found: String,
    /// Where the locator found it.
    pub found_at: PathBuf,
}

impl std::fmt::Display for VersionMismatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} requires {} \"{}\" ({}), but found {} {} at {}; help: update the requirement in {}",
            self.dependent,
            self.dependency,
            self.requirement,
            self.requirement.range(),
            self.dependency,
            self.found,
            ShownPath(&self.found_at),
            ShownPath(&self.dependent_manifest)
        )
    }
}

/// The details of a [`LayoutResolveError::UndeclaredPackageReference`].
#[derive(Debug, Clone, PartialEq)]
pub struct UndeclaredPackageReference {
    /// The component whose layout holds the call site, in
    /// [`LayoutResolveError::SlotBindingMissing`]'s convention: the layout being
    /// resolved (`JournalApp`), or `pkg::P::C` for a reference inside
    /// another package component's own layout.
    pub consumer: String,
    /// The package referenced without being declared.
    pub package: String,
    /// The component of `package` that the call site mounts.
    pub component: String,
    /// Where the first such call site is in `consumer`'s layout, as in
    /// [`LayoutResolveError::SlotBindingMissing`]. One error per manifest and package,
    /// however many call sites name it: the fix is a single line.
    pub call_site: String,
    /// The manifest whose `[dependencies]` must list `package`.
    pub manifest_path: PathBuf,
    /// `package`'s `[package].version` on the search path, when it is
    /// there: the requirement the message suggests adding.
    pub found_version: Option<String>,
}

impl std::fmt::Display for UndeclaredPackageReference {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "`{}` mounts `pkg::{}::{}` at {}, but `{}` is not a declared dependency; add `{} = \"{}\"` to [dependencies] in {}",
            self.consumer,
            self.package,
            self.component,
            self.call_site,
            self.package,
            self.package,
            self.found_version.as_deref().unwrap_or("<version>"),
            ShownPath(&self.manifest_path)
        )
    }
}

/// Why [`check_requirement`] refused a dependency.
enum RequirementFailure {
    /// The found version does not satisfy the requirement.
    Mismatch(Box<VersionMismatch>),
    /// A requirement or version string did not parse. Manifests from
    /// `mosaic_package_manifest::parse` are already validated, so this is
    /// reachable only through a hand-built [`MosaicPackage`]; each caller
    /// files it under its own "bad manifest" variant.
    Invalid(String),
}

/// Compare one `[dependencies]` entry with the package a locator found.
///
/// The caret and exact rules themselves live in
/// [`mosaic_package_manifest::VersionReq::matches`]; this only gathers what
/// a diagnostic needs to name both ends of the edge.
fn check_requirement(
    dependent: &MosaicPackage,
    dependent_manifest: &Path,
    dependency: &str,
    requirement: &str,
    found: &MosaicPackage,
    found_at: &Path,
) -> Result<(), RequirementFailure> {
    let parsed_requirement = VersionReq::parse(requirement).map_err(|e| {
        RequirementFailure::Invalid(format!(
            "{} declares an unusable requirement {dependency} = \"{requirement}\" ({e:?})",
            dependent.package.name
        ))
    })?;
    let found_version = Version::parse(&found.package.version).ok_or_else(|| {
        RequirementFailure::Invalid(format!(
            "{dependency} declares an invalid version `{}`",
            found.package.version
        ))
    })?;
    if parsed_requirement.matches(&found_version) {
        return Ok(());
    }
    Err(RequirementFailure::Mismatch(Box::new(VersionMismatch {
        dependent: dependent.package.name.clone(),
        dependent_manifest: dependent_manifest.to_path_buf(),
        dependency: dependency.to_string(),
        requirement: parsed_requirement,
        found: found.package.version.clone(),
        found_at: found_at.to_path_buf(),
    })))
}

/// Build-time errors.  See crate-level docs for the full surface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolveError {
    /// A dependency listed in `[dependencies]` could not be located.
    DependencyNotFound {
        /// The dep name (as it appeared in the manifest).
        package: String,
        /// The search paths we looked in (in order).
        searched: Vec<PathBuf>,
    },
    /// A dependency's `mosaic-package.toml` did not parse.
    BadDependencyManifest {
        /// The dep name.
        package: String,
        /// The error from `mosaic_package_manifest::parse_path`,
        /// stringified.
        error: String,
    },
    /// A dependency was found, but its `[package].version` does not satisfy
    /// the requirement the consumer declared for it. Boxed: it is the
    /// largest variant, and every `Result` would otherwise carry its size.
    VersionMismatch(Box<VersionMismatch>),
    /// Two dependencies export the same component name.
    DuplicateExport {
        component: String,
        package_a: String,
        package_b: String,
    },
    /// Filesystem I/O error (canonicalize, read_dir, etc).
    Io(String),
    /// Reading `package`'s manifest would take the manifests read so far
    /// past `max` bytes in total (#22496). The user's manifest counts.
    ReadLimitExceeded {
        /// The package whose manifest was refused (`<user>` for the user's).
        package: String,
        /// The limit: [`ResolveBudget::max_read_bytes`] for [`build`].
        max: usize,
    },
}

impl std::fmt::Display for ResolveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::DependencyNotFound { package, searched } => {
                write!(
                    f,
                    "dependency `{package}` not found in any search path ({} searched)",
                    searched.len()
                )
            }
            Self::BadDependencyManifest { package, error } => {
                write!(
                    f,
                    "dependency `{package}` has a malformed manifest: {}",
                    Shown(&bounded_detail(error.to_string()))
                )
            }
            Self::VersionMismatch(mismatch) => write!(f, "{mismatch}"),
            Self::DuplicateExport {
                component,
                package_a,
                package_b,
            } => {
                write!(
                    f,
                    "component `{component}` is exported by both `{package_a}` and `{package_b}`"
                )
            }
            Self::Io(e) => write!(f, "io error: {}", Shown(e)),
            Self::ReadLimitExceeded { package, max } => write!(
                f,
                "reading the manifest of `{}` would pass the {max}-byte limit on \
                 manifests read",
                Shown(&bounded_detail(package.clone()))
            ),
        }
    }
}

impl std::error::Error for ResolveError {}

// ---------------------------------------------------------------------------
// Resolver
// ---------------------------------------------------------------------------

/// The resolution table.  Built once, queried often.
///
/// Internally:
/// - `kernel` is a `HashSet<&'static str>` of kernel primitives — checked
///   first because the kernel is small and tags are typically kernel-y.
/// - `table` is a `HashMap<String, Resolution>` containing only
///   `Resolution::Component` entries (kernel hits short-circuit before
///   the map is consulted).
pub struct Resolver {
    table: HashMap<String, Resolution>,
    kernel: HashSet<&'static str>,
}

impl std::fmt::Debug for Resolver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Resolver")
            .field("kernel_count", &self.kernel.len())
            .field("component_count", &self.table.len())
            .finish()
    }
}

impl Resolver {
    /// Look up a tag.  Returns:
    ///
    /// - `Some(&Resolution::Kernel)` if `tag` is in [`KERNEL_PRIMITIVES`]
    /// - `Some(&Resolution::Component { … })` if a dep exports it
    /// - `None` otherwise
    pub fn resolve(&self, tag: &str) -> Option<&Resolution> {
        // Kernel takes precedence: a malicious or careless package
        // can't shadow `Row` even if it tried to export a component
        // named "Row" — the resolver will simply never *consult* the
        // table for kernel-named tags.
        if self.kernel.contains(tag) {
            // Return a reference to a const Kernel.  We carry one
            // sentinel value per resolver instance for this purpose.
            return Some(&KERNEL_RESOLUTION);
        }
        self.table.get(tag)
    }

    /// Whether this tag is known.  Equivalent to `resolve(tag).is_some()`
    /// but slightly cheaper because it avoids returning a reference.
    pub fn knows(&self, tag: &str) -> bool {
        self.kernel.contains(tag) || self.table.contains_key(tag)
    }

    /// Number of dep-exported components in the table.  Useful for
    /// diagnostics / tests.
    pub fn component_count(&self) -> usize {
        self.table.len()
    }

    /// Iterate (component-name, resolution) pairs for non-kernel
    /// entries.  Order is unspecified (it's a HashMap).
    pub fn components(&self) -> impl Iterator<Item = (&str, &Resolution)> {
        self.table.iter().map(|(k, v)| (k.as_str(), v))
    }
}

/// The single shared `Resolution::Kernel` value `resolve` hands out
/// references to.  Defined as a `static` so the reference has `'static`
/// lifetime — same lifetime as the `Resolver` carrying it.
static KERNEL_RESOLUTION: Resolution = Resolution::Kernel;

// ---------------------------------------------------------------------------
// Build entry point
// ---------------------------------------------------------------------------

/// Build a resolver for a user's package.
///
/// `package_root`: the directory containing the user's
/// `mosaic-package.toml`.  May not actually contain a manifest — the
/// resolver still works, just with an empty component table.
///
/// `search_paths`: directories to search for dependencies, in
/// preference order.  Typically this is `[code/packages/]` in this
/// monorepo; in a future cargo-style setup it might be a per-user
/// cache plus a project-local `vendor/` directory.
pub fn build(package_root: &Path, search_paths: &[PathBuf]) -> Result<Resolver, ResolveError> {
    build_with_read_limit(
        package_root,
        search_paths,
        ResolveBudget::default().max_read_bytes,
    )
}

/// [`build`], with `max_read_bytes` as the limit on the manifest bytes it
/// reads in total (#22496).
///
/// Every manifest is read the way the resolve path reads them: only if it
/// resolves inside its own package, only if it is a regular file of at
/// most [`MAX_MANIFEST_BYTES`], and charged against one total, so a user
/// manifest naming thousands of dependencies cannot make it read
/// gigabytes. Before #22496 `build` did none of this, and a parse error
/// quoted the first line of whatever file a link led to.
pub fn build_with_read_limit(
    package_root: &Path,
    search_paths: &[PathBuf],
    max_read_bytes: usize,
) -> Result<Resolver, ResolveError> {
    let mut reads = ManifestReads {
        read: 0,
        max: max_read_bytes,
    };
    // ----------------------------------------------------------------
    // Step 1: read the user's manifest (if any).
    // ----------------------------------------------------------------
    // `symlink_metadata`, not `exists`: a manifest that is a link to
    // nothing is refused, not taken for no manifest at all.
    let manifest_path = package_root.join("mosaic-package.toml");
    let user_manifest = if std::fs::symlink_metadata(&manifest_path).is_ok() {
        // The user's own manifest being malformed isn't quite a "bad
        // dependency", but mapping it to the same variant keeps the error
        // model small and the message clear.
        let root = canonical_package_root(package_root)?;
        Some(reads.read("<user>", &manifest_path, &root)?)
    } else {
        None
    };

    // ----------------------------------------------------------------
    // Step 2: walk dependencies and populate the table.
    // ----------------------------------------------------------------
    let mut table: HashMap<String, Resolution> = HashMap::new();
    // Track which dep exported each component, so DuplicateExport
    // diagnostics can name *both* contributing packages.
    let mut export_origin: HashMap<String, String> = HashMap::new();

    if let Some(manifest) = user_manifest {
        // Name order, so the first error reported is the same on every run
        // (a `HashMap` iterates in a different order each process).
        let mut dependencies: Vec<(&String, &String)> = manifest.dependencies.iter().collect();
        dependencies.sort();
        for (dep_name, requirement) in dependencies {
            // ----- locate the dep on disk -----
            let dep_root = locate_dependency(dep_name, search_paths)?;
            // Canonicalize so `package_path` is absolute regardless of
            // how the caller passed the search paths.
            let dep_root = canonical_package_root(&dep_root)?;

            // ----- read the dep's manifest -----
            let dep_manifest_path = dep_root.join("mosaic-package.toml");
            let dep_manifest = reads.read(dep_name, &dep_manifest_path, &dep_root)?;

            // ----- check the version it declares (§7.4) -----
            check_requirement(
                &manifest,
                &manifest_path,
                dep_name,
                requirement,
                &dep_manifest,
                &dep_root,
            )
            .map_err(|failure| match failure {
                RequirementFailure::Mismatch(mismatch) => ResolveError::VersionMismatch(mismatch),
                RequirementFailure::Invalid(error) => bad_manifest(dep_name, error),
            })?;

            // ----- register each export -----
            for component in &dep_manifest.components.exports {
                if let Some(prior) = export_origin.get(component) {
                    return Err(ResolveError::DuplicateExport {
                        component: component.clone(),
                        package_a: prior.clone(),
                        package_b: dep_manifest.package.name.clone(),
                    });
                }
                export_origin.insert(component.clone(), dep_manifest.package.name.clone());
                table.insert(
                    component.clone(),
                    Resolution::Component {
                        package: dep_manifest.package.name.clone(),
                        package_path: dep_root.clone(),
                        component: component.clone(),
                    },
                );
            }
        }
    }

    // ----------------------------------------------------------------
    // Step 3: build the kernel set.
    // ----------------------------------------------------------------
    let kernel: HashSet<&'static str> = KERNEL_PRIMITIVES.iter().copied().collect();

    Ok(Resolver { table, kernel })
}

/// The manifests [`build_with_read_limit`] has read, against its limit.
struct ManifestReads {
    read: usize,
    max: usize,
}

impl ManifestReads {
    /// `package`'s manifest at `path`, read from inside `root` (canonical),
    /// charged, then parsed.
    fn read(
        &mut self,
        package: &str,
        path: &Path,
        root: &Path,
    ) -> Result<MosaicPackage, ResolveError> {
        let text = read_contained(path, MAX_MANIFEST_BYTES, root).map_err(|unread| {
            bad_manifest(
                package,
                match unread {
                    Unread::Refused(detail) => detail,
                    Unread::Escaped => escaped_manifest(path),
                    Unread::Io(e) => format!("{}: {e}", path.display()),
                },
            )
        })?;
        // Charged after the read, which `MAX_MANIFEST_BYTES` bounds; nothing
        // past the limit is parsed.
        self.read = self.read.saturating_add(text.len());
        if self.read > self.max {
            return Err(ResolveError::ReadLimitExceeded {
                package: package.to_string(),
                max: self.max,
            });
        }
        mosaic_package_manifest::parse(&text).map_err(|e| bad_manifest(package, e.to_string()))
    }
}

/// [`ResolveError::BadDependencyManifest`], its text bounded when it is
/// stored, not only when it is printed (#22496): it is public, and a
/// caller that logs `error` itself never sees [`Display`]'s bound.
///
/// [`Display`]: std::fmt::Display
fn bad_manifest(package: &str, error: String) -> ResolveError {
    ResolveError::BadDependencyManifest {
        package: package.to_string(),
        error: bounded_detail(error),
    }
}

/// `package_root`, canonical, for checking what is read from it.
fn canonical_package_root(package_root: &Path) -> Result<PathBuf, ResolveError> {
    std::fs::canonicalize(package_root)
        .map_err(|e| ResolveError::Io(format!("canonicalize {package_root:?}: {e}")))
}

/// Find a dependency by name in the given search paths.
///
/// Returns the first directory found.  We try the `mosaic-pkg-<name>`
/// form first (UI29 §4.1 convention) and fall back to the literal
/// `<name>`.
fn locate_dependency(dep_name: &str, search_paths: &[PathBuf]) -> Result<PathBuf, ResolveError> {
    // Candidate directory names to try, in order.  If the dep is already
    // named with the `mosaic-pkg-` prefix the two candidates collapse to
    // one — we dedup via a tiny inline check rather than a set.
    let candidates: Vec<String> = if dep_name.starts_with("mosaic-pkg-") {
        vec![dep_name.to_string()]
    } else {
        vec![format!("mosaic-pkg-{dep_name}"), dep_name.to_string()]
    };

    for path in search_paths {
        for candidate in &candidates {
            let candidate_path = path.join(candidate);
            // The manifest must exist for a directory to count as a package.
            // (A bare directory with no manifest is not a package; finding
            // such a directory and then immediately failing on the manifest
            // read would produce a confusing error.)
            //
            // "Exist" as a name, by `symlink_metadata`, not as a file it
            // leads to (`is_file` follows links). A manifest that is a link
            // out of the package, or to nothing, or not a file at all, is
            // the package's, and the read refuses it with one message. With
            // `is_file`, a link to nothing read as "no such package", and a
            // link out as a refusal, which told the package's author whether
            // its target exists on this machine (#22496 review, CWE-203).
            if std::fs::symlink_metadata(candidate_path.join("mosaic-package.toml")).is_ok() {
                return Ok(candidate_path);
            }
        }
    }

    Err(ResolveError::DependencyNotFound {
        package: dep_name.to_string(),
        searched: search_paths.to_vec(),
    })
}

// ---------------------------------------------------------------------------
// Layout package-reference inliner
// ---------------------------------------------------------------------------

/// Errors produced while substituting `pkg::P::C` layout references.
#[derive(Debug, Clone, PartialEq)]
pub enum LayoutResolveError {
    PackageNotFound {
        package: String,
    },
    ComponentNotExported {
        package: String,
        component: String,
        /// The first [`MAX_LISTED_EXPORTS`] exports, each cut to 128 bytes:
        /// a manifest can list ~20,000, and every failure holds its own copy
        /// (#22354).
        available: Vec<String>,
        /// How many components the package exports in all.
        exported: usize,
    },
    ComponentSourceMissing {
        package: String,
        component: String,
        file: PathBuf,
    },
    CircularPackageReference {
        cycle: Vec<(String, String)>,
    },
    /// Resolution would exceed its [`ResolveBudget`] (UI34 §5.1.1, #22272).
    /// Fatal: never collected into [`Self::Multiple`], because the work
    /// past the limit is what the budget exists to prevent. Boxed, as in
    /// [`Self::VersionMismatch`].
    BudgetExceeded(Box<BudgetExceeded>),
    InlineChildrenNotAccepted {
        package: String,
        component: String,
        child_count: usize,
    },
    ManifestParseError {
        package: String,
        path: PathBuf,
        detail: String,
    },
    NestedCompileError {
        package: String,
        component: String,
        detail: String,
    },
    IoError {
        package: String,
        component: String,
        path: PathBuf,
        detail: String,
    },
    /// A `.mil` or `.mll` resolves outside its package, or to nothing.
    /// Where it resolves is not kept (#22496 review): the package's author
    /// chose it, and naming it, or saying whether it exists, would tell
    /// that author about the machine resolving the package.
    SymlinkEscape {
        package: String,
        component: String,
        attempted: PathBuf,
    },
    /// A `pkg::P::C` call site left a required slot of `C` unbound
    /// (UI34 §7, UI13 §1: a slot with no default is required).
    ///
    /// ```text
    /// // DraftEditor.mil                 // JournalApp.mll
    /// slot body-placeholder : text ;     pkg::mosaic-pkg-draft-editor::DraftEditor (
    ///                                       body-value: slot: body )   ← no body-placeholder
    /// ```
    ///
    /// Before this check existed, the unbound `slot: body-placeholder` was
    /// left in the inlined tree, where it named a slot of the *consumer*.
    /// Depending on luck that was a misleading `UnknownSlot` against the
    /// consumer, a silent capture of an unrelated same-named consumer slot,
    /// or an undeclared identifier in generated code
    /// (mosaic-unbound-slot-semantics-v1 §1.3, probes P1, P3 and P12).
    SlotBindingMissing {
        /// The component whose layout holds the call site: the layout being
        /// resolved (`JournalApp`), or `pkg::P::C` for a reference nested
        /// inside another package component's own layout.
        consumer: String,
        /// The package that declares the slot.
        package: String,
        /// The component that declares the slot.
        component: String,
        /// The unbound slot, as declared (kebab-case).
        slot: String,
        /// Where the call site is in `consumer`'s layout. The layout IR has
        /// no source spans, so this is a path of `Tag[part]` (named) or
        /// `Tag#n` (the n-th child, unnamed) segments from the root, e.g.
        /// `Column[app-root] > Row#2 > pkg::mosaic-pkg-lib::Card`.
        call_site: String,
        /// Whether the slot's type can declare a default today (`text`,
        /// `number`, `bool`; UI13 §5 rule 3). Decides whether the message
        /// offers "or give it a default" as a fix.
        defaultable: bool,
    },
    /// A `pkg::P::C` call site names a package `P` that is neither the
    /// referencing package nor one of its declared `[dependencies]`
    /// (mosaic-package-publishing-v1 §10 Phase 1b).
    ///
    /// ```text
    /// # journal-app/mosaic-package.toml     // JournalApp.mll
    /// [dependencies]                        pkg::mosaic-pkg-toolkit::Button ( … )
    /// mosaic-pkg-sheet = "0.4.0"            ↑ mosaic-pkg-toolkit is not listed
    /// ```
    ///
    /// The inliner finds `P` by manifest name anywhere on the search path,
    /// so before this check such a reference compiled. But nothing compared
    /// a version requirement for it (§7.4), because there was none, and the
    /// build tool, which draws its edges from `[dependencies]`, never
    /// rebuilt the consumer when `P` changed.
    ///
    /// Boxed, as [`Self::VersionMismatch`] is, to keep `Result`s small.
    UndeclaredPackageReference(Box<UndeclaredPackageReference>),
    /// A package component's expression names something that is neither
    /// one of its slots nor a `For` binding in scope.
    ///
    /// ```text
    /// // Card.mil: no `hint`       // Card.mll
    /// component Card { … }         If ( when: ( hint > 0 ) ) { … }
    /// ```
    ///
    /// The layout validator treats an expression as opaque text, so this
    /// compiled. After inlining, the free `hint` sat in the consumer's
    /// scope and meant whatever the consumer called `hint`: a silent
    /// capture, and a way for a dependency to read a consumer value it was
    /// never given.
    UndeclaredExpressionIdentifier {
        package: String,
        component: String,
        /// The free name, as written.
        identifier: String,
        /// The whole expression it appears in.
        expression: String,
    },
    /// A package component reads its child-mount slot somewhere other than
    /// the `slot: <name>` mount itself.
    ///
    /// A mount slot is filled by the caller's children, which are spliced in
    /// at the mount, never by a prop, so it has no value anywhere else. Left
    /// in the tree, that reference would mean the consumer's slot of the same
    /// name. That is why the mount slot, alone among `node` and `list<node>`
    /// slots, needs no binding at the call site.
    ChildMountSlotReferenced {
        package: String,
        component: String,
        slot: String,
    },
    /// Several independent errors, reported together so one build shows
    /// every call site to fix rather than the first. Never nested, never
    /// empty, never a single error (that is reported bare).
    Multiple {
        errors: Vec<LayoutResolveError>,
        /// Errors found beyond the reporting cap ([`MAX_REPORTED_ERRORS`])
        /// and left out of `errors`.
        omitted: usize,
    },
    /// A package in the `pkg::` graph — or the consumer, through
    /// [`LayoutPackageResolver::check_dependencies`] — requires a version of
    /// a dependency that the search path does not hold. Boxed, as in
    /// [`ResolveError::VersionMismatch`].
    VersionMismatch(Box<VersionMismatch>),
}

/// At most this many errors are kept in one [`LayoutResolveError::Multiple`].
/// A layout that mounts a broken component in a large `For`-free tree can
/// produce one error per call site; past a hundred, more lines no longer
/// help anyone, and the rest are only counted.
pub const MAX_REPORTED_ERRORS: usize = 100;

// ---------------------------------------------------------------------------
// Composition budget (UI34 §5.1.1, #22272)
// ---------------------------------------------------------------------------

/// Limits on what resolving one layout may produce.
///
/// The parser caps each file's nesting, but inlining *composes* files. A
/// dependency made of individually legal files could compose without bound:
///
/// | shape                                    | without a budget            |
/// |------------------------------------------|-----------------------------|
/// | 201 components × 40 nested `Column`s     | ~8,040 levels: stack overflow, the process aborts |
/// | n components each mounting the next twice | 2^(n+1) − 1 nodes: n = 20 took 50 s, n ≈ 30 ran out of memory |
///
/// One budget is spent by both walks of a resolution (the required-binding
/// check and the inlining), so the limits hold for the whole artefact, not
/// per file or per pass.
///
/// | limit            | default | real need, measured 2026-12-21     |
/// |------------------|---------|------------------------------------|
/// | `max_depth`      | 64      | 20: TaskApp, the deepest real app  |
/// | `max_nodes`      | 100,000 | 435: TaskApp, the largest          |
/// | `max_components` | 1,024   | under 30 distinct components       |
/// | `max_bytes`      | 8 MiB   | 22 KB: EngramApp, the largest      |
/// | `max_read_bytes` | 16 MiB  | 544 KB: every Mosaic source in the repository (2026-12-22) |
///
/// The depth limit is a stack bound, for this crate and for every consumer
/// of the tree it returns. It bounds two things, because a component can be
/// inlined without adding depth (an alias, `layout A { B }`, or content
/// forwarded to another component as its children):
///
/// - the composed tree's depth, checked *before* a walk recurses into a
///   level, and before a substitution builds a subtree that would pass it;
/// - the mount chain, the components inlined one inside another, checked
///   before a walk descends into one more.
///
/// So each walk recurses at most `max_depth` levels plus `max_depth` links,
/// whatever the input, and no subtree past the limit is ever built. The
/// limit is
/// sized for a 1 MB stack (the Windows main-thread default) in an
/// unoptimised build, where frames are largest:
///
/// - this resolver: about 1.2 KB per level, so 64 levels use about 80 KB
///   (`tests/budget.rs` runs the deepest legal chain on a 1 MB thread);
/// - `mosaic-emit-html`, which recurses over the result: about 8–10 KB per
///   level. It overflowed 1 MB between 96 and 128 levels, which ruled out 128.
///   Its own test emits a tree of this depth on a 1 MB thread.
///
/// The byte limit bounds what the nodes *carry*, which the node limit does
/// not (#22352). Substitution copies a bound value into every reader and
/// pastes a bound expression into every place it is read, so a chain of
/// seven components, each reading its slot ten times in one expression,
/// built 152 MB in a tree of seven nodes. Each mount is charged the text it
/// writes (see [`node_bytes`]): its callee's layout, before it is copied,
/// and then what binding adds, before each value is copied in. The byte
/// limit is also why an expression that substitution makes deeper is held
/// to `max_depth` brackets (see [`Growth`]): the same chain, adding one
/// bracket per link instead of ten copies, stays small but nests past what
/// a recursive expression parser downstream can hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolveBudget {
    /// Deepest node of the composed output tree (the root is depth 1), and
    /// the longest mount chain: components inlined one inside another.
    pub max_depth: usize,
    /// Nodes in the composed output tree.
    pub max_nodes: usize,
    /// Distinct `(package, component)` pairs loaded or attempted, and the
    /// most distinct components one layout may mount.
    pub max_components: usize,
    /// Bytes of text all the mounts of one resolution write: tags, part
    /// names, prop names and prop values (see [`node_bytes`]).
    pub max_bytes: usize,
    /// Bytes of package files one resolver reads, over all its
    /// resolutions: manifests, `.mil` and `.mll` (#22377). Each file is
    /// read and compiled at most once, and charged before it is compiled.
    /// Each file is capped on its own, but compiling costs about 1.2 s per
    /// MiB in a release build, and nothing capped the total.
    pub max_read_bytes: usize,
}

impl ResolveBudget {
    /// The defaults (see the table on [`ResolveBudget`]).
    pub const DEFAULT: Self = Self {
        max_depth: 64,
        max_nodes: 100_000,
        max_components: 1_024,
        max_bytes: 8 << 20,
        max_read_bytes: 16 << 20,
    };
}

impl Default for ResolveBudget {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Which [`ResolveBudget`] limit was exceeded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BudgetLimit {
    Depth,
    Nodes,
    Components,
    Bytes,
    /// [`ResolveBudget::max_read_bytes`]: the file that would pass it is
    /// refused before it is compiled.
    Reads,
}

impl std::fmt::Display for BudgetLimit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Depth => "depth",
            Self::Nodes => "node",
            Self::Components => "component",
            Self::Bytes => "byte",
            Self::Reads => "read",
        })
    }
}

impl From<BudgetExceeded> for LayoutResolveError {
    fn from(exceeded: BudgetExceeded) -> Self {
        Self::BudgetExceeded(Box::new(exceeded))
    }
}

/// The payload of [`LayoutResolveError::BudgetExceeded`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BudgetExceeded {
    pub limit: BudgetLimit,
    /// The limit's value, which the layout would have passed.
    pub max: usize,
    /// The components mounted, outermost first, on the way to the node that
    /// passed the limit. Empty when the consumer's own layout passed it.
    pub mount_chain: Vec<(String, String)>,
}

/// At most this many mount-chain entries are printed, half from each end.
/// The chain can be `max_depth` long, and a diagnostic must stay readable.
const MAX_PRINTED_CHAIN: usize = 16;

/// `pkg::P::A > pkg::P::B > …`, at most [`MAX_PRINTED_CHAIN`] entries, half
/// from each end, so a diagnostic stays one readable line however long the
/// chain it describes.
fn print_chain(chain: &[(String, String)]) -> String {
    let name = |(pkg, comp): &(String, String)| format!("pkg::{pkg}::{comp}");
    let join = |part: &[(String, String)]| part.iter().map(name).collect::<Vec<_>>().join(" > ");
    if chain.len() <= MAX_PRINTED_CHAIN {
        return join(chain);
    }
    let half = MAX_PRINTED_CHAIN / 2;
    format!(
        "{} > … {} more … > {}",
        join(&chain[..half]),
        chain.len() - 2 * half,
        join(&chain[chain.len() - half..])
    )
}

impl std::fmt::Display for BudgetExceeded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "resolving the layout exceeded its {} budget of {}",
            self.limit, self.max
        )?;
        if self.mount_chain.is_empty() {
            return f.write_str(" in the consumer's own layout");
        }
        let shown = print_chain(&self.mount_chain);
        write!(
            f,
            "; mount chain: {shown}. A component in this chain nests or repeats \
             without bound; if the layout is trusted and really this large, \
             raise the limit with `LayoutPackageResolver::with_budget`"
        )
    }
}

/// What one resolution has spent of its [`ResolveBudget`]. Created once per
/// [`LayoutPackageResolver::resolve`] and handed from the binding check to
/// the inlining walk, so both draw on the same counters.
struct Spent {
    budget: ResolveBudget,
    /// Output nodes produced so far (inlining walk).
    nodes: usize,
    /// Distinct components loaded so far (both walks).
    components: HashSet<(String, String)>,
    /// Bytes of text the mounts so far have written (inlining walk).
    bytes: usize,
}

impl Spent {
    fn new(budget: ResolveBudget) -> Self {
        Self {
            budget,
            nodes: 0,
            components: HashSet::new(),
            bytes: 0,
        }
    }

    fn exceeded(limit: BudgetLimit, max: usize, chain: &[(String, String)]) -> LayoutResolveError {
        LayoutResolveError::BudgetExceeded(Box::new(BudgetExceeded {
            limit,
            max,
            mount_chain: chain.to_vec(),
        }))
    }

    /// May a walk visit a node at `depth`? Checked before recursing, so
    /// the walk's own stack is bounded by the limit.
    fn depth(&self, depth: usize, chain: &[(String, String)]) -> Result<(), LayoutResolveError> {
        if depth > self.budget.max_depth {
            return Err(Self::exceeded(
                BudgetLimit::Depth,
                self.budget.max_depth,
                chain,
            ));
        }
        Ok(())
    }

    /// May one more component be inlined inside those of `chain`, which
    /// already holds it? The mount chain is held to `max_depth` as well as
    /// the tree, because a component need not add depth: an alias
    /// (`layout A { B }`) adds none, so a chain of 1,000 aliases is one
    /// node deep, and every walk here recurses once per link.
    fn chain(&self, chain: &[(String, String)]) -> Result<(), LayoutResolveError> {
        if chain.len() > self.budget.max_depth {
            return Err(Self::exceeded(
                BudgetLimit::Depth,
                self.budget.max_depth,
                chain,
            ));
        }
        Ok(())
    }

    /// May the node at `depth`, already counted, gain a subtree `height`
    /// levels tall holding `nodes` more nodes? Asked before a substitution
    /// builds that subtree (see [`Shape`]), so a refused one is never built.
    ///
    /// Both are lower bounds on what the subtree finally holds: inlining
    /// only ever replaces a node with at least one node, so the walk that
    /// follows would refuse the same tree, later and after building it.
    fn room(
        &self,
        depth: usize,
        height: usize,
        nodes: usize,
        chain: &[(String, String)],
    ) -> Result<(), LayoutResolveError> {
        self.depth(depth.saturating_add(height), chain)?;
        if self.nodes.saturating_add(nodes) > self.budget.max_nodes {
            return Err(Self::exceeded(
                BudgetLimit::Nodes,
                self.budget.max_nodes,
                chain,
            ));
        }
        Ok(())
    }

    /// May a mount copy a callee of `size` bytes? Asked before the copy.
    fn bytes(&self, size: usize, chain: &[(String, String)]) -> Result<(), LayoutResolveError> {
        if self.bytes.saturating_add(size) > self.budget.max_bytes {
            return Err(self.overran(Overrun::Bytes, chain));
        }
        Ok(())
    }

    /// What the rest of the byte budget allows one mount to write.
    fn growth(&self) -> Growth {
        Growth {
            size: 0,
            limit: self.budget.max_bytes.saturating_sub(self.bytes),
            max_depth: self.budget.max_depth,
        }
    }

    /// The error for a [`Growth`] that would have passed its limit.
    fn overran(&self, overrun: Overrun, chain: &[(String, String)]) -> LayoutResolveError {
        match overrun {
            Overrun::Bytes => Self::exceeded(BudgetLimit::Bytes, self.budget.max_bytes, chain),
            Overrun::Depth => Self::exceeded(BudgetLimit::Depth, self.budget.max_depth, chain),
        }
    }

    /// Count one more output node.
    fn node(&mut self, chain: &[(String, String)]) -> Result<(), LayoutResolveError> {
        self.nodes += 1;
        if self.nodes > self.budget.max_nodes {
            return Err(Self::exceeded(
                BudgetLimit::Nodes,
                self.budget.max_nodes,
                chain,
            ));
        }
        Ok(())
    }

    /// Count `pkg::comp` if it has not been loaded before in this resolution.
    fn component(
        &mut self,
        pkg: &str,
        comp: &str,
        chain: &[(String, String)],
    ) -> Result<(), LayoutResolveError> {
        if self.components.insert((pkg.to_string(), comp.to_string()))
            && self.components.len() > self.budget.max_components
        {
            return Err(Self::exceeded(
                BudgetLimit::Components,
                self.budget.max_components,
                chain,
            ));
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// What an error may hold and print (#22354)
// ---------------------------------------------------------------------------
//
// An error is built from what a package supplies: its export list, its
// compiler's messages, its manifest, the names of its files. A package is
// untrusted input, so an error holds a bounded amount of it, and prints it
// escaped:
//
//   supplied                      held                      printed
//   ────────────────────────────  ────────────────────────  ─────────────────
//   20,000 exports                the first 8, and a count  `{:?}` (escaped)
//   a 50 MB compiler dump         4 KiB and the bytes cut   control/bidi escaped
//   a path named `x<ESC>[2J\n…`   as is                     `x\u{1b}[2J\u{a}…`
//
// Escaping (CWE-150): a terminal acts on ESC sequences, a newline forges a
// new log line, and U+202E reverses the text after it. Each such character
// is printed as `\u{…}`, so a reader still sees exactly what the name holds.

/// The most exports a [`LayoutResolveError::ComponentNotExported`] lists.
pub const MAX_LISTED_EXPORTS: usize = 8;

/// The most bytes of a package's text one error detail holds (a compiler's
/// messages, a manifest error), before the `… (N bytes omitted)` marker.
pub const MAX_ERROR_DETAIL_BYTES: usize = 4096;

/// The most bytes of one listed export name, before its `…`.
const MAX_LISTED_NAME_BYTES: usize = 128;

/// The longest prefix of `text` of at most `max` bytes that ends on a
/// character boundary.
/// The most bytes of any one name an error holds: a package, component,
/// consumer, slot or identifier, a call-site segment, or an entry of a cycle
/// or a mount chain (#22376). Names come from package and consumer text: a
/// tag can name a 300 KB package, a `.mil` can declare a 500 KB slot. A
/// longer name keeps its first 96 bytes and its length, as
/// `prefix… (N bytes)`, which is at most this long.
pub const MAX_ERROR_NAME_BYTES: usize = 128;

/// The most segments of a call-site path an error holds: the last ones,
/// which end at the call site itself, after `… N more >` (#22376). A path
/// is as long as the tree is deep, and 100 errors under a 720 KB path
/// printed 72 MB.
pub const MAX_CALL_SITE_SEGMENTS: usize = 8;

/// How much of a name past [`MAX_ERROR_NAME_BYTES`] is kept: room for the
/// `… (N bytes)` that follows, for any `N` a `usize` holds.
const KEPT_NAME_BYTES: usize = 96;

/// `name`, or its first [`KEPT_NAME_BYTES`] and its length when it is
/// longer than [`MAX_ERROR_NAME_BYTES`].
///
/// ```text
/// name length   kept
/// ≤ 128         the whole name
/// 129           the first 96 bytes + "… (129 bytes)"
/// 500,001       the first 96 bytes + "… (500001 bytes)"
/// ```
fn bounded_name(name: &str) -> String {
    if name.len() <= MAX_ERROR_NAME_BYTES {
        return name.to_string();
    }
    format!("{}… ({} bytes)", prefix(name, KEPT_NAME_BYTES), name.len())
}

/// Cut `name` in place to [`bounded_name`].
fn bound_name(name: &mut String) {
    if name.len() > MAX_ERROR_NAME_BYTES {
        *name = bounded_name(name);
    }
}

/// The call site at `path`: its last [`MAX_CALL_SITE_SEGMENTS`] segments,
/// each a [`bounded_name`], joined by ` > `, after `… N more > ` when some
/// were left out. Built from the segments, so a long path is never joined.
fn call_site(path: &[String]) -> String {
    let skipped = path.len().saturating_sub(MAX_CALL_SITE_SEGMENTS);
    let kept = path[skipped..]
        .iter()
        .map(|segment| bounded_name(segment))
        .collect::<Vec<_>>()
        .join(" > ");
    if skipped == 0 {
        kept
    } else {
        format!("… {skipped} more > {kept}")
    }
}

impl LayoutResolveError {
    /// Cut every name this error holds to [`MAX_ERROR_NAME_BYTES`]
    /// (#22376). Applied when an error is recorded and to every error a
    /// resolution returns, so whatever path built it, what leaves the
    /// resolver is bounded. Call sites are built bounded ([`call_site`]);
    /// details, export lists and quoted expressions have their own caps.
    fn bound_names(&mut self) {
        use LayoutResolveError as E;
        let pair = |(pkg, comp): &mut (String, String)| {
            bound_name(pkg);
            bound_name(comp);
        };
        match self {
            E::PackageNotFound { package } | E::ManifestParseError { package, .. } => {
                bound_name(package)
            }
            E::ComponentNotExported {
                package, component, ..
            }
            | E::ComponentSourceMissing {
                package, component, ..
            }
            | E::InlineChildrenNotAccepted {
                package, component, ..
            }
            | E::NestedCompileError {
                package, component, ..
            }
            | E::IoError {
                package, component, ..
            }
            | E::SymlinkEscape {
                package, component, ..
            } => {
                bound_name(package);
                bound_name(component);
            }
            E::CircularPackageReference { cycle } => cycle.iter_mut().for_each(pair),
            E::BudgetExceeded(exceeded) => exceeded.mount_chain.iter_mut().for_each(pair),
            E::SlotBindingMissing {
                consumer,
                package,
                component,
                slot,
                ..
            } => {
                bound_name(consumer);
                bound_name(package);
                bound_name(component);
                bound_name(slot);
            }
            E::UndeclaredPackageReference(reference) => {
                bound_name(&mut reference.consumer);
                bound_name(&mut reference.package);
                bound_name(&mut reference.component);
            }
            E::UndeclaredExpressionIdentifier {
                package,
                component,
                identifier,
                ..
            } => {
                bound_name(package);
                bound_name(component);
                bound_name(identifier);
            }
            E::ChildMountSlotReferenced {
                package,
                component,
                slot,
            } => {
                bound_name(package);
                bound_name(component);
                bound_name(slot);
            }
            E::Multiple { errors, .. } => errors.iter_mut().for_each(Self::bound_names),
            E::VersionMismatch(mismatch) => {
                bound_name(&mut mismatch.dependent);
                bound_name(&mut mismatch.dependency);
            }
        }
    }

    /// This error with [`Self::bound_names`] applied.
    fn bounded(mut self) -> Self {
        self.bound_names();
        self
    }
}

fn prefix(text: &str, max: usize) -> &str {
    if text.len() <= max {
        return text;
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// `detail`, cut to [`MAX_ERROR_DETAIL_BYTES`] with a note of what was cut.
fn bounded_detail(detail: String) -> String {
    if detail.len() <= MAX_ERROR_DETAIL_BYTES {
        return detail;
    }
    let kept = prefix(&detail, MAX_ERROR_DETAIL_BYTES);
    format!("{kept}… ({} bytes omitted)", detail.len() - kept.len())
}

/// The first [`MAX_LISTED_EXPORTS`] of `exports`, each cut to
/// [`MAX_LISTED_NAME_BYTES`].
fn listed_exports(exports: &[String]) -> Vec<String> {
    exports
        .iter()
        .take(MAX_LISTED_EXPORTS)
        .map(|name| match prefix(name, MAX_LISTED_NAME_BYTES) {
            whole if whole.len() == name.len() => name.clone(),
            cut => format!("{cut}…"),
        })
        .collect()
}

/// Text a package supplied, printed with control and bidi characters
/// escaped as `\u{…}`.
struct Shown<'a>(&'a str);

impl std::fmt::Display for Shown<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use std::fmt::Write;
        for c in self.0.chars() {
            if c.is_control() || is_bidi_control(c) {
                write!(f, "{}", c.escape_unicode())?;
            } else {
                f.write_char(c)?;
            }
        }
        Ok(())
    }
}

/// A path, printed as [`Shown`] text (lossily, if it is not UTF-8).
struct ShownPath<'a>(&'a Path);

impl std::fmt::Display for ShownPath<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", Shown(&self.0.to_string_lossy()))
    }
}

/// The Unicode bidirectional formatting characters (UAX #9), which reorder
/// the text around them when displayed (CVE-2021-42574, "Trojan Source").
fn is_bidi_control(c: char) -> bool {
    matches!(
        c,
        '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
    )
}

impl std::fmt::Display for LayoutResolveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::PackageNotFound { package } => {
                write!(f, "package `{package}` was not found in the search path")
            }
            Self::ComponentNotExported {
                package,
                component,
                available,
                exported,
            } => {
                write!(f, "package `{package}` does not export `{component}`; ")?;
                // `{:?}` escapes what a name holds; manifest validation
                // already allows only PascalCase.
                if *exported > available.len() {
                    write!(f, "{exported} exports, the first {}: {available:?}", available.len())
                } else {
                    write!(f, "available exports: {available:?}")
                }
            }
            Self::ComponentSourceMissing {
                package,
                component,
                file,
            } => write!(
                f,
                "package `{package}` component `{component}` is missing {}",
                ShownPath(file)
            ),
            Self::CircularPackageReference { cycle } => {
                write!(f, "circular package reference: {}", print_chain(cycle))
            }
            Self::BudgetExceeded(exceeded) => write!(f, "{exceeded}"),
            Self::InlineChildrenNotAccepted {
                package,
                component,
                child_count,
            } => write!(
                f,
                "component `{package}::{component}` received {child_count} inline child node(s) but its layout has no typed `slot: <name>` child mount"
            ),
            Self::ManifestParseError {
                package,
                path,
                detail,
            } => write!(
                f,
                "package `{package}` manifest {} could not be parsed: {}",
                ShownPath(path),
                Shown(detail)
            ),
            Self::NestedCompileError {
                package,
                component,
                detail,
            } => write!(
                f,
                "package `{package}` component `{component}` failed to compile: {}",
                Shown(detail)
            ),
            Self::IoError {
                package,
                component,
                path,
                detail,
            } => write!(
                f,
                "io error while resolving `{package}`/`{component}` at {}: {}",
                ShownPath(path),
                Shown(detail)
            ),
            Self::SymlinkEscape {
                package,
                component,
                attempted,
            } => write!(
                f,
                "package `{package}` component `{component}` source {} resolves outside its package, or to nothing",
                ShownPath(attempted)
            ),
            Self::SlotBindingMissing {
                consumer,
                package,
                component,
                slot,
                call_site,
                defaultable,
            } => {
                write!(
                    f,
                    "`{consumer}` mounts `pkg::{package}::{component}` at {call_site} without binding its required slot `{slot}`; bind `{slot}` at the call site"
                )?;
                if *defaultable {
                    write!(
                        f,
                        ", or give it a default in {component}.mil (`slot {slot} : <type> = <value> ;`)"
                    )
                } else {
                    write!(f, " (a slot of this type cannot have a default)")
                }
            }
            Self::UndeclaredPackageReference(reference) => write!(f, "{reference}"),
            Self::UndeclaredExpressionIdentifier {
                package,
                component,
                identifier,
                expression,
            } => write!(
                f,
                "package `{package}` component `{component}` uses `{identifier}` in the expression `{}`, but `{identifier}` is neither a slot declared in {component}.mil nor a `For` binding in scope; declare the slot, or use a name that is one",
                Shown(expression)
            ),
            Self::ChildMountSlotReferenced {
                package,
                component,
                slot,
            } => write!(
                f,
                "package `{package}` component `{component}` reads its child-mount slot `{slot}` outside the `slot: {slot}` mount; the caller's children fill that slot only at the mount, so it has no value anywhere else"
            ),
            Self::Multiple { errors, omitted } => {
                write!(
                    f,
                    "{} errors resolving package references:",
                    errors.len() + omitted
                )?;
                for (index, error) in errors.iter().enumerate() {
                    write!(f, "\n  {}. {error}", index + 1)?;
                }
                if *omitted > 0 {
                    write!(f, "\n  … and {omitted} more")?;
                }
                Ok(())
            }
            Self::VersionMismatch(mismatch) => write!(f, "{mismatch}"),
        }
    }
}

impl std::error::Error for LayoutResolveError {}

/// Substitutes `pkg::P::C` nodes in a compiled [`LayoutDef`].
///
/// The inliner is intentionally source-level: it compiles the referenced
/// package component's `.mil`/`.mll`, rewires call-site slot/event bindings,
/// qualifies sibling component references, and leaves backend emitters with a
/// layout tree containing no qualified tags.
pub struct LayoutPackageResolver {
    search_paths: Vec<PathBuf>,
    /// Components loaded so far. Shared, not cloned, on every lookup: a
    /// mount is charged a callee's size before it copies it (#22353).
    cache: Mutex<HashMap<(String, String), Arc<ResolvedComponent>>>,
    /// Components that failed to load, and why.
    failed: Mutex<HashMap<(String, String), LayoutResolveError>>,
    /// Each component's compiled `.mil`, or why it could not be compiled:
    /// its interface for `check_callee_scope` and the binding check, and
    /// the descriptor its `.mll` is validated against. Compiled once per
    /// resolver; the interface load and the component load each compiled it
    /// (#22377). Shared, not cloned, by every layout that mounts the
    /// component (#22374).
    models: Mutex<ModelCache>,
    /// Bytes of package files read so far, against
    /// [`ResolveBudget::max_read_bytes`].
    read: AtomicUsize,
    /// Every package on the search path, by name, read on the first lookup.
    /// A miss is a lookup too: before, each one rescanned the whole path,
    /// and each declared dependency is a lookup (#22355). The path is read
    /// once per resolver, so one build sees one consistent set of packages.
    index: OnceLock<SearchIndex>,
    /// Every manifest read so far, by path: parsed once per resolver, not
    /// once per mount. Failures are kept too, so a broken manifest on the
    /// search path is read once however many lookups pass it.
    manifests: Mutex<HashMap<PathBuf, Result<Arc<MosaicPackage>, ManifestFailure>>>,
    /// Each package's exports as a set, built once per resolver. Every
    /// mount asks whether a tag is one; a list copied and scanned per mount
    /// and per node made 20,000 exports cost 176× an empty list (#22353).
    exports: Mutex<HashMap<String, Exports>>,
    /// Packages whose own `[dependencies]` have already been checked, so a
    /// package inlined from many times is checked once.
    checked: Mutex<HashSet<String>>,
    /// The `[dependencies]` of the package whose layout is being resolved,
    /// when the caller supplied its manifest ([`Self::with_consumer`]).
    /// `None` leaves the consumer's own `pkg::` references unchecked; the
    /// references inside package components are checked regardless, against
    /// each package's own manifest.
    consumer: Option<DeclaredDependencies>,
    /// The limits every resolution spends against ([`Self::with_budget`]).
    budget: ResolveBudget,
}

/// What one manifest lets its layouts reference: the package itself and
/// its declared dependencies (mosaic-package-publishing-v1 §10 Phase 1b).
///
/// ```text
/// [package] name = "journal-app"     pkg::journal-app::Entry          → itself, fine
/// [dependencies]                     pkg::mosaic-pkg-sheet::Sheet     → declared, fine
/// mosaic-pkg-sheet = "0.4.0"         pkg::mosaic-pkg-toolkit::Button  → UNDECLARED
/// ```
///
/// Self-references are allowed because authors never write them but the
/// artifact builder does: it rewrites a package's bare sibling references
/// to `pkg::<self>::C` before resolving.
#[derive(Debug, Clone)]
struct DeclaredDependencies {
    /// `[package].name`.
    package: String,
    /// The `[dependencies]` keys, which are package names.
    dependencies: HashSet<String>,
    /// Where the manifest lives: the file an error tells the author to fix.
    manifest_path: PathBuf,
}

impl DeclaredDependencies {
    fn from_manifest(manifest: &MosaicPackage, manifest_path: &Path) -> Self {
        Self {
            package: manifest.package.name.clone(),
            dependencies: manifest.dependencies.keys().cloned().collect(),
            manifest_path: manifest_path.to_path_buf(),
        }
    }

    /// Whether a layout governed by this manifest may reference `pkg`.
    fn allows(&self, pkg: &str) -> bool {
        pkg == self.package || self.dependencies.contains(pkg)
    }
}

/// Each `(package, component)`'s interface, or `None` when it could not
/// be loaded.
type ModelCache = HashMap<(String, String), Result<Arc<Model>, LayoutResolveError>>;

/// What a component's `.mil` compiles to, as the resolver keeps it.
struct Model {
    interface: Arc<Interface>,
    /// The names of its emits: a call site may bind them too.
    emits: Vec<String>,
    /// The interface descriptor its `.mll` is validated against.
    descriptor_json: String,
}

/// A component's declared slots, as its `.mil` lists them, read once into
/// the shape every question about them needs (#22374).
///
/// A call site asks "is `word` a value of the `one-of` slot `prop`?" for
/// each bare word it writes, and a mount asks which `one-of` slots its
/// props bind. Scanning the slot list for each question made both
/// O(slots) per word or mount, and a `.mil` can declare 35,000 slots. So
/// each `one-of` slot's values are kept as a set, by slot name, with the
/// slot's position so a mount can still visit them in declaration order.
struct Interface {
    /// Every slot, in declaration order. A `one-of` slot's values are moved
    /// out into `one_of`, so its type here is `OneOf` with no values: what
    /// reads `slots` needs only each slot's name and type class, and keeping
    /// both copies cost 35 MB more per 1 MB `.mil` (#22374 review).
    slots: Vec<mosmodel_compiler::SlotDecl>,
    /// Each `one-of` slot's position in `slots` and its values.
    one_of: HashMap<String, (usize, HashSet<String>)>,
}

impl Interface {
    fn new(mut slots: Vec<mosmodel_compiler::SlotDecl>) -> Self {
        let mut one_of = HashMap::new();
        for (index, slot) in slots.iter_mut().enumerate() {
            if let mosmodel_compiler::SlotType::OneOf(values) = &mut slot.r#type {
                // Slot names are unique (mosmodel rejects a duplicate), so
                // no entry replaces another.
                let values: HashSet<String> = std::mem::take(values).into_iter().collect();
                one_of.insert(slot.name.clone(), (index, values));
            }
        }
        Self { slots, one_of }
    }

    /// Whether `word` is one of the values the `one-of` slot `prop`
    /// declares. False when `prop` is not a `one-of` slot.
    fn is_one_of_value(&self, prop: &str, word: &str) -> bool {
        self.one_of
            .get(prop)
            .is_some_and(|(_, values)| values.contains(word))
    }
}

/// One part renamed because its component was mounted more than once
/// (UI34 §5 step 4). `from` is the authored name, `to` the name it has in
/// this mount. The artifact builder copies `from`'s style to `to`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartRename {
    pub package: String,
    pub component: String,
    pub from: String,
    pub to: String,
}

/// State carried through one resolve: the in-flight `(P, C)` stack (cycle
/// detection), how many times each `(P, C)` has been mounted so far, and the
/// renames made.
struct ResolveState {
    /// The budget, carried over from the binding check.
    spent: Spent,
    visiting: Vec<(String, String)>,
    mounts: HashMap<(String, String), usize>,
    renames: Vec<PartRename>,
}

/// The packages on a resolver's search path (see
/// [`LayoutPackageResolver::scan_search_path`]).
#[derive(Default)]
struct SearchIndex {
    /// Package name → its directory: the first to declare the name, in
    /// search-path order.
    by_name: HashMap<String, PathBuf>,
    /// The first manifest refused unread, and why: it might have been the
    /// package a failed lookup wanted.
    refused: Option<(PathBuf, String)>,
    /// Set when reading the manifests took the resolver past
    /// `max_read_bytes`; the scan stopped there, so a package it did not
    /// reach is reported as this, not as missing (#22377).
    over_budget: Option<BudgetExceeded>,
}

/// A package's `[components].exports`, as a set shared by every lookup.
type Exports = Arc<HashSet<String>>;

/// Where a substitution lands, for its budget check: the depth of the
/// node it replaces, what has been spent, and the mount chain to report.
struct Fit<'a> {
    depth: usize,
    spent: &'a mut Spent,
    chain: &'a [(String, String)],
}

struct ResolvedComponent {
    layout: LayoutDef,
    /// The defaults of the slots its layout names, by either spelling.
    /// Binding looks up only names the layout mentions, so a default the
    /// layout never names could never be read: keeping it only made every
    /// mount copy it. A component with 38,000 defaulted slots and a
    /// one-node layout, mounted 99,000 times, took 505 s (#22374).
    default_bindings: HashMap<String, LayoutPropValue>,
    /// The component's interface: every slot its `.mil` declares. The
    /// required-binding check reads this, never the layout (§ "Required
    /// bindings" below).
    interface: Arc<Interface>,
    /// The names a call-site prop may bind: its slots and its emits. A
    /// set, so a mount filters its props in O(props), not O(props × slots)
    /// (#22374).
    bindable: HashSet<String>,
    /// The names of the slots a call site must bind: every slot without a
    /// default except the one its layout's `slot: <name>` child mount names,
    /// which a call site fills with children instead of a prop. A set, so a
    /// call site finds how many it leaves unbound in O(its props), not
    /// O(slots) (#22372).
    required: HashSet<String>,
    /// The distinct components its layout mounts. Loading it loaded their
    /// interfaces, so the binding walk counts them as soon as it loads it.
    mounts: Vec<(String, String)>,
    /// [`tree_bytes`] of `layout`: what one mount copies before binding.
    bytes: usize,
}

impl LayoutPackageResolver {
    pub fn new(search_paths: Vec<PathBuf>) -> Self {
        Self {
            search_paths,
            cache: Mutex::new(HashMap::new()),
            failed: Mutex::new(HashMap::new()),
            models: Mutex::new(HashMap::new()),
            read: AtomicUsize::new(0),
            index: OnceLock::new(),
            manifests: Mutex::new(HashMap::new()),
            exports: Mutex::new(HashMap::new()),
            checked: Mutex::new(HashSet::new()),
            consumer: None,
            budget: ResolveBudget::DEFAULT,
        }
    }

    /// Replace the [`ResolveBudget`] (default [`ResolveBudget::DEFAULT`]).
    /// Raise it only for layouts you trust: it is what stops a hostile
    /// dependency from exhausting the compiler's stack or memory.
    pub fn with_budget(mut self, budget: ResolveBudget) -> Self {
        self.budget = budget;
        self
    }

    /// Name the package whose layouts this resolver resolves, so the
    /// layouts' own `pkg::P::C` references are checked against its
    /// `[dependencies]` (mosaic-package-publishing-v1 §10 Phase 1b).
    ///
    /// ```text
    /// LayoutPackageResolver::new(search_paths)
    ///     .with_consumer(&manifest, &package_root.join("mosaic-package.toml"))
    /// ```
    ///
    /// Without it, only the references *inside* package components are
    /// checked, each against its own package's manifest: a resolver handed
    /// a bare layout has no `[dependencies]` to check that layout against.
    /// `manifest_path` is where `manifest` was read from. An
    /// [`LayoutResolveError::UndeclaredPackageReference`] names it as the
    /// file to fix.
    pub fn with_consumer(mut self, manifest: &MosaicPackage, manifest_path: &Path) -> Self {
        self.consumer = Some(DeclaredDependencies::from_manifest(manifest, manifest_path));
        self
    }

    /// Check a package's `[dependencies]` requirements against the packages
    /// this resolver's search path holds (mosaic-package-publishing-v1 §7.4).
    ///
    /// [`Self::resolve`] already does this for every package it inlines
    /// from. What it cannot see is the *consumer* — the package whose layout
    /// it was handed — so a package build calls this once with the
    /// consumer's own manifest before resolving any layout.
    ///
    /// `dependent_manifest` is where `dependent` was read from; it is named
    /// in the error as the file to fix.
    ///
    /// A declared dependency that the search path does not hold is skipped
    /// here, exactly as before this check existed: the build fails with
    /// [`LayoutResolveError::PackageNotFound`] if a layout actually
    /// references it. Requiring every declaration to resolve is a separate
    /// rule (spec §10, Phase 1b/3), not a version question.
    pub fn check_dependencies(
        &self,
        dependent: &MosaicPackage,
        dependent_manifest: &Path,
    ) -> Result<(), LayoutResolveError> {
        self.check_dependencies_unbounded(dependent, dependent_manifest)
            .map_err(LayoutResolveError::bounded)
    }

    /// [`Self::check_dependencies`], before its error's names are bounded.
    fn check_dependencies_unbounded(
        &self,
        dependent: &MosaicPackage,
        dependent_manifest: &Path,
    ) -> Result<(), LayoutResolveError> {
        // Name order, so the first error is the same on every run.
        let mut dependencies: Vec<(&String, &String)> = dependent.dependencies.iter().collect();
        dependencies.sort();
        for (dependency, requirement) in dependencies {
            let found_at = match self.locate_package(dependency) {
                Ok(root) => root,
                Err(LayoutResolveError::PackageNotFound { .. }) => continue,
                Err(other) => return Err(other),
            };
            let found = self.read_manifest(dependency, &found_at)?;
            check_requirement(
                dependent,
                dependent_manifest,
                dependency,
                requirement,
                &found,
                &found_at,
            )
            .map_err(|failure| match failure {
                RequirementFailure::Mismatch(mismatch) => {
                    LayoutResolveError::VersionMismatch(mismatch)
                }
                RequirementFailure::Invalid(detail) => LayoutResolveError::ManifestParseError {
                    package: dependent.package.name.clone(),
                    path: dependent_manifest.to_path_buf(),
                    detail: bounded_detail(detail),
                },
            })?;
        }
        Ok(())
    }

    /// [`Self::check_dependencies`] for a package found on the search path,
    /// at most once per package per resolver.
    fn check_dependencies_once(
        &self,
        pkg: &str,
        pkg_root: &Path,
        manifest: &MosaicPackage,
    ) -> Result<(), LayoutResolveError> {
        if self.checked.lock().unwrap().contains(pkg) {
            return Ok(());
        }
        self.check_dependencies(manifest, &pkg_root.join("mosaic-package.toml"))?;
        self.checked.lock().unwrap().insert(pkg.to_string());
        Ok(())
    }

    /// Mutate `layout` in place, replacing every `pkg::P::C` node with the
    /// referenced component's compiled layout tree.
    pub fn resolve(&self, layout: &mut LayoutDef) -> Result<(), LayoutResolveError> {
        self.resolve_with_renames(layout).map(|_| ())
    }

    /// [`Self::resolve`], also returning the parts renamed because a
    /// component was mounted more than once. The first mount of each
    /// `(P, C)` keeps its authored names; the n-th (n ≥ 2) gets `-m<n>` on every
    /// inlined part (UI34 §5 step 4). Empty when every component is mounted
    /// once, which leaves the output exactly as before.
    pub fn resolve_with_renames(
        &self,
        layout: &mut LayoutDef,
    ) -> Result<Vec<PartRename>, LayoutResolveError> {
        // Every call site's required slots are checked before anything is
        // substituted: once substitution starts, an unbound callee slot is
        // indistinguishable from a reference to the consumer's own slot.
        let mut spent = Spent::new(self.budget);
        self.check_required_bindings(layout, &mut spent)
            .map_err(LayoutResolveError::bounded)?;

        let mut state = ResolveState {
            spent,
            visiting: Vec::new(),
            mounts: HashMap::new(),
            renames: Vec::new(),
        };
        self.resolve_node(&mut layout.root, &mut state, 1)
            .map_err(LayoutResolveError::bounded)?;
        Ok(state.renames)
    }

    /// Inline every `pkg::` reference in `node`, which sits at `depth` of
    /// the output tree, and below it. Each call is one output node, so this
    /// is where depth and node count are spent.
    ///
    /// **Stack discipline.** This is the only recursive function of the
    /// inlining walk, so its frame times `max_depth` is the walk's stack.
    /// Everything with sizeable locals (substitution, cycle reports) lives
    /// in [`Self::inline_at`], which returns before the recursion. That cut
    /// this frame from 5,480 bytes to 1,192 in an unoptimised build (#22272):
    /// before, about 90 levels filled a 1 MB stack.
    fn resolve_node(
        &self,
        node: &mut LayoutNode,
        state: &mut ResolveState,
        depth: usize,
    ) -> Result<(), LayoutResolveError> {
        let pushed = self.inline_at(node, state, depth)?;
        for child in node.children.iter_mut() {
            self.resolve_node(child, state, depth + 1)?;
        }
        let kept = state.visiting.len() - pushed;
        state.visiting.truncate(kept);
        Ok(())
    }

    /// The non-recursive part of [`Self::resolve_node`]: spend the budget for
    /// this node, then substitute while `node` is a `pkg::` reference (a
    /// component's root may itself be one). Returns how many components it
    /// pushed onto `state.visiting`; the caller pops them after the subtree.
    #[inline(never)]
    fn inline_at(
        &self,
        node: &mut LayoutNode,
        state: &mut ResolveState,
        depth: usize,
    ) -> Result<usize, LayoutResolveError> {
        state.spent.depth(depth, &state.visiting)?;
        state.spent.node(&state.visiting)?;
        let mut pushed = 0;
        while let Some((pkg, comp)) = node
            .package_ref()
            .map(|(p, c)| (p.to_string(), c.to_string()))
        {
            let visiting = &mut state.visiting;
            if visiting.iter().any(|p| p == &(pkg.clone(), comp.clone())) {
                let mut cycle = visiting.clone();
                cycle.push((pkg, comp));
                return Err(LayoutResolveError::CircularPackageReference { cycle });
            }
            visiting.push((pkg.clone(), comp.clone()));
            pushed += 1;
            // Every pass of this loop inlines one more component at this one
            // node, so the loop is where the mount chain grows without the
            // depth growing (an alias, or content forwarded as children).
            state.spent.chain(&state.visiting)?;
            state.spent.component(&pkg, &comp, &state.visiting)?;
            let resolved = self
                .resolve_component(&pkg, &comp)
                .map_err(|error| with_mount_chain(error, &state.visiting))?;
            let mount = {
                let count = state.mounts.entry((pkg.clone(), comp.clone())).or_insert(0);
                *count += 1;
                *count
            };
            let fit = Fit {
                depth,
                spent: &mut state.spent,
                chain: &state.visiting,
            };
            self.substitute(node, resolved, &pkg, &comp, mount, &mut state.renames, fit)?;
        }
        Ok(pushed)
    }

    /// Replace the `pkg::comp` call site `target` with `resolved`'s layout.
    ///
    /// **The budget is checked here, before the splice.** When `target`'s
    /// replacement is itself a call site, [`Self::inline_at`] loops at the
    /// same node, and each pass carries everything built so far into the
    /// next component as children:
    ///
    /// ```text
    /// layout C0 { C1 { Column { slot: children } } }    pass 1: C1 { Column }
    /// layout C1 { C2 { Column { slot: children } } }    pass 2: C2 { Column { Column } }
    /// …                                                 pass k: k columns, one node
    /// ```
    ///
    /// The walk counts that node once and reaches the carried children only
    /// after the loop, so without this check a chain of 60 such components
    /// carried 3,600 levels (#22272 review), deep enough that the recursive
    /// visitors below and dropping the tree overflowed the stack. `fit`
    /// refuses a pass whose result could not fit, measured on the folded
    /// layout, before the carried children are spliced into it.
    #[allow(clippy::too_many_arguments)]
    fn substitute(
        &self,
        target: &mut LayoutNode,
        resolved: Arc<ResolvedComponent>,
        pkg: &str,
        comp: &str,
        mount: usize,
        renames: &mut Vec<PartRename>,
        fit: Fit<'_>,
    ) -> Result<(), LayoutResolveError> {
        // The callee is charged before it is copied: a mount that cannot fit
        // copies nothing (UI34 §5.1.1).
        fit.spent.bytes(resolved.bytes, fit.chain)?;
        let call_props = std::mem::take(&mut target.props);
        let consumer_part = target.part_name.take();
        let call_children = std::mem::take(&mut target.children);
        let caller_named_root = consumer_part.is_some();

        let root = resolved.layout.root.clone();
        target.tag = root.tag;
        target.part_name = consumer_part.or(root.part_name);
        target.props = root.props;
        target.children = root.children;

        // Only props that name one of the callee's slots or emits become
        // bindings. Any other call-site prop names nothing in the callee, so
        // substituting it could only rewrite a name it does not own (a `For`
        // binding, say). Reporting such props is F2's `UnknownSlotBinding`.
        let declared: Vec<LayoutProp> = call_props
            .into_iter()
            .filter(|prop| resolved.bindable.contains(&prop.name))
            .collect();
        let mut bindings = resolved.default_bindings.clone();
        bindings.extend(build_binding_map(&declared));
        let one_of = one_of_literals(&resolved.interface, &declared, &mut bindings);
        // The bound values and the caller's children are the consumer's
        // names. A callee `For` that binds one of them would capture it once
        // substitution puts it in the loop body, so such a binding is renamed
        // first (§ "Hygiene" below, UI29 §3.4).
        let mut children_names = HashSet::new();
        for child in &call_children {
            names_in_tree(child, &mut children_names);
        }
        self.rename_capturing_binders(target, pkg, comp, &bindings, &children_names)?;
        // Measured here, after the caller's part name and any hygiene
        // renames, so what is charged is exactly the text binding starts
        // from; binding then refuses each copy that would pass the limit
        // before making it.
        let mut growth = fit.spent.growth();
        growth.size = tree_bytes(target);
        growth
            .fits()
            .and_then(|()| {
                rewrite_bindings(target, &bindings, &one_of, &mut HashSet::new(), &mut growth)
            })
            .map_err(|overrun| fit.spent.overran(overrun, fit.chain))?;
        fit.spent.bytes += growth.size;
        // Folding only ever shortens what was charged: an expression's text
        // is bracketed (`( … )`), and what it folds to is a `true`/`false`
        // keyword, a string without its quotes, or a number whose printed
        // form is at most one digit longer than the literal it was parsed
        // from (`99999999999999999` prints as `100000000000000000`), which
        // the four bytes of `( ` and ` )` more than cover.
        fold_constant_expressions(target);
        fold_constant_conditionals(target);

        // Whether the splice fits the tree is asked before any name is
        // written: a mount refused here has qualified nothing and recorded
        // no `PartRename`, so the records stay within `max_nodes` (#22373
        // review). The shape does not depend on names.
        let (height, nodes) =
            Shape::of(&target.children, true).with_carried(Shape::of(&call_children, false));
        fit.spent.room(fit.depth, height, nodes, fit.chain)?;

        let exports = self.package_exports(pkg)?;
        // `-m2`, not `-2`: a Mosaic identifier segment cannot start with a
        // digit, and a consumer `.msl` must be able to name the renamed part.
        let suffix = (mount >= 2).then(|| format!("-m{mount}"));
        // Qualifying local references and suffixing a repeat mount's parts
        // write more text, which is charged before either is written
        // (#22373). Each adds exactly what it writes to the tree's measure:
        // `pkg::P::` before every local reference's tag, and the suffix
        // after every renamed part name.
        let qualified = local_ref_count(target, &exports)
            .saturating_mul("pkg::".len() + pkg.len() + "::".len());
        let suffixed = suffix.as_ref().map_or(0, |suffix| {
            renamed_part_count(target, caller_named_root).saturating_mul(suffix.len())
        });
        let written = qualified.saturating_add(suffixed);
        fit.spent.bytes(written, fit.chain)?;
        fit.spent.bytes += written;
        qualify_local_refs(target, pkg, &exports);

        // A second (third, …) mount: suffix every inlined part so the tree
        // keeps unique part names. Before splicing, so the caller's own
        // children keep theirs; a root the caller named is theirs too.
        if let Some(suffix) = suffix {
            let mut rename = |node: &mut LayoutNode| {
                if let Some(name) = node.part_name.as_mut() {
                    let from = name.clone();
                    name.push_str(&suffix);
                    renames.push(PartRename {
                        package: pkg.to_string(),
                        component: comp.to_string(),
                        from,
                        to: name.clone(),
                    });
                }
            };
            if !caller_named_root {
                rename(target);
            }
            for child in &mut target.children {
                visit_nodes_mut(child, &mut rename);
            }
        }

        let child_count = call_children.len();
        let accepted = splice_default_children(target, call_children);
        if child_count > 0 && !accepted {
            return Err(LayoutResolveError::InlineChildrenNotAccepted {
                package: pkg.to_string(),
                component: comp.to_string(),
                child_count,
            });
        }

        Ok(())
    }

    /// `pkg::comp`, compiled and checked, from the cache when it has been
    /// loaded before. A failure is cached too: a broken component mounted
    /// at many call sites is compiled once, not once per call site.
    fn resolve_component(
        &self,
        pkg: &str,
        comp: &str,
    ) -> Result<Arc<ResolvedComponent>, LayoutResolveError> {
        let key = (pkg.to_string(), comp.to_string());
        if let Some(cached) = self.cache.lock().unwrap().get(&key).cloned() {
            return Ok(cached);
        }
        if let Some(failed) = self.failed.lock().unwrap().get(&key).cloned() {
            return Err(failed);
        }
        match self.load_component(pkg, comp) {
            Ok(resolved) => {
                let resolved = Arc::new(resolved);
                self.cache
                    .lock()
                    .unwrap()
                    .insert(key, Arc::clone(&resolved));
                Ok(resolved)
            }
            Err(error) => {
                self.failed.lock().unwrap().insert(key, error.clone());
                Err(error)
            }
        }
    }

    /// The `.mil` and `.mll` paths of exported component `pkg::comp`,
    /// checked to lie inside the package (no symlink escape), and the
    /// package's canonical root, which each is read against again.
    fn component_paths(&self, pkg: &str, comp: &str) -> Result<ComponentPaths, LayoutResolveError> {
        let pkg_root = self.locate_package(pkg)?;
        let manifest = self.read_manifest(pkg, &pkg_root)?;
        // Inlining from `pkg` means compiling against whatever `pkg` itself
        // inlines from, so its requirements must hold too (§7.4).
        self.check_dependencies_once(pkg, &pkg_root, &manifest)?;

        if !self.package_exports(pkg)?.contains(comp) {
            return Err(LayoutResolveError::ComponentNotExported {
                package: pkg.to_string(),
                component: comp.to_string(),
                available: listed_exports(&manifest.components.exports),
                exported: manifest.components.exports.len(),
            });
        }

        let canon_root =
            std::fs::canonicalize(&pkg_root).map_err(|e| LayoutResolveError::IoError {
                package: pkg.to_string(),
                component: comp.to_string(),
                path: pkg_root.clone(),
                detail: format!("canonicalize package root failed: {e}"),
            })?;

        let src_dir = pkg_root.join("src");
        let mil_path = src_dir.join(format!("{comp}.mil"));
        let mll_path = src_dir.join(format!("{comp}.mll"));
        verify_inside_package(pkg, comp, &mil_path, &canon_root)?;
        verify_inside_package(pkg, comp, &mll_path, &canon_root)?;
        Ok(ComponentPaths {
            mil: mil_path,
            mll: mll_path,
            root: canon_root,
        })
    }

    /// The slots `pkg::comp` declares, from its `.mil` alone, or `None` when
    /// it cannot be loaded (substitution reports why). Compiling only the
    /// interface keeps this free of recursion, so a cycle cannot loop here.
    fn interface(&self, pkg: &str, comp: &str) -> Option<Arc<Interface>> {
        self.model(pkg, comp)
            .ok()
            .map(|model| Arc::clone(&model.interface))
    }

    /// `pkg::comp`'s `.mil`, read, charged and compiled once per resolver
    /// (#22377); a failure is kept too, so it is not retried.
    fn model(&self, pkg: &str, comp: &str) -> Result<Arc<Model>, LayoutResolveError> {
        let key = (pkg.to_string(), comp.to_string());
        if let Some(cached) = self.models.lock().unwrap().get(&key) {
            return cached.clone();
        }
        let model = self.compile_model(pkg, comp);
        self.models.lock().unwrap().insert(key, model.clone());
        model
    }

    fn compile_model(&self, pkg: &str, comp: &str) -> Result<Arc<Model>, LayoutResolveError> {
        let paths = self.component_paths(pkg, comp)?;
        let mil_src = read_component_source(pkg, comp, &paths.mil, &paths.root)?;
        self.charge_read(mil_src.len(), &[(pkg.to_string(), comp.to_string())])?;
        let compiled = mosmodel_compiler::compile(&mil_src).map_err(|errs| {
            LayoutResolveError::NestedCompileError {
                package: pkg.to_string(),
                component: comp.to_string(),
                detail: bounded_detail(format!("{errs:?}")),
            }
        })?;
        let emits = compiled
            .component
            .emits
            .iter()
            .map(|emit| emit.name.clone())
            .collect();
        Ok(Arc::new(Model {
            interface: Arc::new(Interface::new(compiled.component.slots)),
            emits,
            descriptor_json: compiled.descriptor_json,
        }))
    }

    /// Charge `bytes` of a file just read against
    /// [`ResolveBudget::max_read_bytes`], before it is compiled or parsed.
    /// `chain` names the component whose file it is (empty for a
    /// manifest); the walk that asked replaces it with its own mount chain
    /// ([`with_mount_chain`]). Once the total has passed the limit, every
    /// later read is refused too.
    fn charge_read(&self, bytes: usize, chain: &[(String, String)]) -> Result<(), BudgetExceeded> {
        let before = self.read.fetch_add(bytes, Ordering::Relaxed);
        let max = self.budget.max_read_bytes;
        if before.saturating_add(bytes) > max {
            return Err(BudgetExceeded {
                limit: BudgetLimit::Reads,
                max,
                mount_chain: chain.to_vec(),
            });
        }
        Ok(())
    }

    /// The interfaces of every component `root` (the layout of `pkg::comp`)
    /// mounts, for `check_callee_scope`.
    ///
    /// Each one is a load (manifest, `.mil`, compile) that happens before
    /// the walks reach those call sites and spend the budget on them, so the
    /// distinct targets are counted first: a layout that mounts more of them
    /// than `max_components` is refused before any is loaded. The walks
    /// would refuse it anyway, since each target is a call site they count;
    /// 4,000 of them took 17 s to reach that refusal (#22272 review).
    fn nested_interfaces(
        &self,
        pkg: &str,
        comp: &str,
        root: &LayoutNode,
    ) -> Result<NestedInterfaces, LayoutResolveError> {
        let mut nested = NestedInterfaces {
            pkg: pkg.to_string(),
            exports: self.package_exports(pkg)?,
            slots: HashMap::new(),
            mounted: Vec::new(),
        };
        let mut targets = Vec::new();
        let mut distinct = HashSet::new();
        let mut collect = |node: &LayoutNode| {
            if let Some(target) = nested.target(node) {
                if distinct.insert(target.clone()) {
                    targets.push(target);
                }
            }
        };
        visit_nodes(root, &mut collect);
        let max = self.budget.max_components;
        if targets.len() > max {
            return Err(Spent::exceeded(
                BudgetLimit::Components,
                max,
                &[(pkg.to_string(), comp.to_string())],
            ));
        }
        for target in &targets {
            let (pkg, comp) = target;
            if let Some(interface) = self.interface(pkg, comp) {
                nested.slots.insert(target.clone(), interface);
            }
        }
        nested.mounted = targets;
        Ok(nested)
    }

    /// Rename every `For` binding in the callee tree `root` (package `pkg`)
    /// that would capture a consumer name: one in a value of `bindings`
    /// that lands in the loop body, or one of `children_names` when the
    /// caller's children will be spliced into a mount inside the loop.
    ///
    /// Telling a loop variable from a literal at a nested call site needs the
    /// mounted components' interfaces, so they are loaded only when there is
    /// something to rename, which is almost never.
    fn rename_capturing_binders(
        &self,
        root: &mut LayoutNode,
        pkg: &str,
        comp: &str,
        bindings: &HashMap<String, LayoutPropValue>,
        children_names: &HashSet<String>,
    ) -> Result<(), LayoutResolveError> {
        let mut brought = Brought::new(bindings, children_names);
        if !any_capture(root, &mut HashSet::new(), &mut brought) {
            return Ok(());
        }
        let nested = self.nested_interfaces(pkg, comp, root)?;
        let mut taken = HashSet::new();
        names_in_tree(root, &mut taken);
        for value in bindings.values() {
            names_in_value(value, &mut taken);
        }
        taken.extend(children_names.iter().cloned());
        let mut hygiene = Hygiene {
            brought,
            nested: &nested,
            taken,
            next: HashMap::new(),
        };
        hygiene.visit(root, &mut HashSet::new());
        Ok(())
    }

    fn load_component(
        &self,
        pkg: &str,
        comp: &str,
    ) -> Result<ResolvedComponent, LayoutResolveError> {
        let model = self.model(pkg, comp)?;
        let paths = self.component_paths(pkg, comp)?;
        let mll_src = read_component_source(pkg, comp, &paths.mll, &paths.root)?;
        self.charge_read(mll_src.len(), &[(pkg.to_string(), comp.to_string())])?;
        let slots = &model.interface.slots;
        // `moslayout_compiler::compile`, taken in its three steps so that the
        // free names of an expression can be looked for between them. The
        // validator refuses those too (#23011), but only the resolver can say
        // which package and component wrote one, once per name, so it goes
        // first. The validator still runs on everything after it.
        let nested_error =
            |errs: Vec<moslayout_compiler::CompileError>| LayoutResolveError::NestedCompileError {
                package: pkg.to_string(),
                component: comp.to_string(),
                detail: bounded_detail(format!("{errs:?}")),
            };
        let mut def = moslayout_compiler::parse_layout(&mll_src)
            .map_err(|message| {
                nested_error(vec![moslayout_compiler::CompileError {
                    kind: moslayout_compiler::ErrorKind::InternalError,
                    message,
                }])
            })
            .and_then(|ast| {
                moslayout_compiler::analyze(&ast).map_err(|error| nested_error(vec![error]))
            })?;
        let child_mount = find_child_mount(&def.root);
        let (errors, omitted) =
            check_callee_expressions(pkg, comp, &def.root, slots, child_mount.as_deref());
        if let Some(error) = combine_errors(errors, omitted) {
            return Err(error);
        }
        moslayout_compiler::validate(&def, Some(&model.descriptor_json)).map_err(nested_error)?;

        // The layout validator skips the bare NAMEs at call sites (it cannot
        // see the mounted component's `one-of` values; outside call sites it
        // rejects an unbound one as `UnboundName`), and allows a mount slot to
        // be read anywhere, so both are checked here, once per component,
        // before the layout is ever inlined.
        let nested = self.nested_interfaces(pkg, comp, &def.root)?;
        let (scope_errors, omitted) = check_callee_scope(
            pkg,
            comp,
            &mut def.root,
            slots,
            child_mount.as_deref(),
            &nested,
        );
        if let Some(error) = combine_errors(scope_errors, omitted) {
            return Err(error);
        }

        let bytes = tree_bytes(&def.root);
        let required = required_slot_names(slots, child_mount.as_deref());
        let mut mentioned = HashSet::new();
        mentioned_names(&def.root, &mut mentioned);
        let default_bindings = build_default_binding_map(slots, &mentioned);
        let bindable = slots
            .iter()
            .map(|slot| slot.name.clone())
            .chain(model.emits.iter().cloned())
            .collect();
        let resolved = ResolvedComponent {
            bytes,
            required,
            layout: def,
            default_bindings,
            interface: Arc::clone(&model.interface),
            bindable,
            mounts: nested.mounted,
        };
        Ok(resolved)
    }

    // -----------------------------------------------------------------------
    // Required bindings (UI34 §7 `SlotBindingMissing`, UI13 §1)
    // -----------------------------------------------------------------------
    //
    // UI13 §1: a slot with a default is optional; a slot without one is
    // required, and "the compiler rejects a component instantiation that
    // omits a required slot". This is that rejection.
    //
    // Why it must look at the interface and run before substitution. The
    // inliner works by text substitution: `slot: hint` inside the callee
    // becomes whatever the call site bound to `hint`. When the call site
    // bound nothing, `slot: hint` is left as it is, and after inlining it
    // sits in the *consumer's* tree, where it means the consumer's slot:
    //
    //   callee binds?   consumer has `hint`?   result before this check
    //   ─────────────   ────────────────────   ───────────────────────────
    //   yes             either                 correct
    //   no              no                     UnknownSlot, naming the consumer
    //   no              yes                    builds; consumer's value leaks in
    //   no (expr only)  no                     builds; undeclared identifier
    //                                          in the generated Swift and TS
    //
    // So the question has to be asked while the callee's names are still
    // the callee's, and about every slot the callee declares, not only the
    // slots its layout happens to read: a layout that reads `hint` only
    // inside `If ( when: hint > 0 )` would otherwise slip through, which is
    // the last row.
    //
    // The walk visits the consumer's tree and, once each, the layout of
    // every package component reachable from it, so a missing binding deep
    // inside a package is found in the same build. Every miss is collected
    // and reported together.
    //
    // The same walk asks the one other question that must be asked of
    // every call site, which package it names (Phase 1b). A layout may
    // name only its own package or a declared dependency:
    //
    //   layout being walked          declared set it is checked against
    //   ──────────────────────────   ─────────────────────────────────────
    //   the consumer's               `with_consumer`'s manifest, or none
    //   package P's component C      P's own mosaic-package.toml

    /// Check every `pkg::P::C` call site reachable from `layout`: that it
    /// binds every required slot of `C`, and that `P` is declared by the
    /// manifest governing the layout it appears in. Returns all misses (and
    /// any package that could not be loaded along the way) as one error.
    fn check_required_bindings(
        &self,
        layout: &LayoutDef,
        spent: &mut Spent,
    ) -> Result<(), LayoutResolveError> {
        let mut walk = BindingCheck {
            spent,
            chain: Vec::new(),
            fatal: None,
            errors: Vec::new(),
            omitted: 0,
            loads_reported: HashSet::new(),
            checked: HashSet::new(),
            undeclared_reported: HashSet::new(),
        };
        let scope = CallScope {
            consumer: layout.component_name.clone(),
            local_package: None,
            declared: self.consumer.clone(),
        };
        let mut path = Vec::new();
        self.check_tree(&layout.root, None, 1, &scope, &mut path, &mut walk);

        if let Some(fatal) = walk.fatal {
            return Err(fatal);
        }
        match combine_errors(walk.errors, walk.omitted) {
            None => Ok(()),
            Some(error) => Err(error),
        }
    }

    /// Visit `node` (the `position`-th child of its parent; `None` for a
    /// layout root) and its subtree, in the scope of `scope.consumer`.
    ///
    /// `depth` is where `node` lands in the output tree: a callee's root
    /// takes its call site's depth. The walk stops at the first budget
    /// failure ([`BindingCheck::fatal`]) and never recurses past
    /// `max_depth`. As in [`Self::resolve_node`], the per-node work lives
    /// in a helper ([`Self::check_call_site`]) so this recursive frame stays
    /// small (#22272).
    fn check_tree(
        &self,
        node: &LayoutNode,
        position: Option<usize>,
        depth: usize,
        scope: &CallScope,
        path: &mut Vec<String>,
        walk: &mut BindingCheck,
    ) {
        let Some(callee) = self.check_call_site(node, position, depth, scope, path, walk) else {
            return;
        };
        if let Some((pkg, comp, layout)) = callee {
            self.check_component_layout(&pkg, &comp, &layout, depth, walk);
            walk.chain.pop();
        }
        // Children written at the call site are the consumer's, so they stay
        // in this scope even though they will be spliced into the callee.
        for (index, child) in node.children.iter().enumerate() {
            self.check_tree(child, Some(index), depth + 1, scope, path, walk);
        }
        path.pop();
    }

    /// The non-recursive part of [`Self::check_tree`] for `node`.
    ///
    /// | returns              | meaning                                       |
    /// |----------------------|-----------------------------------------------|
    /// | `None`               | stop: a budget failure is recorded            |
    /// | `Some(None)`         | checked; nothing new to descend into          |
    /// | `Some(Some(callee))` | descend into `callee`'s layout, which was pushed onto `walk.chain` |
    ///
    /// Unless it returns `None`, it has pushed `node`'s segment onto `path`.
    #[inline(never)]
    fn check_call_site(
        &self,
        node: &LayoutNode,
        position: Option<usize>,
        depth: usize,
        scope: &CallScope,
        path: &mut Vec<String>,
        walk: &mut BindingCheck,
    ) -> Option<Option<(String, String, LayoutDef)>> {
        if walk.fatal.is_some() {
            return None;
        }
        if let Err(error) = walk.spent.depth(depth, &walk.chain) {
            walk.fatal = Some(error);
            return None;
        }
        path.push(call_site_segment(node, position));

        let Some((pkg, comp)) = scope.call_target(node) else {
            return Some(None);
        };
        self.check_declared(&pkg, &comp, scope, path, walk);
        // Spend before loading: the mount chain this call site extends, and
        // the component, which counts even when its load fails, so a layout
        // naming thousands of missing components cannot buy thousands of
        // package scans. `walk.chain` holds `pkg::comp` from here on, and is
        // popped again unless this returns its layout to descend into.
        walk.chain.push((pkg.clone(), comp.clone()));
        let spend = walk
            .spent
            .chain(&walk.chain)
            .and_then(|()| walk.spent.component(&pkg, &comp, &walk.chain));
        let resolved = spend.and_then(|()| {
            self.resolve_component(&pkg, &comp)
                .map_err(|error| with_mount_chain(error, &walk.chain))
        });
        let resolved = match resolved {
            Ok(resolved) => resolved,
            Err(error @ LayoutResolveError::BudgetExceeded(_)) => {
                walk.fatal = Some(error);
                walk.chain.pop();
                path.pop();
                return None;
            }
            Err(error) => {
                walk.chain.pop();
                walk.push_load(error, &pkg, &comp);
                return Some(None);
            }
        };
        // Loading `comp` loaded the interface of every component it mounts,
        // so they are counted now, not when the walk reaches them. Otherwise
        // each of `max_components` loads could load `max_components`
        // interfaces before the count caught up: a million file reads. The
        // walk visits every call site of a layout it loads, so these would
        // all be counted anyway; this only refuses before the cost.
        for (mounted_pkg, mounted_comp) in &resolved.mounts {
            if let Err(error) = walk.spent.component(mounted_pkg, mounted_comp, &walk.chain) {
                walk.fatal = Some(error);
                walk.chain.pop();
                path.pop();
                return None;
            }
        }
        self.report_missing(&resolved, node, &pkg, &comp, scope, path, walk);
        // The callee's own layout is checked once, however many times it is
        // mounted: its call sites, and so its misses, are the same every
        // time. The set also ends the walk on a cycle, which substitution
        // then reports.
        if !walk.checked.insert((pkg.clone(), comp.clone())) {
            walk.chain.pop();
            return Some(None);
        }
        Some(Some((pkg, comp, resolved.layout.clone())))
    }

    /// Report the required slots of `resolved` (`pkg::comp`) that the call
    /// site `node`, at `path`, leaves unbound.
    ///
    /// How many are missing is a count: the props that name a required slot,
    /// looked up in `resolved.required`, against how many there are. Errors
    /// are built only while the report has room, at most that many, taking
    /// the missing slots in declaration order; the rest are only counted
    /// (#22372). The report is the one building every error and keeping the
    /// first [`MAX_REPORTED_ERRORS`] would give.
    #[allow(clippy::too_many_arguments)]
    fn report_missing(
        &self,
        resolved: &ResolvedComponent,
        node: &LayoutNode,
        pkg: &str,
        comp: &str,
        scope: &CallScope,
        path: &[String],
        walk: &mut BindingCheck,
    ) {
        let bound: HashSet<&str> = node
            .props
            .iter()
            .map(|prop| prop.name.as_str())
            .filter(|name| resolved.required.contains(*name))
            .collect();
        let missing = resolved.required.len() - bound.len();
        let room = walk.room().min(missing);
        if room > 0 {
            let call_site = call_site(path);
            let unbound = resolved
                .interface
                .slots
                .iter()
                .filter(|slot| {
                    resolved.required.contains(&slot.name) && !bound.contains(slot.name.as_str())
                })
                .take(room);
            for slot in unbound {
                walk.push(LayoutResolveError::SlotBindingMissing {
                    consumer: scope.consumer.clone(),
                    package: pkg.to_string(),
                    component: comp.to_string(),
                    slot: slot.name.clone(),
                    call_site: call_site.clone(),
                    defaultable: is_defaultable(&slot.r#type),
                });
            }
        }
        walk.omitted = walk.omitted.saturating_add(missing - room);
    }

    /// Report the call site at `path`, which mounts `pkg::comp`, if the
    /// manifest governing `scope` does not declare `pkg`. Once per manifest
    /// and package: after the first call site, more add nothing to the fix.
    ///
    /// The binding check still runs on an undeclared call site, so one
    /// build reports everything wrong with it.
    fn check_declared(
        &self,
        pkg: &str,
        comp: &str,
        scope: &CallScope,
        path: &[String],
        walk: &mut BindingCheck,
    ) {
        let Some(declared) = &scope.declared else {
            return;
        };
        if declared.allows(pkg)
            || !walk
                .undeclared_reported
                .insert((declared.manifest_path.clone(), pkg.to_string()))
        {
            return;
        }
        if walk.room() == 0 {
            walk.omitted = walk.omitted.saturating_add(1);
            return;
        }
        // The version to suggest, when the package is there to read. A
        // package that is not is also reported as `PackageNotFound`, by
        // the load that follows.
        let found_version = self
            .locate_package(pkg)
            .and_then(|root| self.read_manifest(pkg, &root))
            .ok()
            .map(|manifest| manifest.package.version.clone());
        walk.push(LayoutResolveError::UndeclaredPackageReference(Box::new(
            UndeclaredPackageReference {
                consumer: scope.consumer.clone(),
                package: pkg.to_string(),
                component: comp.to_string(),
                call_site: call_site(path),
                manifest_path: declared.manifest_path.clone(),
                found_version,
            },
        )));
    }

    /// Check the call sites inside package component `pkg::comp`'s own
    /// layout. Inside a package an unqualified tag naming one of the
    /// package's exports is a call site too: the inliner qualifies it
    /// (`qualify_local_refs`) only after substitution. Every call site is
    /// checked against `pkg`'s own `[dependencies]`.
    ///
    /// Part of the recursion (`check_tree` → here → `check_tree`), so the
    /// manifest work is in [`Self::component_scope`] to keep this frame small.
    fn check_component_layout(
        &self,
        pkg: &str,
        comp: &str,
        layout: &LayoutDef,
        depth: usize,
        walk: &mut BindingCheck,
    ) {
        let Some(scope) = self.component_scope(pkg, comp, walk) else {
            return;
        };
        let mut path = Vec::new();
        self.check_tree(&layout.root, None, depth, &scope, &mut path, walk);
    }

    /// The scope `pkg::comp`'s layout is checked in: its package's exports
    /// and `[dependencies]`. `None`, with the load failure recorded, when the
    /// package's manifest cannot be read.
    #[inline(never)]
    fn component_scope(&self, pkg: &str, comp: &str, walk: &mut BindingCheck) -> Option<CallScope> {
        let (manifest, pkg_root, exports) = match self.locate_package(pkg).and_then(|root| {
            Ok((
                self.read_manifest(pkg, &root)?,
                root,
                self.package_exports(pkg)?,
            ))
        }) {
            Ok(found) => found,
            Err(error) => {
                walk.push_load(error, pkg, comp);
                return None;
            }
        };
        let declared =
            DeclaredDependencies::from_manifest(&manifest, &pkg_root.join("mosaic-package.toml"));
        Some(CallScope {
            consumer: format!("pkg::{pkg}::{comp}"),
            local_package: Some((pkg.to_string(), exports)),
            declared: Some(declared),
        })
    }

    /// `pkg`'s exports, shared: built from its manifest the first time and
    /// handed out by reference after that.
    fn package_exports(&self, pkg: &str) -> Result<Exports, LayoutResolveError> {
        if let Some(exports) = self.exports.lock().unwrap().get(pkg) {
            return Ok(Arc::clone(exports));
        }
        let pkg_root = self.locate_package(pkg)?;
        let manifest = self.read_manifest(pkg, &pkg_root)?;
        let exports: Exports = Arc::new(manifest.components.exports.iter().cloned().collect());
        self.exports
            .lock()
            .unwrap()
            .insert(pkg.to_string(), Arc::clone(&exports));
        Ok(exports)
    }

    /// Where package `pkg` is: a lookup in the search index, which is built
    /// on the first call. A miss costs a lookup too, so a manifest declaring
    /// 15,000 missing dependencies no longer rescans the path 15,000 times
    /// (#22355).
    fn locate_package(&self, pkg: &str) -> Result<PathBuf, LayoutResolveError> {
        let index = self.index.get_or_init(|| self.scan_search_path());
        if let Some(found) = index.by_name.get(pkg) {
            return Ok(found.clone());
        }
        if let Some(exceeded) = &index.over_budget {
            return Err(exceeded.clone().into());
        }
        // A manifest refused unread (too large, not a file) might have been
        // the one wanted; if nothing else matches, say so, not "not found".
        match &index.refused {
            Some((path, detail)) => Err(LayoutResolveError::IoError {
                package: pkg.to_string(),
                component: String::new(),
                path: path.clone(),
                detail: bounded_detail(format!(
                    "{detail}; no other package on the search path is `{pkg}`"
                )),
            }),
            None => Err(LayoutResolveError::PackageNotFound {
                package: pkg.to_string(),
            }),
        }
    }

    /// Read every manifest on the search path, once, into a [`SearchIndex`].
    ///
    /// Each search root is listed and each entry holding a
    /// `mosaic-package.toml` is parsed (through the manifest cache). The
    /// first directory to declare a name, in search-path order, owns it, as
    /// the per-lookup scan did. Entries whose manifest fails to parse
    /// declare no name; the first refused unread is kept for the error.
    fn scan_search_path(&self) -> SearchIndex {
        let mut index = SearchIndex::default();
        'roots: for search_root in &self.search_paths {
            let Ok(entries) = std::fs::read_dir(search_root) else {
                continue;
            };
            for entry in entries.flatten() {
                let candidate = entry.path();
                let manifest_path = candidate.join("mosaic-package.toml");
                // `symlink_metadata`, not `exists`: a manifest that is a
                // link to nothing is read, and refused, rather than skipped.
                if std::fs::symlink_metadata(&manifest_path).is_err() {
                    continue;
                }
                match self.manifest_at(&manifest_path, &candidate) {
                    Ok(manifest) => {
                        index
                            .by_name
                            .entry(manifest.package.name.clone())
                            .or_insert(candidate);
                    }
                    Err(ManifestFailure::Refused(detail)) if index.refused.is_none() => {
                        index.refused = Some((manifest_path, detail));
                    }
                    Err(ManifestFailure::Budget(exceeded)) => {
                        index.over_budget = Some(exceeded);
                        break 'roots;
                    }
                    Err(_) => {}
                }
            }
        }
        index
    }

    /// The manifest at `pkg_root`, which `pkg` was found in.
    fn read_manifest(
        &self,
        pkg: &str,
        pkg_root: &Path,
    ) -> Result<Arc<MosaicPackage>, LayoutResolveError> {
        let manifest_path = pkg_root.join("mosaic-package.toml");
        self.manifest_at(&manifest_path, pkg_root)
            .map_err(|failure| match failure {
                ManifestFailure::Budget(exceeded) => exceeded.into(),
                ManifestFailure::Io(detail) | ManifestFailure::Refused(detail) => {
                    LayoutResolveError::IoError {
                        package: pkg.to_string(),
                        component: String::new(),
                        path: manifest_path,
                        detail,
                    }
                }
                ManifestFailure::Parse(detail) => LayoutResolveError::ManifestParseError {
                    package: pkg.to_string(),
                    path: manifest_path,
                    detail,
                },
            })
    }

    /// The manifest at `manifest_path`, the one in `pkg_root`, read and
    /// parsed at most once per resolver. Before this cache every mount
    /// re-read its package's manifest (for the package's exports): a
    /// manifest with a 1 MB description made one resolution take over
    /// 120 s (#22272 review). It is read only if it resolves inside
    /// `pkg_root` (#22496).
    fn manifest_at(
        &self,
        manifest_path: &Path,
        pkg_root: &Path,
    ) -> Result<Arc<MosaicPackage>, ManifestFailure> {
        if let Some(known) = self.manifests.lock().unwrap().get(manifest_path) {
            return known.clone();
        }
        let read = std::fs::canonicalize(pkg_root)
            .map_err(Unread::Io)
            .and_then(|root| read_contained(manifest_path, MAX_MANIFEST_BYTES, &root));
        let parsed = match read {
            Ok(src) => match self.charge_read(src.len(), &[]) {
                Err(exceeded) => Err(ManifestFailure::Budget(exceeded)),
                Ok(()) => mosaic_package_manifest::parse(&src)
                    .map(Arc::new)
                    .map_err(|e| ManifestFailure::Parse(bounded_detail(format!("{e:?}")))),
            },
            Err(Unread::Refused(detail)) => Err(ManifestFailure::Refused(bounded_detail(detail))),
            Err(Unread::Escaped) => Err(ManifestFailure::Refused(bounded_detail(
                escaped_manifest(manifest_path),
            ))),
            Err(Unread::Io(e)) => Err(ManifestFailure::Io(e.to_string())),
        };
        self.manifests
            .lock()
            .unwrap()
            .insert(manifest_path.to_path_buf(), parsed.clone());
        parsed
    }
}

/// Why a manifest could not be used, independent of which package was
/// being looked for (the cache serves every lookup).
#[derive(Debug, Clone)]
enum ManifestFailure {
    /// Reading it took the resolver past `max_read_bytes` (#22377).
    Budget(BudgetExceeded),
    Io(String),
    /// Not a regular file, or over [`MAX_MANIFEST_BYTES`].
    Refused(String),
    Parse(String),
}

/// The largest `mosaic-package.toml` read: 256 KiB. The largest in the
/// repository is 2.6 KB (measured 2026-12-21).
pub const MAX_MANIFEST_BYTES: u64 = 256 * 1024;

/// The largest component source (`.mil`, `.mll`) read: 1 MiB. The largest
/// in the repository is 40 KB (measured 2026-12-21).
pub const MAX_SOURCE_BYTES: u64 = 1024 * 1024;

/// Why [`read_bounded`] or [`read_contained`] read nothing.
enum Unread {
    /// Not a regular file, more than the limit, or changed while it was
    /// opened: the detail says which.
    Refused(String),
    /// It resolves outside the package it belongs to, or to nothing. The
    /// two are one case on purpose: where it resolves, and whether that
    /// exists, are the package author's questions about this machine.
    Escaped,
    Io(std::io::Error),
}

/// The text of `path`, read only if the file it resolves to lies inside
/// `root`, the package's directory, already canonical (#22496).
///
/// A package is a directory someone else wrote, and any file in it can be
/// a symbolic link to anywhere on the machine. Following one out of the
/// package would read, and a parse error would then quote, a file the
/// package's author chose: `~/.ssh/id_ed25519`, a token in `/etc`.
///
/// ```text
///   root/                          (canonical)
///   ├── mosaic-package.toml ─────▶ root/real.toml          read
///   └── src/
///       ├── C.mil ───────────────▶ /home/me/secret.txt     Escaped, unread
///       └── C.mll ───────────────▶ (nothing)               Escaped, unread
/// ```
///
/// The file is then read through its canonical path, which has no links
/// left in it, by [`read_bounded`], which refuses to follow a link there.
fn read_contained(path: &Path, max: u64, root: &Path) -> Result<String, Unread> {
    let canonical = resolve_inside(path, root)?;
    read_bounded(&canonical, max)
}

/// `path` with every link resolved, if that lies inside `root`.
///
/// A path that is simply absent is an [`Unread::Io`] `NotFound`, so a
/// caller can report it as missing. A path that goes through a link which
/// leads out of `root`, or to nothing, or that cannot be resolved at all,
/// is [`Unread::Escaped`], whichever it is: telling them apart would let
/// a package probe which paths exist outside it (CWE-203).
///
/// One probe is left (#22496 review, LOW): `canonicalize` resolves `..`
/// on the real filesystem, so a link to `/probe/dir/../../<this package's
/// root>/real.toml` resolves inside, and is read, only if `/probe/dir`
/// exists. That tells a package whether a directory exists, not what any
/// file holds. Closing it needs resolution that walks the path one name
/// at a time from the root and never looks outside it, which is the same
/// work as the injected filesystem interface (#22496 follow-up).
fn resolve_inside(path: &Path, root: &Path) -> Result<PathBuf, Unread> {
    match std::fs::canonicalize(path) {
        Ok(canonical) if canonical.starts_with(root) => Ok(canonical),
        Ok(_) => Err(Unread::Escaped),
        Err(e) => {
            // The nearest part of the path that exists says why. A plain
            // directory: the file is absent, or the error is the
            // package's own (a directory it cannot read). A link: the
            // path goes through it, and it leads out of the package or to
            // nothing, unless it resolves inside, where the file is absent.
            for ancestor in path.ancestors() {
                let Ok(metadata) = std::fs::symlink_metadata(ancestor) else {
                    continue;
                };
                if !metadata.file_type().is_symlink() {
                    break;
                }
                return match std::fs::canonicalize(ancestor) {
                    Ok(target) if target.starts_with(root) => Err(Unread::Io(e)),
                    _ => Err(Unread::Escaped),
                };
            }
            Err(Unread::Io(e))
        }
    }
}

/// `metadata`, of `path`, is a regular file of at most `max` bytes.
fn check_regular(path: &Path, metadata: &std::fs::Metadata, max: u64) -> Result<(), Unread> {
    if !metadata.is_file() {
        return Err(Unread::Refused(format!(
            "{} is not a regular file",
            path.display()
        )));
    }
    if metadata.len() > max {
        return Err(Unread::Refused(format!(
            "{} is larger than the {max}-byte limit for this kind of file",
            path.display()
        )));
    }
    Ok(())
}

/// Whether two metadata records describe the same file. On Unix that is
/// the same device and inode. Elsewhere std offers no stable identity, so
/// this answers yes and only the type and size of the opened file are
/// checked (a recorded gap: #22496).
#[cfg(unix)]
fn same_file(a: &std::fs::Metadata, b: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    a.dev() == b.dev() && a.ino() == b.ino()
}

#[cfg(not(unix))]
fn same_file(_: &std::fs::Metadata, _: &std::fs::Metadata) -> bool {
    true
}

/// The `open(2)` flag values this crate passes, for one platform.
///
/// std does not name these flags, and this repository takes no dependency
/// for three integers, so they are written out here. A wrong number does
/// not fail: it silently sets some *other* flag. So a value appears only
/// for a platform whose definition was read for it, and every other target
/// gets no flags at all ([`OPEN_FLAGS`] is `None` there).
///
/// There is no `O_CLOEXEC` here because std sets it on every file it opens
/// on Unix (`library/std/src/sys/fs/unix.rs`, `File::open_c`:
/// `O_CLOEXEC | access mode | creation mode | custom flags`); a unit test
/// checks that on Linux and Android.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct OpenFlags {
    nofollow: i32,
    nonblock: i32,
    noctty: i32,
}

// ## Where each number was read
//
// Linux's and XNU's headers are the authority. The copy of them that can be
// read on a build machine with no network is the `libc` crate's source (not
// a dependency of this crate), version 0.2.192. Paths below are under its
// `src/unix/`; numbers after a colon are line numbers, in the order
// `O_NOFOLLOW`, `O_NONBLOCK`, `O_NOCTTY`.
//
// | target              | values                    | where read |
// |---------------------|---------------------------|------------|
// | linux x86_64        | 0x20000, 2048, 256        | `linux_like/linux/gnu/b64/x86_64/mod.rs`:448, 294, 293 |
// | linux x86           | 0x20000, 2048, 256        | `linux_like/linux/gnu/b32/x86/mod.rs`:265, 271, 270 |
// | linux riscv64       | 131072, 2048, 256         | `linux_like/linux/gnu/b64/riscv64/mod.rs`:385, 250, 249 |
// | linux s390x         | 0x20000, 2048, 256        | `linux_like/linux/gnu/b64/s390x.rs`:272, 261, 265 |
// | linux loongarch64   | 0o400000, 0o4000, 0o400   | `linux_like/linux/gnu/b64/loongarch64/mod.rs`:521, 531, 530 |
// | linux aarch64       | 0x8000, 2048, 256         | `linux_like/linux/gnu/b64/aarch64/mod.rs`:359, 206, 205 |
// | linux arm           | 0x8000, 2048, 256         | `linux_like/linux/gnu/b32/arm/mod.rs`:220, 226, 225 |
// | linux powerpc       | 0x8000, 2048, 256         | `linux_like/linux/gnu/b32/powerpc.rs`:192, 198, 197 |
// | linux powerpc64     | 0x8000, 2048, 256         | `linux_like/linux/gnu/b64/powerpc64/mod.rs`:402, 241, 240 |
// | android x86_64      | 0x20000                   | `linux_like/android/b64/x86_64/mod.rs`:187 |
// | android x86         | 0x20000                   | `linux_like/android/b32/x86/mod.rs`:78 |
// | android riscv64     | 0o400000                  | `linux_like/android/b64/riscv64/mod.rs`:65 |
// | android aarch64     | 0x8000                    | `linux_like/android/b64/aarch64/mod.rs`:98 |
// | android arm         | 0x8000                    | `linux_like/android/b32/arm.rs`:77 |
// | android, all arches | nonblock 2048, noctty 256 | `linux_like/android/mod.rs`:1226, 1225 |
// | macos, ios, tvos,   | nofollow 0x100,           | `bsd/mod.rs`:286, 285 (Apple includes |
// | watchos, visionos   | nonblock 0x4,             | it, :957), and |
// |                     | noctty 0x00020000         | `bsd/apple/mod.rs`:2328 |
//
// The musl definitions, which a Linux target built against musl follows,
// agree for every architecture above (`linux_like/linux/musl/`). The Apple
// lines carry no architecture condition.
//
// Not listed, so given no flags: the BSDs, illumos and the other non-Apple
// Unixes, and Linux on any architecture not named (riscv32, mips and sparc
// among them; mips and sparc use quite different numbers).

// Only three distinct sets of numbers exist among the platforms listed.
// Each is written once, here; the table below says who uses which. A build
// for one target uses at most one of them, hence each `allow(dead_code)`.

/// The kernel's generic numbers (`include/uapi/asm-generic/fcntl.h`), used
/// by the architectures that do not override them.
#[allow(dead_code)]
const LINUX_GENERIC: OpenFlags = OpenFlags {
    nofollow: 0o400000, // 0x20000
    nonblock: 0o4000,   // 0x800
    noctty: 0o400,      // 0x100
};

/// arm, aarch64 and powerpc override `O_NOFOLLOW` (and only it, of these
/// three) in `arch/*/include/uapi/asm/fcntl.h`. On them the generic value
/// `0o400000` is `O_LARGEFILE`, so using it there would not refuse a link.
#[allow(dead_code)]
const LINUX_ARM_STYLE: OpenFlags = OpenFlags {
    nofollow: 0o100000, // 0x8000
    nonblock: 0o4000,
    noctty: 0o400,
};

/// XNU `bsd/sys/fcntl.h`: one header for every Apple system and
/// architecture.
#[allow(dead_code)]
const APPLE: OpenFlags = OpenFlags {
    nofollow: 0x100,
    nonblock: 0x4,
    noctty: 0x2_0000,
};

/// Declare which targets use which flags, **once**. From the same rows
/// this makes both
///
/// - `OPEN_FLAGS`, the constant for the target being compiled, one `cfg`
///   arm per row plus a `None` arm for everything no row names; and
/// - (in tests) `OPEN_FLAG_ROWS`, the rows as data, so a test on any host
///   can read every platform's numbers, not just its own.
///
/// A row is `target_os, [target_arch, ...] => flags`. The strings are the
/// ones `rustc --print cfg --target <triple>` shows.
macro_rules! open_flag_table {
    ($($os:literal, [$($arch:literal),+] => $flags:ident;)+) => {
        #[cfg(test)]
        const OPEN_FLAG_ROWS: &[(&str, &[&str], OpenFlags)] =
            &[$(($os, &[$($arch),+], $flags)),+];

        $(
            #[cfg(all(target_os = $os, any($(target_arch = $arch),+)))]
            const OPEN_FLAGS: Option<OpenFlags> = Some($flags);
        )+

        /// Every target no row names, Unix or not: no flag values are
        /// known here.
        #[cfg(not(any($(all(target_os = $os, any($(target_arch = $arch),+))),+)))]
        const OPEN_FLAGS: Option<OpenFlags> = None;
    };
}

open_flag_table! {
    "linux", ["x86_64", "x86", "riscv64", "s390x", "loongarch64"] => LINUX_GENERIC;
    "linux", ["aarch64", "arm", "powerpc", "powerpc64"] => LINUX_ARM_STYLE;
    "android", ["x86_64", "x86", "riscv64"] => LINUX_GENERIC;
    "android", ["aarch64", "arm"] => LINUX_ARM_STYLE;
    "macos", ["x86_64", "aarch64"] => APPLE;
    "ios", ["x86_64", "x86", "aarch64", "arm"] => APPLE;
    "tvos", ["x86_64", "aarch64"] => APPLE;
    "watchos", ["x86_64", "x86", "aarch64", "arm"] => APPLE;
    "visionos", ["aarch64"] => APPLE;
}

/// Open `path` for reading without following a link at its last
/// component and without blocking (#22496 review).
///
/// On the targets given flags by the table above ([`OPEN_FLAGS`]):
///
/// | flag         | stops                                                    |
/// |--------------|----------------------------------------------------------|
/// | `O_NOFOLLOW` | the file swapped for a link after it was checked: the    |
/// |              | open fails (`ELOOP`) instead of reading the link's target |
/// | `O_NONBLOCK` | the file swapped for a FIFO: the open returns at once,   |
/// |              | and the handle's check refuses it, instead of waiting    |
/// |              | for ever for a writer. A regular file ignores the flag.  |
/// | `O_NOCTTY`   | a terminal swapped in becoming the process's terminal    |
///
/// Elsewhere the file is opened plainly, read-only. What that loses:
///
/// - **a FIFO swapped in between the check and the open blocks the open
///   for ever** (a denial of service: the handle is checked only after the
///   open returns);
/// - a terminal swapped in may become the controlling terminal;
/// - a link swapped in is followed by the open. On Unix the handle's
///   device and inode check ([`read_opened`]) still refuses it before a
///   byte is read; off Unix std has no file identity, so only the type and
///   size of what was opened are checked.
///
/// Anything that is not a regular file is still refused after the open.
fn open_unfollowed(path: &Path) -> std::io::Result<std::fs::File> {
    open_with(path, OPEN_FLAGS)
}

/// Open `path` read-only with `flags`, or plainly when the platform has
/// none. Taking them as an argument lets the plain open be tested on a
/// platform that has flags.
fn open_with(path: &Path, flags: Option<OpenFlags>) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    if let Some(flags) = flags {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(flags.nofollow | flags.nonblock | flags.noctty);
    }
    // Only Unix takes open flags through std.
    #[cfg(not(unix))]
    let _ = flags.map(|f| (f.nofollow, f.nonblock, f.noctty));
    options.open(path)
}

/// The UTF-8 text of `path`, if it is a regular file of at most `max`
/// bytes and not a link. At most `max + 1` bytes are ever read, so a huge
/// or endless file costs no more than a legal one.
///
/// The file is checked twice: by path (`lstat`, so a link is seen as a
/// link) before it is opened, and as the open handle after. The second
/// check is the one that counts (CWE-367): on Unix the handle must be the
/// very file the first check saw, and the open itself refuses a link and
/// does not wait on a FIFO ([`open_unfollowed`]). So a file swapped, at
/// any moment, for a link, a FIFO, a device, a bigger file or another file
/// is refused. What is left is a *directory* above it swapped for a link
/// (documented in the README).
fn read_bounded(path: &Path, max: u64) -> Result<String, Unread> {
    let before = std::fs::symlink_metadata(path).map_err(Unread::Io)?;
    check_regular(path, &before, max)?;
    let file = open_unfollowed(path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            Unread::Io(e)
        } else {
            // `ELOOP` from `O_NOFOLLOW`, or a file that turned into
            // something that cannot be opened: it changed after its check.
            Unread::Refused(format!(
                "{} changed while it was being opened",
                path.display()
            ))
        }
    })?;
    read_opened(path, &before, file, max)
}

/// The text of `file`, opened from `path` after `before` was taken of it,
/// if it is still a regular file of at most `max` bytes and, on Unix, the
/// same file. Split from [`read_bounded`] so a test can hand it a file
/// that changed: a real race cannot be made to happen on demand.
fn read_opened(
    path: &Path,
    before: &std::fs::Metadata,
    file: std::fs::File,
    max: u64,
) -> Result<String, Unread> {
    use std::io::Read;
    let opened = file.metadata().map_err(Unread::Io)?;
    check_regular(path, &opened, max)?;
    if !same_file(before, &opened) {
        return Err(Unread::Refused(format!(
            "{} changed while it was being opened",
            path.display()
        )));
    }
    let mut bytes = Vec::new();
    file.take(max + 1)
        .read_to_end(&mut bytes)
        .map_err(Unread::Io)?;
    if bytes.len() as u64 > max {
        return Err(Unread::Refused(format!(
            "{} is larger than the {max}-byte limit for this kind of file",
            path.display()
        )));
    }
    String::from_utf8(bytes)
        .map_err(|e| Unread::Io(std::io::Error::new(std::io::ErrorKind::InvalidData, e)))
}

/// What a manifest that resolves outside its package, or to nothing, is
/// reported as. The place it points to is not named, and the two cases
/// read the same, so a package cannot use the error to learn what exists
/// on the machine resolving it (#22496 review).
fn escaped_manifest(path: &Path) -> String {
    format!(
        "{} resolves outside its package, or to nothing",
        path.display()
    )
}

/// `error` with its mount chain replaced by `chain`, when it is a budget
/// failure. A component's load can fail its budget (too many distinct
/// mounts) but knows only itself; the walk that asked knows how it got
/// there. The failure is cached per component, so the chain is the asking
/// walk's to fill in, each time.
fn with_mount_chain(error: LayoutResolveError, chain: &[(String, String)]) -> LayoutResolveError {
    match error {
        LayoutResolveError::BudgetExceeded(mut exceeded) => {
            exceeded.mount_chain = chain.to_vec();
            LayoutResolveError::BudgetExceeded(exceeded)
        }
        other => other,
    }
}

/// Replace the single validated UI29-2 child mount in `node` with the
/// caller-authored subtrees. The moslayout compiler guarantees that a
/// component layout contains at most one mount, so the first match is the only
/// match. Inserted caller nodes are deliberately not traversed here: their
/// bindings belong to the consuming component and must not be rewritten in the
/// dependency's slot scope.
/// Apply `f` to `node` and every node beneath it, depth-first.
fn visit_nodes(node: &LayoutNode, f: &mut impl FnMut(&LayoutNode)) {
    f(node);
    for child in &node.children {
        visit_nodes(child, f);
    }
}

/// Apply `f` to `node` and every node beneath it, depth-first.
fn visit_nodes_mut(node: &mut LayoutNode, f: &mut impl FnMut(&mut LayoutNode)) {
    f(node);
    for child in &mut node.children {
        visit_nodes_mut(child, f);
    }
}

/// The size of a forest: the children of one node.
///
/// `height` counts levels below that node (a leaf child is 1); `mount` is
/// the level of the child mount [`splice_default_children`] would replace,
/// the first in pre-order, which is then counted in neither `height` nor
/// `nodes`, because the splice removes it.
///
/// ```text
/// Column              forest of Column's children, skipping the mount:
///   Text                height 2, nodes 3, mount Some(2)
///   Box
///     Text
///     slot: children   ← level 2
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Shape {
    height: usize,
    nodes: usize,
    mount: Option<usize>,
}

impl Shape {
    /// Measure `children`, iteratively: a forest handed here may be deeper
    /// than the stack allows a recursive walk to go. With `skip_mount`, the
    /// first child mount is located and left out (a callee's own layout);
    /// without, every node counts (the children a call site passes).
    fn of(children: &[LayoutNode], skip_mount: bool) -> Self {
        let mut shape = Shape {
            height: 0,
            nodes: 0,
            mount: None,
        };
        // Reversed, so the stack pops in pre-order, the order the splice
        // searches in.
        let mut stack: Vec<(&LayoutNode, usize)> = children.iter().rev().map(|c| (c, 1)).collect();
        while let Some((node, level)) = stack.pop() {
            if skip_mount && shape.mount.is_none() && node.is_child_slot_mount() {
                shape.mount = Some(level);
                continue;
            }
            shape.nodes += 1;
            shape.height = shape.height.max(level);
            stack.extend(node.children.iter().rev().map(|c| (c, level + 1)));
        }
        shape
    }

    /// The forest a substitution leaves below its node: the callee's own
    /// children (`self`, measured with `skip_mount`) with the call site's
    /// `carried` children spliced in at the mount.
    ///
    /// ```text
    /// height = max(callee height, mount level − 1 + carried height)
    /// nodes  = callee nodes + carried nodes
    /// ```
    ///
    /// Without a mount the carried children go nowhere (the substitution
    /// then fails with `InlineChildrenNotAccepted`), so the callee's own
    /// forest is all that is certain.
    fn with_carried(self, carried: Shape) -> (usize, usize) {
        match self.mount {
            Some(level) if carried.nodes > 0 => (
                self.height.max(level - 1 + carried.height),
                self.nodes + carried.nodes,
            ),
            _ => (self.height, self.nodes),
        }
    }
}

fn splice_default_children(node: &mut LayoutNode, authored: Vec<LayoutNode>) -> bool {
    let mut authored = Some(authored);
    splice_default_children_inner(node, &mut authored)
}

fn splice_default_children_inner(
    node: &mut LayoutNode,
    authored: &mut Option<Vec<LayoutNode>>,
) -> bool {
    let mut index = 0;
    while index < node.children.len() {
        if node.children[index].is_child_slot_mount() {
            let replacements = authored.take().unwrap_or_default();
            node.children.splice(index..=index, replacements);
            return true;
        }
        if splice_default_children_inner(&mut node.children[index], authored) {
            return true;
        }
        index += 1;
    }
    false
}

/// Where a component's sources are, and the package they must stay in.
struct ComponentPaths {
    mil: PathBuf,
    mll: PathBuf,
    /// The package's directory, canonical.
    root: PathBuf,
}

/// A component's `.mil` or `.mll`, at most [`MAX_SOURCE_BYTES`] of it, read
/// only from inside `root`, its package (#22496). [`component_paths`]
/// checked both files before either was read; this checks again at the
/// read, since a file can be replaced between the two.
///
/// [`component_paths`]: LayoutPackageResolver::component_paths
fn read_component_source(
    pkg: &str,
    comp: &str,
    path: &Path,
    root: &Path,
) -> Result<String, LayoutResolveError> {
    read_contained(path, MAX_SOURCE_BYTES, root)
        .map_err(|unread| source_refusal(pkg, comp, path, unread))
}

/// The error for a component source that was not read: missing, outside
/// its package, or refused.
fn source_refusal(pkg: &str, comp: &str, path: &Path, unread: Unread) -> LayoutResolveError {
    let detail = match unread {
        Unread::Io(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return LayoutResolveError::ComponentSourceMissing {
                package: pkg.to_string(),
                component: comp.to_string(),
                file: path.to_path_buf(),
            };
        }
        Unread::Escaped => {
            return LayoutResolveError::SymlinkEscape {
                package: pkg.to_string(),
                component: comp.to_string(),
                attempted: path.to_path_buf(),
            };
        }
        Unread::Io(e) => e.to_string(),
        Unread::Refused(detail) => bounded_detail(detail),
    };
    LayoutResolveError::IoError {
        package: pkg.to_string(),
        component: comp.to_string(),
        path: path.to_path_buf(),
        detail,
    }
}

fn build_binding_map(call_props: &[LayoutProp]) -> HashMap<String, LayoutPropValue> {
    let mut bindings = HashMap::with_capacity(call_props.len() * 2);
    for prop in call_props {
        bindings.insert(prop.name.clone(), prop.value.clone());
        let camel = to_camel_case_first_lower(&prop.name);
        if camel != prop.name {
            bindings.insert(camel, prop.value.clone());
        }
    }
    bindings
}

/// The defaults of `slots`, by kebab and camelCase name, keeping only the
/// spellings in `mentioned`: the names the component's layout contains.
/// Binding looks up nothing else, so the result binds exactly what the
/// whole map did (#22374).
fn build_default_binding_map(
    slots: &[mosmodel_compiler::SlotDecl],
    mentioned: &HashSet<String>,
) -> HashMap<String, LayoutPropValue> {
    let mut bindings = HashMap::new();
    for slot in slots {
        let Some(default) = &slot.default else {
            continue;
        };
        let value = match default {
            SlotDefault::Text(value) => LayoutPropValue::String(value.clone()),
            SlotDefault::Number(value) => LayoutPropValue::Number(*value),
            SlotDefault::Bool(value) => LayoutPropValue::Keyword(value.to_string()),
        };
        let camel = to_camel_case_first_lower(&slot.name);
        if mentioned.contains(&slot.name) {
            bindings.insert(slot.name.clone(), value.clone());
        }
        if camel != slot.name && mentioned.contains(&camel) {
            bindings.insert(camel, value);
        }
    }
    bindings
}

/// Every name `node`'s subtree contains, spelled as written: the names of
/// keyword, `slot:` and `emit:` props, and every name in an expression,
/// whatever its role. Generous on purpose: it decides which defaults are
/// kept, and keeping one too many costs only its copy.
fn mentioned_names(node: &LayoutNode, out: &mut HashSet<String>) {
    for prop in &node.props {
        match &prop.value {
            LayoutPropValue::Keyword(name)
            | LayoutPropValue::SlotRef(name)
            | LayoutPropValue::EmitRef(name) => {
                out.insert(name.clone());
            }
            LayoutPropValue::Expr(text) => {
                for piece in expression_pieces(text) {
                    if let ExprPiece::Name(name, _) = piece {
                        out.insert(name.to_string());
                    }
                }
            }
            LayoutPropValue::String(_) | LayoutPropValue::Number(_) => {}
        }
    }
    for child in &node.children {
        mentioned_names(child, out);
    }
}

/// What the required-binding walk has found so far.
struct BindingCheck<'a> {
    /// The resolution's budget, shared with the inlining walk.
    spent: &'a mut Spent,
    /// Components whose layouts are being checked, outermost first: the
    /// mount chain a budget failure reports.
    chain: Vec<(String, String)>,
    /// The budget failure that stopped the walk, if any.
    fatal: Option<LayoutResolveError>,
    /// The errors kept, in walk order, at most [`MAX_REPORTED_ERRORS`].
    errors: Vec<LayoutResolveError>,
    /// How many more were found past the cap.
    omitted: usize,
    /// The load failures already recorded, keyed by
    /// [`load_error_key`]: (variant, package, component).
    loads_reported: HashSet<(&'static str, String, String)>,
    /// The package components whose own layouts have been checked.
    checked: HashSet<(String, String)>,
    /// The (manifest, package) pairs already reported as
    /// `UndeclaredPackageReference`.
    undeclared_reported: HashSet<(PathBuf, String)>,
}

impl BindingCheck<'_> {
    /// How many more errors the report keeps. Past the cap a miss is only
    /// counted, so an error is never built just to be thrown away (#22372).
    fn room(&self) -> usize {
        MAX_REPORTED_ERRORS.saturating_sub(self.errors.len())
    }

    /// Record `error`, or count it once the cap is reached. A `Multiple`
    /// is flattened so the result is never nested.
    ///
    /// Misses need no deduplication: each component layout is walked once
    /// and each call-site path is unique within it, so the same miss
    /// cannot be found twice.
    fn push(&mut self, error: LayoutResolveError) {
        match error {
            LayoutResolveError::Multiple { errors, omitted } => {
                for error in errors {
                    self.push(error);
                }
                self.omitted = self.omitted.saturating_add(omitted);
            }
            error if self.errors.len() < MAX_REPORTED_ERRORS => self.errors.push(error.bounded()),
            _ => self.omitted = self.omitted.saturating_add(1),
        }
    }

    /// Record a failure to load `pkg::comp` (or its package), once. A
    /// package that cannot be found is reached from every call site that
    /// names it, and one report is enough. A set lookup, not a scan of
    /// `errors`, so the cost does not grow with the error count.
    fn push_load(&mut self, error: LayoutResolveError, pkg: &str, comp: &str) {
        if self
            .loads_reported
            .insert(load_error_key(&error, pkg, comp))
        {
            self.push(error);
        }
    }
}

/// The identity of a load failure: which variant, and the package and
/// component it is about. Variants that name a package or component use
/// their own fields, so a missing package is one failure whichever of its
/// components was asked for. Anything else (a component whose layout failed
/// its scope check, say) is keyed by the component that was requested.
fn load_error_key(
    error: &LayoutResolveError,
    pkg: &str,
    comp: &str,
) -> (&'static str, String, String) {
    use LayoutResolveError as E;
    match error {
        E::PackageNotFound { package } => ("PackageNotFound", package.clone(), String::new()),
        E::ManifestParseError { package, .. } => {
            ("ManifestParseError", package.clone(), String::new())
        }
        E::ComponentNotExported {
            package, component, ..
        } => ("ComponentNotExported", package.clone(), component.clone()),
        E::ComponentSourceMissing {
            package, component, ..
        } => ("ComponentSourceMissing", package.clone(), component.clone()),
        E::NestedCompileError {
            package, component, ..
        } => ("NestedCompileError", package.clone(), component.clone()),
        E::IoError {
            package, component, ..
        } => ("IoError", package.clone(), component.clone()),
        E::SymlinkEscape {
            package, component, ..
        } => ("SymlinkEscape", package.clone(), component.clone()),
        _ => ("Component", pkg.to_string(), comp.to_string()),
    }
}

/// `errors` as one error: `None` when empty, the error itself when there is
/// one and nothing was omitted, otherwise a `Multiple`.
fn combine_errors(
    mut errors: Vec<LayoutResolveError>,
    omitted: usize,
) -> Option<LayoutResolveError> {
    match (errors.len(), omitted) {
        (0, 0) => None,
        (1, 0) => Some(errors.remove(0)),
        _ => Some(LayoutResolveError::Multiple { errors, omitted }),
    }
}

/// Whose layout the walk is in, which decides two things: who a miss is
/// reported against, and whether a bare tag can be a call site.
struct CallScope {
    /// `JournalApp`, or `pkg::P::C` inside a package component.
    consumer: String,
    /// Inside a package component, that package and its exports.
    local_package: Option<(String, Exports)>,
    /// What this layout's manifest lets it reference. `None` for a
    /// consumer resolved without [`LayoutPackageResolver::with_consumer`].
    declared: Option<DeclaredDependencies>,
}

impl CallScope {
    /// The `(package, component)` that `node` mounts, if it mounts one.
    ///
    /// ```text
    /// pkg::mosaic-pkg-grid::Cell     → (mosaic-pkg-grid, Cell)   anywhere
    /// Cell                           → (mosaic-pkg-grid, Cell)   inside mosaic-pkg-grid,
    ///                                                            which exports Cell
    /// Column                         → None                      a kernel primitive
    /// ```
    fn call_target(&self, node: &LayoutNode) -> Option<(String, String)> {
        if let Some((pkg, comp)) = node.package_ref() {
            return Some((pkg.to_string(), comp.to_string()));
        }
        let (pkg, exports) = self.local_package.as_ref()?;
        exports
            .contains(&node.tag)
            .then(|| (pkg.clone(), node.tag.clone()))
    }
}

/// One step of a call-site path: `Tag[part]` for a named node, `Tag#n` for
/// the n-th (1-based) child of its parent, and the bare tag for an unnamed
/// root. A part name is the stable handle an author searches for; a
/// position is the fallback.
fn call_site_segment(node: &LayoutNode, position: Option<usize>) -> String {
    match (&node.part_name, position) {
        (Some(part), _) => format!("{}[{part}]", node.tag),
        (None, Some(index)) => format!("{}#{}", node.tag, index + 1),
        (None, None) => node.tag.clone(),
    }
}

/// The names of the slots in `slots` that a call site must bind with a
/// prop. A call site leaves unbound those it has no prop for, reported in
/// declaration order ([`LayoutPackageResolver::report_missing`]).
///
/// A slot is required when it has no default (UI13 §1), except the one slot
/// the layout's child mount names (`child_mount`): that is filled by the
/// caller's children, never by a prop, and an unfilled mount is removed
/// (UI29-2). Any other `node` or `list<node>` slot is read as a prop
/// (`HostSurface ( content: slot: content-surface )`), so children cannot
/// fill it and it is required like any other. `check_callee_scope`
/// guarantees the mount slot is read nowhere but the mount.
///
/// A prop binds a slot only under the slot's declared (kebab-case) name.
/// `build_binding_map` also files each binding under its camelCase
/// spelling, but that is for identifiers inside expressions: a `slot:
/// body-value` prop is looked up as `body-value`, so a call site binding
/// `bodyValue:` would leave it unbound. Accepting that spelling here would
/// reopen the hole this check closes.
///
/// ```text
/// slot title : text ;         bound as  title: "Inbox"      → bound
/// slot hint  : text ;         not bound                     → MISSING
/// slot tone  : text = "" ;    not bound                     → default, fine
/// slot body  : list<node> ;   not bound, the mount's slot   → children, fine
/// slot icon  : node ;         not bound, read as a prop     → MISSING
/// ```
fn required_slot_names(
    slots: &[mosmodel_compiler::SlotDecl],
    child_mount: Option<&str>,
) -> HashSet<String> {
    slots
        .iter()
        .filter(|slot| slot.required && Some(slot.name.as_str()) != child_mount)
        .map(|slot| slot.name.clone())
        .collect()
}

/// The slot types that can declare a default today (UI13 §5 rule 3;
/// `SlotDefault` has exactly these three variants).
fn is_defaultable(slot_type: &mosmodel_compiler::SlotType) -> bool {
    use mosmodel_compiler::SlotType;
    matches!(
        slot_type,
        SlotType::Text | SlotType::Number | SlotType::Bool
    )
}

/// Rewrite the callee's slot and emit references in `node`'s subtree to
/// the values in `bindings`. `shadowed` holds the `For` bindings (`as:`,
/// `index:`) in scope: a bare name in an expression that matches one is the
/// loop variable, not a slot, and is left alone ("For wins", UI29 §3.4).
///
/// Every copy is first asked of `growth`, with the length it will have, so
/// a copy that would pass the byte limit is refused before it is made
/// (#22352). `growth.size` follows the subtree's [`tree_bytes`] exactly.
fn rewrite_bindings(
    node: &mut LayoutNode,
    bindings: &HashMap<String, LayoutPropValue>,
    one_of: &HashMap<String, String>,
    shadowed: &mut HashSet<String>,
    growth: &mut Growth,
) -> Result<(), Overrun> {
    // Dependency events are private unless the call site forwards them. Leaving
    // an omitted emit here leaks its name into the consuming component's scope.
    // Caller-authored child content is spliced in after this traversal.
    node.props.retain(|prop| match &prop.value {
        LayoutPropValue::EmitRef(name) if !bindings.contains_key(name) => {
            growth.shrink(prop_bytes(prop));
            false
        }
        _ => true,
    });
    let tag = node.tag.clone();
    for prop in &mut node.props {
        match &prop.value {
            // A `one-of` value is an enum literal only where every backend
            // reads a bare NAME as one; anywhere else it is the string it
            // spells (`bindings` already holds it as one).
            LayoutPropValue::SlotRef(name)
                if one_of.get(name).is_some_and(|value| {
                    moslayout_compiler::is_keyword_literal(&tag, &prop.name, value)
                }) =>
            {
                let value = &one_of[name];
                growth.replace(name.len(), value.len())?;
                prop.value = LayoutPropValue::Keyword(value.clone());
            }
            LayoutPropValue::SlotRef(name) | LayoutPropValue::EmitRef(name) => {
                if let Some(value) = bindings.get(name) {
                    growth.replace(name.len(), value_bytes(value))?;
                    prop.value = value.clone();
                }
            }
            LayoutPropValue::Expr(text) => {
                let Some(length) = rewritten_expression_len(text, bindings, shadowed) else {
                    continue;
                };
                growth.replace(text.len(), length)?;
                let rewritten = rewrite_expression_bindings(text, bindings, shadowed);
                growth.nesting(text, &rewritten)?;
                prop.value = LayoutPropValue::Expr(rewritten);
            }
            _ => {}
        }
    }
    let added = bind_loop(node, shadowed);
    let rewritten = node
        .children
        .iter_mut()
        .try_for_each(|child| rewrite_bindings(child, bindings, one_of, shadowed, growth));
    unbind_loop(shadowed, added);
    rewritten
}

// ---------------------------------------------------------------------------
// The byte budget (#22352, UI34 §5.1.1)
// ---------------------------------------------------------------------------
//
// Nodes are counted by the tree budget; this counts what they carry. One
// mount writes its callee's layout, then binding copies values into it:
//
//   layout Ci { C(i+1) ( x: ( slot: x || slot: x || … ten reads … ) ) }
//
//   link   bytes of x
//   0      ~50
//   1      ~500        each read pastes the whole of x, in brackets
//   k      ~50 × 10^k  seven links: 152 MB, in a tree of seven nodes
//
// So the text is charged where it is written. A node's text is its tag,
// its part name, and each prop's name and value; a number counts as 8
// bytes, the size it is stored in. Before a mount copies its callee it is
// charged the callee's size; before binding copies a value into it, it is
// charged what the copy adds. Nothing past the limit is ever built.

/// The text `value` carries. A number carries the text emitters write
/// for it: Rust's `Display`, which prints an `f64` in full decimal, so
/// `1e308` is 309 characters, not the 8 bytes it is stored in (#22377).
fn value_bytes(value: &LayoutPropValue) -> usize {
    match value {
        LayoutPropValue::String(text)
        | LayoutPropValue::Expr(text)
        | LayoutPropValue::Keyword(text)
        | LayoutPropValue::SlotRef(text)
        | LayoutPropValue::EmitRef(text) => text.len(),
        LayoutPropValue::Number(number) => printed_len(*number),
    }
}

/// How many bytes `Display` writes for `number`, counted without building
/// the text. At most 327: `-` and the smallest subnormal's 326 characters.
fn printed_len(number: f64) -> usize {
    /// A `fmt::Write` that only counts.
    struct Count(usize);
    impl std::fmt::Write for Count {
        fn write_str(&mut self, text: &str) -> std::fmt::Result {
            self.0 += text.len();
            Ok(())
        }
    }
    let mut count = Count(0);
    // Writing to `Count` never fails.
    let _ = std::fmt::Write::write_fmt(&mut count, format_args!("{number}"));
    count.0
}

fn prop_bytes(prop: &LayoutProp) -> usize {
    prop.name.len() + value_bytes(&prop.value)
}

/// The text one node carries: tag, part name, props (not its children).
fn node_bytes(node: &LayoutNode) -> usize {
    node.tag.len()
        + node.part_name.as_ref().map_or(0, String::len)
        + node.props.iter().map(prop_bytes).sum::<usize>()
}

/// The text of every node under and including `root`. Iterative, so a
/// tree of any depth is measured in constant stack.
fn tree_bytes(root: &LayoutNode) -> usize {
    let mut total = 0usize;
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        total = total.saturating_add(node_bytes(node));
        stack.extend(node.children.iter());
    }
    total
}

/// Which limit a [`Growth`] would have passed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Overrun {
    Bytes,
    Depth,
}

/// What one mount may still write: the size of the subtree being bound,
/// and the most it may grow to. Binding asks before each copy.
#[derive(Debug)]
struct Growth {
    size: usize,
    limit: usize,
    /// The deepest an expression may nest once substitution has made it
    /// deeper (see [`Growth::nesting`]).
    max_depth: usize,
}

impl Growth {
    fn fits(&self) -> Result<(), Overrun> {
        if self.size > self.limit {
            return Err(Overrun::Bytes);
        }
        Ok(())
    }

    /// Text of length `old` becomes text of length `new`, if that fits.
    fn replace(&mut self, old: usize, new: usize) -> Result<(), Overrun> {
        let size = self.size.saturating_sub(old).saturating_add(new);
        if size > self.limit {
            return Err(Overrun::Bytes);
        }
        self.size = size;
        Ok(())
    }

    /// `bytes` of text were dropped.
    fn shrink(&mut self, bytes: usize) {
        self.size = self.size.saturating_sub(bytes);
    }

    /// May `authored`, rewritten to `built`, nest as deeply as it does?
    ///
    /// Each bound expression is pasted in brackets, so a chain of
    /// components that each pass `( slot: x + 1 )` on nests one level per
    /// link while staying a few bytes long, and every link can add a run of
    /// prefix operators (`!!!!slot: x`) too. Backends parse expressions
    /// recursively: the XAML emitter's parser overflowed a 1 MB stack
    /// between 800 and 1,600 brackets. So an expression substitution made
    /// deeper may nest at most `max_depth` levels, the bound the tree is
    /// held to. One its file wrote at that depth already is left alone:
    /// the layout's own parser bounds that, and refusing it here would
    /// break a layout that has nothing bound in it at all.
    fn nesting(&self, authored: &str, built: &str) -> Result<(), Overrun> {
        let depth = expression_nesting(built);
        if depth > self.max_depth && depth > expression_nesting(authored) {
            return Err(Overrun::Depth);
        }
        Ok(())
    }
}

/// How deeply a recursive-descent parser nests to read `expr`: open
/// brackets, plus prefix operators (`!`, `-`, `+`) still waiting for their
/// operand. Brackets inside a string literal do not count.
///
/// ```text
/// a || ( b && ( !!c ) )   deepest: ( ( ! ! c  = 4
/// !slot: x                 deepest: 1, `slot:` is part of the operand
/// "((((" + a               deepest: 0, the brackets are text
/// a - -b                   deepest: 1, the second `-` is a prefix
/// ```
///
/// A prefix operator applies to the next operand, which may be a bracketed
/// group, so its level ends when that operand does.
fn expression_nesting(expr: &str) -> usize {
    #[derive(PartialEq)]
    enum Level {
        Bracket,
        Prefix,
    }
    let mut levels: Vec<Level> = Vec::new();
    let mut deepest = 0;
    // Whether the last significant piece ended an operand, which decides
    // whether a `-` is binary (`a - b`) or a prefix (`a * -b`).
    let mut after_operand = false;
    let end_operand = |levels: &mut Vec<Level>| {
        while levels.last() == Some(&Level::Prefix) {
            levels.pop();
        }
    };
    for piece in expression_pieces(expr) {
        match piece {
            // `slot` in `slot: x` introduces the operand; `x` is it.
            ExprPiece::Name(_, NameRole::RefKeyword) => after_operand = false,
            ExprPiece::Str(_) | ExprPiece::Name(..) => {
                end_operand(&mut levels);
                after_operand = true;
            }
            ExprPiece::Other(text) => match text {
                "(" | "[" | "{" => {
                    levels.push(Level::Bracket);
                    deepest = deepest.max(levels.len());
                    after_operand = false;
                }
                ")" | "]" | "}" => {
                    while let Some(level) = levels.pop() {
                        if level == Level::Bracket {
                            break;
                        }
                    }
                    end_operand(&mut levels);
                    after_operand = true;
                }
                "!" | "-" | "+" if !after_operand => {
                    levels.push(Level::Prefix);
                    deepest = deepest.max(levels.len());
                }
                _ if text.chars().all(char::is_whitespace) => {}
                _ if text.chars().all(|c| c.is_ascii_digit() || c == '.') => {
                    end_operand(&mut levels);
                    after_operand = true;
                }
                _ => after_operand = false,
            },
        }
    }
    deepest
}

/// The length `rewrite_expression_bindings` would give `expr`, or `None`
/// when it binds nothing in it. Computed without building it, so a result
/// past the byte limit is refused before it exists.
fn rewritten_expression_len(
    expr: &str,
    bindings: &HashMap<String, LayoutPropValue>,
    shadowed: &HashSet<String>,
) -> Option<usize> {
    let mut length = 0usize;
    let mut bound = false;
    for piece in expression_pieces(expr) {
        match bound_in_expression(piece, bindings, shadowed) {
            Some(value) => {
                bound = true;
                length = length.saturating_add(expression_value_len(value));
            }
            None => length = length.saturating_add(piece_text(piece).len()),
        }
    }
    bound.then_some(length)
}

/// The value `piece` is rewritten to, if it is a bound name.
fn bound_in_expression<'a>(
    piece: ExprPiece<'_>,
    bindings: &'a HashMap<String, LayoutPropValue>,
    shadowed: &HashSet<String>,
) -> Option<&'a LayoutPropValue> {
    match piece {
        ExprPiece::Name(name, NameRole::Bare) if shadowed.contains(name) => None,
        ExprPiece::Name(name, NameRole::Bare | NameRole::SlotRef) => bindings.get(name),
        _ => None,
    }
}

fn piece_text(piece: ExprPiece<'_>) -> &str {
    match piece {
        ExprPiece::Str(text) | ExprPiece::Name(text, _) | ExprPiece::Other(text) => text,
    }
}

/// `layout_prop_value_as_expression(value).len()`, without building it
/// when the value is large (a string or an expression).
fn expression_value_len(value: &LayoutPropValue) -> usize {
    match value {
        LayoutPropValue::String(text) => js_string_literal_len(text),
        LayoutPropValue::Expr(text) => text.len().saturating_add("(  )".len()),
        _ => layout_prop_value_as_expression(value).len(),
    }
}

/// Make every `one-of` binding a string, and return the values by slot name
/// (both spellings) for `rewrite_bindings`.
///
/// A call site writes a `one-of` value bare (`tone: loud`), so it arrives as
/// a `Keyword`, and a `Keyword` substituted into the callee would be read
/// as a variable: React `{loud}` in `Text ( content: slot: tone )`, and
/// `( loud == "calm" )` in an expression, an undeclared identifier (P14).
/// Held as `String`, it renders as the text `loud` and compares as the
/// string `"loud"`. In a `KEYWORD_LITERAL_PROPS` position it goes back to a
/// `Keyword`, since an enum prop wants the bare value.
///
/// Only a value the slot declares is a literal. A bare NAME that is not
/// one (`tone: row` inside the consumer's `For ( as: row )`) is the
/// consumer's variable, and stays a `Keyword`. A `String` that spells a
/// declared value (forwarded from an outer `one-of` slot) is recorded too,
/// so it reaches an enum prop as a `Keyword` again.
fn one_of_literals(
    interface: &Interface,
    declared: &[LayoutProp],
    bindings: &mut HashMap<String, LayoutPropValue>,
) -> HashMap<String, String> {
    // Only a call-site prop can bind a `one-of` slot (one cannot have a
    // default), so these are the slots to visit: found by lookup, then
    // visited in declaration order, as walking every slot did (#22374).
    let mut bound: Vec<usize> = declared
        .iter()
        .filter_map(|prop| interface.one_of.get(&prop.name).map(|(index, _)| *index))
        .collect();
    bound.sort_unstable();
    bound.dedup();
    let mut literals = HashMap::new();
    for index in bound {
        let slot = &interface.slots[index];
        let (_, values) = &interface.one_of[&slot.name];
        let value = match bindings.get(&slot.name) {
            Some(LayoutPropValue::Keyword(value) | LayoutPropValue::String(value))
                if values.contains(value) =>
            {
                value.clone()
            }
            _ => continue,
        };
        let camel = to_camel_case_first_lower(&slot.name);
        for name in [slot.name.clone(), camel] {
            bindings.insert(name.clone(), LayoutPropValue::String(value.clone()));
            literals.insert(name, value.clone());
        }
    }
    literals
}

/// Bring `node`'s `as:` and `index:` names into `scope` for its children,
/// when `node` is a `For`, and return the names that were not there yet;
/// [`unbind_loop`] takes them out again after the children. A `For`'s own
/// props (`each:`) are evaluated outside it, so only its children see them.
///
/// One set per walk, changed in place along the path from the root. Six
/// walks keep the names in scope (binding, three of hygiene's, the callee
/// scope check). Each used to copy the scope for every node's children:
/// O(scope × nodes), 37 s for one mount once 20,000 repeated binders were
/// renamed apart (#22375 review). Copying only at a `For` still cost
/// O(depth² × loops): 61 nested loops around 50,000 sibling loops took 22 s
/// (its review). Now a node costs at most two inserts and two removes.
fn bind_loop(node: &LayoutNode, scope: &mut HashSet<String>) -> Vec<String> {
    let mut added = Vec::new();
    if node.tag != "For" {
        return added;
    }
    for prop in &node.props {
        if let ("as" | "index", LayoutPropValue::Keyword(name)) = (prop.name.as_str(), &prop.value)
        {
            // Both as written and as emitters bind it: an expression reads
            // `noteType` for `as: note-type` (#23011). A name an enclosing
            // loop already binds stays bound after this loop: only what this
            // loop added is taken out again.
            for spelling in [name.clone(), to_camel_case_first_lower(name)] {
                if !scope.contains(&spelling) {
                    scope.insert(spelling.clone());
                    added.push(spelling);
                }
            }
        }
    }
    added
}

/// Take out of `scope` the names [`bind_loop`] added.
fn unbind_loop(scope: &mut HashSet<String>, added: Vec<String>) {
    for name in added {
        scope.remove(&name);
    }
}

// ---------------------------------------------------------------------------
// Hygiene: a callee `For` never captures a consumer name
// ---------------------------------------------------------------------------
//
// Inlining is substitution, and substitution into a scope can capture. The
// consumer below loops over its own `items` as `row` and passes `row` to
// Card. Card loops over *its* rows, also as `row`, and shows its `title`:
//
//   consumer                                    Card
//   ───────────────────────────────────────     ──────────────────────────────
//   For ( each: slot: items , as: row ) {       For ( each: slot: rows , as: row ) {
//     pkg::lib::Card ( title: row , … )           Text ( content: title )
//   }                                           }
//
// Substituting `title` naively gives `Text ( content: row )` inside Card's
// loop, where `row` is Card's loop variable: every line shows Card's row,
// not the consumer's. UI29 §3.4 says names resolve lexically, and the
// consumer's `row` was written in the consumer's scope, so it must keep
// meaning the consumer's `row` after inlining.
//
// The fix is the textbook one, renaming the inner binder. Before
// substitution, each callee `For` is asked what substitution would bring
// into its body:
//
// - the names in the bound values its body reads (`slot: title`, an own
//   slot's bare name, which `check_callee_scope` has already turned into
//   `slot: title`, or a bare or `slot:` name in an expression); and
// - when the caller's children will be spliced into a mount inside the
//   loop, every name in those children.
//
// If its `as:` or `index:` binding is one of them, the binding and all its
// uses in the body become a fresh name, `row-in1`:
//
//   For ( each: slot: rows , as: row-in1 ) { Text ( content: row ) }
//                                                            └ the consumer's
//
// Names are compared in camelCase, because that is the identifier every
// emitter writes: `as: my-row` and a consumer `myRow` are the same variable
// in React. The fresh name is new to the callee, the bound values and the
// children alike. A binding that captures nothing keeps its authored name,
// so only output that was wrong changes.

/// Every name `value` would bring into the tree it is substituted into, in
/// camelCase. Literals (`"text"`, `3`, `true`) bring none.
fn names_in_value(value: &LayoutPropValue, out: &mut HashSet<String>) {
    let mut insert = |name: &str| {
        if name != "true" && name != "false" {
            out.insert(to_camel_case_first_lower(name));
        }
    };
    match value {
        LayoutPropValue::Keyword(name)
        | LayoutPropValue::SlotRef(name)
        | LayoutPropValue::EmitRef(name) => insert(name),
        LayoutPropValue::Expr(text) => {
            for piece in expression_pieces(text) {
                if let ExprPiece::Name(
                    name,
                    NameRole::Bare | NameRole::SlotRef | NameRole::EmitRef,
                ) = piece
                {
                    insert(name)
                }
            }
        }
        LayoutPropValue::String(_) | LayoutPropValue::Number(_) => {}
    }
}

/// Every name anywhere in `node`'s subtree, in camelCase. Deliberately
/// generous (an enum value such as `axis: horizontal` counts too): it is
/// used for the caller's children, where a few extra names can only cause
/// an unneeded rename, and for choosing fresh names, where extra names only
/// make a name less likely to be chosen.
fn names_in_tree(node: &LayoutNode, out: &mut HashSet<String>) {
    for prop in &node.props {
        names_in_value(&prop.value, out);
    }
    for child in &node.children {
        names_in_tree(child, out);
    }
}

/// What substitution can bring into a callee mount, for the capture check:
/// the bound values and the caller's children (#22434).
///
/// A loop's body used to be asked for the *names* it brought in, and each
/// read of a binding re-scanned that binding's whole value: K reads of a
/// V-name value cost K × V, once more for every enclosing loop, before the
/// byte budget could charge anything. 36.7 s for one mount at K = V =
/// 16,000. Now a body is asked only *which bindings* it reads, each at most
/// once, and a binding's names are found the first time a loop needs them
/// and kept for the rest of the mount. The names each loop is judged
/// against are the same as before, so every rename is too.
struct Brought<'a> {
    /// The values bound at the call site, by slot name.
    bindings: &'a HashMap<String, LayoutPropValue>,
    /// Every name in the caller's children, camelCase.
    children: &'a HashSet<String>,
    /// Each binding's names, camelCase, once some loop has read it.
    names: HashMap<&'a str, HashSet<String>>,
}

impl<'a> Brought<'a> {
    fn new(bindings: &'a HashMap<String, LayoutPropValue>, children: &'a HashSet<String>) -> Self {
        Self {
            bindings,
            children,
            names: HashMap::new(),
        }
    }

    /// Whether the value bound to `binding` brings `name` (camelCase).
    /// The value is scanned the first time any loop asks about it.
    fn brings(&mut self, binding: &'a str, name: &str) -> bool {
        let bindings = self.bindings;
        self.names
            .entry(binding)
            .or_insert_with(|| {
                let mut names = HashSet::new();
                if let Some(value) = bindings.get(binding) {
                    names_in_value(value, &mut names);
                }
                names
            })
            .contains(name)
    }
}

/// The bindings that substitution reads in `node`'s subtree, each once,
/// where `scope` holds the `For` bindings in scope. This mirrors what
/// `rewrite_bindings` rewrites: `slot:` and `emit:` props, and bare or
/// `slot:` names in expressions, except a bare name a loop binds.
fn bindings_read<'a>(
    node: &LayoutNode,
    bindings: &'a HashMap<String, LayoutPropValue>,
    scope: &mut HashSet<String>,
    out: &mut HashSet<&'a str>,
) {
    let mut read = |name: &str| {
        if let Some((binding, _)) = bindings.get_key_value(name) {
            out.insert(binding.as_str());
        }
    };
    for prop in &node.props {
        match &prop.value {
            LayoutPropValue::SlotRef(name) | LayoutPropValue::EmitRef(name) => read(name),
            LayoutPropValue::Expr(text) => {
                for piece in expression_pieces(text) {
                    match piece {
                        ExprPiece::Name(name, NameRole::Bare) if !scope.contains(name) => {
                            read(name)
                        }
                        ExprPiece::Name(name, NameRole::SlotRef) => read(name),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    let added = bind_loop(node, scope);
    for child in &node.children {
        bindings_read(child, bindings, scope, out);
    }
    unbind_loop(scope, added);
}

/// Whether `node`'s subtree holds the child mount (`slot: children`), where
/// the caller's children will be spliced.
fn contains_child_mount(node: &LayoutNode) -> bool {
    node.is_child_slot_mount() || node.children.iter().any(contains_child_mount)
}

/// The indices of `node`'s props that are `For` bindings capturing a
/// consumer name, with `scope` the bindings of the loops around `node`.
/// Empty unless `node` is a `For`.
///
/// The body is walked once for the set of bindings it reads; each binder
/// (at most two, UI29 §3.1) is then looked up in those bindings' names and,
/// when the caller's children splice into the body, in theirs, where they
/// are. Copying the children's names into a set per loop cost O(children)
/// for every enclosing loop (#22434).
fn capturing_binders<'a>(
    node: &LayoutNode,
    scope: &mut HashSet<String>,
    brought: &mut Brought<'a>,
) -> Vec<usize> {
    if node.tag != "For" {
        return Vec::new();
    }
    // The body sees this loop's own bindings: a bare `row` in the body of
    // `For ( as: row )` is the loop variable, never substituted.
    let added = bind_loop(node, scope);
    let mut read = HashSet::new();
    for child in &node.children {
        bindings_read(child, brought.bindings, scope, &mut read);
    }
    unbind_loop(scope, added);
    let splices = node.children.iter().any(contains_child_mount);
    let mut capturing = Vec::new();
    for (i, prop) in node.props.iter().enumerate() {
        let ("as" | "index", LayoutPropValue::Keyword(binder)) = (prop.name.as_str(), &prop.value)
        else {
            continue;
        };
        let binder = to_camel_case_first_lower(binder);
        let captures = (splices && brought.children.contains(&binder))
            || read.iter().any(|binding| brought.brings(binding, &binder));
        if captures {
            capturing.push(i);
        }
    }
    capturing
}

/// Whether any `For` in `node`'s subtree captures a consumer name.
fn any_capture<'a>(
    node: &LayoutNode,
    scope: &mut HashSet<String>,
    brought: &mut Brought<'a>,
) -> bool {
    if !capturing_binders(node, scope, brought).is_empty() {
        return true;
    }
    let added = bind_loop(node, scope);
    let found = node
        .children
        .iter()
        .any(|child| any_capture(child, scope, brought));
    unbind_loop(scope, added);
    found
}

/// The renaming pass of `LayoutPackageResolver::rename_capturing_binders`.
struct Hygiene<'a> {
    /// What the mount brings in, with the bindings' names already found
    /// by the capture check that decided a rename was needed.
    brought: Brought<'a>,
    nested: &'a NestedInterfaces,
    /// Every name in use, camelCase; a fresh name must not be one of them.
    taken: HashSet<String>,
    /// For each binding name, by its camelCase spelling, the next `n` that
    /// [`Hygiene::fresh`] tries (#22375).
    next: HashMap<String, usize>,
}

impl Hygiene<'_> {
    /// Rename the capturing bindings of every `For` in `node`'s subtree.
    /// Outer loops first, so an inner loop is judged against the names its
    /// enclosing loops ended up with.
    ///
    /// All of a loop's capturing binders are renamed in one walk of its
    /// body. Walking it once per binder cost O(binders × body): a `For`
    /// that repeats `as: row` 20,000 times over 20,000 nodes took 48 s for
    /// one mount (#22375 review). A name bound twice keeps its first fresh
    /// name for its uses, as renaming the binders one by one did: the
    /// second rename found every use already renamed.
    fn visit(&mut self, node: &mut LayoutNode, scope: &mut HashSet<String>) {
        let mut renames = Renames::new();
        for i in capturing_binders(node, scope, &mut self.brought) {
            let LayoutPropValue::Keyword(binder) = &node.props[i].value else {
                continue;
            };
            let binder = binder.clone();
            let fresh = self.fresh(&binder);
            renames
                .entry(to_camel_case_first_lower(&binder))
                .or_insert_with(|| (fresh.clone(), to_camel_case_first_lower(&fresh)));
            node.props[i].value = LayoutPropValue::Keyword(fresh);
        }
        if !renames.is_empty() {
            let mut shadowed = HashSet::new();
            for child in &mut node.children {
                rename_loop_variables(child, &renames, &mut shadowed, self.nested);
            }
        }
        let added = bind_loop(node, scope);
        for child in &mut node.children {
            self.visit(child, scope);
        }
        unbind_loop(scope, added);
    }

    /// `<binder>-in<n>`, with the smallest `n` whose camelCase spelling is
    /// not taken, and now taken. `-in1`, not `-1`: a Mosaic identifier
    /// segment cannot start with a digit (the `-m2` of a second mount
    /// follows the same rule).
    ///
    /// The search starts where the last one for this name stopped, not at
    /// `n = 1`. Searching from `n = 1` made each rename step past every
    /// `<binder>-in<k>` already taken: K taken and B renames cost O(B × (K + B)), 148 s for
    /// one mount at K = B = 12,000 (#22375).
    ///
    /// Starting there still finds the smallest free `n`. `taken` only
    /// grows, so every `n` the last search stepped past is still taken.
    /// The counter is keyed by the binder's camelCase spelling:
    /// `to_camel_case_first_lower` reads left to right, so the camelCase
    /// of `<binder>-in<n>` depends only on the binder's camelCase and `n`.
    /// Every spelling of one name therefore steps through the same
    /// candidates, and shares one counter: 4,000 spellings of `a-b-…-m`
    /// cannot each rescan the names taken.
    fn fresh(&mut self, binder: &str) -> String {
        let key = to_camel_case_first_lower(binder);
        let mut n = self.next.get(&key).copied().unwrap_or(1);
        loop {
            let candidate = format!("{binder}-in{n}");
            n = n.saturating_add(1);
            if self.taken.insert(to_camel_case_first_lower(&candidate)) {
                self.next.insert(key, n);
                return candidate;
            }
        }
    }
}

/// The loop variables to rename, by the name emitters bind (camelCase), each
/// with its new name as a prop value writes it (`note-type-in1`) and as an
/// expression must (`noteTypeIn1`, copied into the output as written).
type Renames = HashMap<String, (String, String)>;

/// Rename each loop variable `from` in `renames` to its `to` throughout
/// `node`'s subtree, which lies in the body of the `For` binding them.
///
/// A use is a bare name in a name position, by the same table as
/// `check_callee_scope` (`is_bare_literal`): a literal of the same spelling
/// (`kind: line` beside `as: line`) is not a use. A `slot: from` is the
/// slot, not the loop variable, and stays. A nested `For` that binds `from`
/// again shadows it: its `each:` is still renamed, since it is evaluated
/// outside that loop, but its body is not. `shadowed` holds the names the
/// loops between here and the renamed `For` bind again: a stack, not a
/// copy of `renames` per loop, so a deep body costs O(its nodes).
fn rename_loop_variables(
    node: &mut LayoutNode,
    renames: &Renames,
    shadowed: &mut HashSet<String>,
    nested: &NestedInterfaces,
) {
    let live = |bound: &str, shadowed: &HashSet<String>| {
        renames.get(bound).filter(|_| !shadowed.contains(bound))
    };
    let target = nested.target(node);
    let mut rebound = Vec::new();
    for prop in &mut node.props {
        match &prop.value {
            LayoutPropValue::Keyword(word) => {
                let bound = to_camel_case_first_lower(word);
                let Some((to, _)) = live(&bound, shadowed) else {
                    continue;
                };
                if node.tag == "For" && (prop.name == "as" || prop.name == "index") {
                    rebound.push(bound);
                } else if !is_bare_literal(&node.tag, target.as_ref(), &prop.name, word, nested) {
                    prop.value = LayoutPropValue::Keyword(to.clone());
                }
            }
            LayoutPropValue::Expr(text) => {
                let renamed = rename_expression_names(text, &|name| {
                    live(name, shadowed).map(|(_, in_expressions)| in_expressions)
                });
                if renamed != *text {
                    prop.value = LayoutPropValue::Expr(renamed);
                }
            }
            _ => {}
        }
    }
    // Names this loop binds again, newly shadowed here; restored after its
    // body, so a sibling loop still sees them renamed.
    let newly: Vec<String> = rebound
        .into_iter()
        .filter(|word| shadowed.insert(word.clone()))
        .collect();
    if shadowed.len() < renames.len() {
        for child in &mut node.children {
            rename_loop_variables(child, renames, shadowed, nested);
        }
    }
    for word in &newly {
        shadowed.remove(word);
    }
}

/// `expr` with every bare operand that `rename` maps replaced by its new
/// name. Member names (`item.from`), `slot: from` and string contents are
/// copied as written.
fn rename_expression_names<'a>(expr: &str, rename: &dyn Fn(&str) -> Option<&'a String>) -> String {
    let mut out = String::with_capacity(expr.len());
    for piece in expression_pieces(expr) {
        match piece {
            ExprPiece::Name(name, NameRole::Bare) => match rename(name) {
                Some(to) => out.push_str(to),
                None => out.push_str(name),
            },
            ExprPiece::Str(text) | ExprPiece::Name(text, _) | ExprPiece::Other(text) => {
                out.push_str(text)
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Constant expressions
// ---------------------------------------------------------------------------
//
// Substitution can leave an expression with no names in it: Badge's
// `( tone == "calm" )` with `tone: loud` bound becomes `( "loud" == "calm" )`.
// That is correct, but TypeScript rejects it: comparing two different string
// literal types is error TS2367 ("This comparison appears to be
// unintentional"), and React's output is type-checked. So the inliner
// evaluates what has become constant, the way `fold_constant_conditionals`
// already picks the branch of a literal `If`:
//
//   ( "loud" == "calm" )           →  false         (the whole prop becomes `false`)
//   ( "loud" == "calm" || open )   →  ( open )
//   ( "calm" == "calm" && open )   →  ( open )
//   ( row [ 0 ] == "calm" )        →  unchanged     (a name is left)
//
// Only what every backend agrees on is folded:
// - `==` and `!=` between two literals of the same kind;
// - `<`, `<=`, `>` and `>=` between two numbers;
// - `!` of a boolean;
// - `&&` and `||` whose left side is a boolean literal. `false && x` is
//   `false`, `true && x` is `x`, and the same for `||`. That is exact even
//   in JavaScript, where these return an operand rather than a boolean.
// Anything else, such as truthiness or comparisons across kinds, is left as
// written. An expression in which nothing folds keeps its text byte for
// byte.

/// A literal value inside an expression.
#[derive(Debug, Clone, PartialEq)]
enum Konst {
    Bool(bool),
    Num(f64),
    /// A string's contents as written between the quotes, escapes included.
    /// Two strings are equal exactly when these are, because the layout
    /// compiler and `js_string_literal` escape the same way.
    Str(String),
}

/// One expression node, evaluated as far as it goes.
struct Folded {
    /// Its value, when it is a constant.
    konst: Option<Konst>,
    /// Its text, re-printed with single spaces as the layout compiler does.
    text: String,
    /// Whether anything at or below this node was folded.
    changed: bool,
}

impl Folded {
    fn leaf(text: String, konst: Option<Konst>) -> Self {
        Self {
            konst,
            text,
            changed: false,
        }
    }

    fn bool(value: bool) -> Self {
        Self {
            konst: Some(Konst::Bool(value)),
            text: value.to_string(),
            changed: true,
        }
    }
}

/// Tokens of an expression, for the folder. `None` if it holds anything the
/// grammar does not (then nothing is folded).
fn fold_tokens(expr: &str) -> Option<Vec<String>> {
    let bytes = expr.as_bytes();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
        } else if b == b'"' {
            let start = i;
            i += 1;
            let mut escaped = false;
            loop {
                let c = *bytes.get(i)?;
                i += 1;
                if escaped {
                    escaped = false;
                } else if c == b'\\' {
                    escaped = true;
                } else if c == b'"' {
                    break;
                }
            }
            tokens.push(expr[start..i].to_string());
        } else if b.is_ascii_digit() {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
                i += 1;
            }
            tokens.push(expr[start..i].to_string());
        } else if is_identifier_start(b) {
            let start = i;
            i += 1;
            loop {
                while i < bytes.len() && is_identifier_continue(bytes[i]) {
                    i += 1;
                }
                if i + 1 < bytes.len() && bytes[i] == b'-' && bytes[i + 1].is_ascii_alphabetic() {
                    i += 1;
                    continue;
                }
                break;
            }
            tokens.push(expr[start..i].to_string());
        } else {
            let two = expr.get(i..i + 2).unwrap_or("");
            let op = if matches!(two, "==" | "!=" | "<=" | ">=" | "&&" | "||") {
                two
            } else {
                let one = expr.get(i..i + 1)?;
                if !matches!(one, "<" | ">" | "!" | "." | "[" | "]" | "(" | ")" | ":") {
                    return None;
                }
                one
            };
            i += op.len();
            tokens.push(op.to_string());
        }
    }
    Some(tokens)
}

/// A recursive-descent evaluator over `moslayout.grammar`'s `expr`.
struct ExprFolder {
    tokens: Vec<String>,
    at: usize,
}

impl ExprFolder {
    fn peek(&self) -> Option<&str> {
        self.tokens.get(self.at).map(String::as_str)
    }

    fn next(&mut self) -> Option<String> {
        let token = self.tokens.get(self.at).cloned();
        self.at += 1;
        token
    }

    fn expect(&mut self, token: &str) -> Option<()> {
        (self.next()? == token).then_some(())
    }

    /// `or_expr` and `and_expr`: a left-associative chain of `op`.
    fn chain(&mut self, op: &str, operand: fn(&mut Self) -> Option<Folded>) -> Option<Folded> {
        let mut acc = operand(self)?;
        while self.peek() == Some(op) {
            self.next();
            let rhs = operand(self)?;
            // `&&` short-circuits on false, `||` on true.
            let stop = op == "||";
            acc = match acc.konst {
                Some(Konst::Bool(b)) if b == stop => Folded::bool(b),
                Some(Konst::Bool(_)) => Folded {
                    changed: true,
                    ..rhs
                },
                _ => Folded {
                    text: format!("{} {op} {}", acc.text, rhs.text),
                    konst: None,
                    changed: acc.changed || rhs.changed,
                },
            };
        }
        Some(acc)
    }

    fn or_expr(&mut self) -> Option<Folded> {
        self.chain("||", Self::and_expr)
    }

    fn and_expr(&mut self) -> Option<Folded> {
        self.chain("&&", Self::eq_expr)
    }

    /// `eq_expr` and `rel_expr`: one optional comparison.
    fn eq_expr(&mut self) -> Option<Folded> {
        let lhs = self.rel_expr()?;
        let Some(op) = self
            .peek()
            .filter(|t| matches!(*t, "==" | "!="))
            .map(str::to_string)
        else {
            return Some(lhs);
        };
        self.next();
        let rhs = self.rel_expr()?;
        let same = match (&lhs.konst, &rhs.konst) {
            (Some(Konst::Bool(a)), Some(Konst::Bool(b))) => Some(a == b),
            (Some(Konst::Num(a)), Some(Konst::Num(b))) => Some(a == b),
            (Some(Konst::Str(a)), Some(Konst::Str(b))) => Some(a == b),
            _ => None,
        };
        Some(match same {
            Some(same) => Folded::bool(same == (op == "==")),
            None => Folded {
                text: format!("{} {op} {}", lhs.text, rhs.text),
                konst: None,
                changed: lhs.changed || rhs.changed,
            },
        })
    }

    fn rel_expr(&mut self) -> Option<Folded> {
        let lhs = self.unary()?;
        let Some(op) = self
            .peek()
            .filter(|t| matches!(*t, "<" | "<=" | ">" | ">="))
            .map(str::to_string)
        else {
            return Some(lhs);
        };
        self.next();
        let rhs = self.unary()?;
        Some(match (&lhs.konst, &rhs.konst) {
            (Some(Konst::Num(a)), Some(Konst::Num(b))) => Folded::bool(match op.as_str() {
                "<" => a < b,
                "<=" => a <= b,
                ">" => a > b,
                _ => a >= b,
            }),
            _ => Folded {
                text: format!("{} {op} {}", lhs.text, rhs.text),
                konst: None,
                changed: lhs.changed || rhs.changed,
            },
        })
    }

    fn unary(&mut self) -> Option<Folded> {
        if self.peek() != Some("!") {
            return self.postfix();
        }
        self.next();
        let operand = self.unary()?;
        Some(match operand.konst {
            Some(Konst::Bool(b)) => Folded::bool(!b),
            _ => Folded {
                text: format!("! {}", operand.text),
                konst: None,
                changed: operand.changed,
            },
        })
    }

    fn postfix(&mut self) -> Option<Folded> {
        let mut base = self.primary()?;
        loop {
            match self.peek() {
                Some(".") => {
                    self.next();
                    let member = self.next()?;
                    base = Folded {
                        text: format!("{} . {member}", base.text),
                        konst: None,
                        changed: base.changed,
                    };
                }
                Some("[") => {
                    self.next();
                    let index = self.or_expr()?;
                    self.expect("]")?;
                    base = Folded {
                        text: format!("{} [ {} ]", base.text, index.text),
                        konst: None,
                        changed: base.changed || index.changed,
                    };
                }
                _ => return Some(base),
            }
        }
    }

    fn primary(&mut self) -> Option<Folded> {
        let token = self.next()?;
        if token == "(" {
            let inner = self.or_expr()?;
            self.expect(")")?;
            return Some(Folded {
                text: format!("( {} )", inner.text),
                konst: inner.konst,
                changed: inner.changed,
            });
        }
        if (token == "slot" || token == "emit") && self.peek() == Some(":") {
            self.next();
            let name = self.next()?;
            return Some(Folded::leaf(format!("{token} : {name}"), None));
        }
        let first = token.as_bytes()[0];
        let konst = if first == b'"' {
            Some(Konst::Str(token[1..token.len() - 1].to_string()))
        } else if first.is_ascii_digit() {
            Some(Konst::Num(token.parse().ok()?))
        } else if token == "true" || token == "false" {
            Some(Konst::Bool(token == "true"))
        } else if is_identifier_start(first) {
            None
        } else {
            return None;
        };
        Some(Folded::leaf(token, konst))
    }
}

/// What folding did to one expression prop.
#[derive(Debug, PartialEq)]
enum FoldOutcome {
    /// Nothing was constant: keep the text exactly.
    Unchanged,
    /// Part of it folded.
    Text(String),
    /// All of it folded to a literal.
    Value(LayoutPropValue),
}

fn fold_expression(expr: &str) -> FoldOutcome {
    let Some(tokens) = fold_tokens(expr) else {
        return FoldOutcome::Unchanged;
    };
    let mut folder = ExprFolder { tokens, at: 0 };
    let Some(root) = folder.or_expr() else {
        return FoldOutcome::Unchanged;
    };
    if folder.at != folder.tokens.len() || !root.changed {
        return FoldOutcome::Unchanged;
    }
    match root.konst {
        Some(Konst::Bool(b)) => FoldOutcome::Value(LayoutPropValue::Keyword(b.to_string())),
        Some(Konst::Num(n)) => FoldOutcome::Value(LayoutPropValue::Number(n)),
        Some(Konst::Str(raw)) => FoldOutcome::Value(LayoutPropValue::String(unescape_js(&raw))),
        None => FoldOutcome::Text(root.text),
    }
}

/// The text a JavaScript-style string literal's contents (between the
/// quotes) stands for, for the escapes `js_string_literal` writes.
fn unescape_js(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

/// Fold every constant expression in an inlined callee subtree (see the
/// section comment). Runs before caller children are spliced in, so only
/// the callee's own expressions are touched.
fn fold_constant_expressions(node: &mut LayoutNode) {
    for prop in &mut node.props {
        if let LayoutPropValue::Expr(text) = &prop.value {
            match fold_expression(text) {
                FoldOutcome::Unchanged => {}
                FoldOutcome::Text(text) => prop.value = LayoutPropValue::Expr(text),
                FoldOutcome::Value(value) => prop.value = value,
            }
        }
    }
    for child in &mut node.children {
        fold_constant_expressions(child);
    }
}

/// Resolve `If`/`Else` pairs whose condition became a literal during binding.
///
/// A component that branches on a bool slot (`If ( when: slot: vertical )`)
/// and a caller that passes a literal (`vertical : false`) leave an `If` whose
/// `when:` is the keyword `false`. The layout validator only accepts a slot
/// or an expression there, so the consumer failed to compile (#15432, found
/// adopting SegmentedControl in Engram). Rewriting the keyword into an
/// expression is not safe either: the static-HTML runtime resolves a bare
/// `true` as a data path, which is undefined, so the branch would invert.
///
/// Instead the choice is made here, once: the branch that applies is spliced
/// into the parent in the `If`'s place and the other is dropped.
///
/// ```text
/// Column { If (when: false) { A }  Else { B } }   →   Column { B }
/// Column { If (when: true)  { A }  Else { B } }   →   Column { A }
/// Column { If (when: false) { A } }               →   Column { }
/// ```
///
/// Splicing is sound because `If`/`Else` are not containers: every emitter
/// lays a branch's children out in the enclosing container. An `If` at the
/// root of the component is folded only when the chosen branch is exactly
/// one node, since a layout must keep a single root.
fn fold_constant_conditionals(node: &mut LayoutNode) {
    fold_constant_children(node);

    // Only the component root is folded in place. Doing this at every level
    // would replace a nested `If` before its parent could pair it with its
    // `Else`, leaving the `Else` orphaned.
    if let Some(condition) = literal_condition(node) {
        if condition && node.children.len() == 1 {
            *node = node.children.remove(0);
        }
    }
}

fn fold_constant_children(node: &mut LayoutNode) {
    for child in &mut node.children {
        fold_constant_children(child);
    }

    if node
        .children
        .iter()
        .any(|child| literal_condition(child).is_some())
    {
        let mut folded = Vec::with_capacity(node.children.len());
        let mut children = std::mem::take(&mut node.children).into_iter().peekable();
        while let Some(child) = children.next() {
            let Some(condition) = literal_condition(&child) else {
                folded.push(child);
                continue;
            };
            let else_branch = children.next_if(|next| next.tag == "Else");
            if condition {
                folded.extend(child.children);
            } else if let Some(else_branch) = else_branch {
                folded.extend(else_branch.children);
            }
        }
        node.children = folded;
    }
}

/// `Some(bool)` when `node` is an `If` whose `when:` is a literal boolean.
fn literal_condition(node: &LayoutNode) -> Option<bool> {
    if node.tag != "If" {
        return None;
    }
    let when = node.props.iter().find(|prop| prop.name == "when")?;
    let text = match &when.value {
        LayoutPropValue::Keyword(word) => word.as_str(),
        LayoutPropValue::Expr(expr) => expr.trim(),
        // A literal bound into a text or number slot the component gates on
        // (`title : "Inbox"` into `If ( when: slot: title )`). Truthiness is
        // the kernel's: a text is true when non-empty, a number when non-zero,
        // the same rule every emitter's runtime truthiness helper applies.
        LayoutPropValue::String(text) => return Some(!text.is_empty()),
        LayoutPropValue::Number(number) => return Some(*number != 0.0),
        _ => return None,
    };
    match text {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Expression names
// ---------------------------------------------------------------------------
//
// A layout expression reaches the resolver as text: the moslayout compiler
// joins its tokens with spaces (`reconstruct_expr_text`). The grammar
// (`moslayout.grammar`, `primary`) allows exactly these operands:
//
//   slot: NAME   emit: NAME   NAME   NUMBER   STRING   ( expr )
//
// and the operators `|| && == != < <= > >= !`, member access `.NAME` and
// index `[expr]`. There is no arithmetic, so a `-` can only be part of a
// kebab-case NAME (`selected-index`). There are no calls, and the only
// word literals are `true` and `false`.
//
// Both the binding rewrite and the scope check read the text through
// `expression_pieces`, so they always agree on what a name is.

/// What a name in an expression is, from where it stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NameRole {
    /// After `.`: a member of the value before it (`item.title`).
    Member,
    /// The word `slot` or `emit` of a `slot: x` / `emit: x` operand.
    RefKeyword,
    /// The `x` of `slot: x`.
    SlotRef,
    /// The `x` of `emit: x`.
    EmitRef,
    /// A bare operand: a slot, a `For` binding, or `true`/`false`.
    Bare,
}

/// One piece of expression text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExprPiece<'a> {
    /// A string literal, quotes included. Its contents are never names.
    Str(&'a str),
    /// A name and its role.
    Name(&'a str, NameRole),
    /// Anything else, one character at a time: operators, digits,
    /// brackets, whitespace.
    Other(&'a str),
}

/// Split expression text into pieces.
///
/// ```text
/// item.title == slot: selected-key && !done
/// └─┬┘│└─┬─┘    └┬─┘  └─────┬────┘     └┬─┘
///  Bare│ Member RefKeyword SlotRef     Bare
///      Other
/// ```
fn expression_pieces(expr: &str) -> Vec<ExprPiece<'_>> {
    let bytes = expr.as_bytes();
    let mut pieces = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'"' {
            let start = i;
            i += 1;
            let mut escaped = false;
            while i < bytes.len() {
                let c = bytes[i];
                i += 1;
                if escaped {
                    escaped = false;
                } else if c == b'\\' {
                    escaped = true;
                } else if c == b'"' {
                    break;
                }
            }
            pieces.push(ExprPiece::Str(&expr[start..i]));
            continue;
        }
        if is_identifier_start(b) {
            let start = i;
            i += 1;
            loop {
                while i < bytes.len() && is_identifier_continue(bytes[i]) {
                    i += 1;
                }
                // `-` followed by a letter continues a kebab-case NAME.
                if i + 1 < bytes.len() && bytes[i] == b'-' && bytes[i + 1].is_ascii_alphabetic() {
                    i += 1;
                    continue;
                }
                break;
            }
            pieces.push(ExprPiece::Name(&expr[start..i], NameRole::Bare));
            continue;
        }
        // One whole character, so multi-byte text is never split.
        let width = expr[i..].chars().next().map_or(1, char::len_utf8);
        pieces.push(ExprPiece::Other(&expr[i..i + width]));
        i += width;
    }

    // Second pass: roles, from the significant (non-whitespace) neighbours.
    let significant: Vec<usize> = (0..pieces.len())
        .filter(|&k| !matches!(pieces[k], ExprPiece::Other(t) if t.trim().is_empty()))
        .collect();
    let text_at = |k: usize| match pieces[k] {
        ExprPiece::Str(t) | ExprPiece::Name(t, _) | ExprPiece::Other(t) => t,
    };
    let mut roles: Vec<(usize, NameRole)> = Vec::new();
    for (n, &k) in significant.iter().enumerate() {
        let ExprPiece::Name(text, _) = pieces[k] else {
            continue;
        };
        let prev = n.checked_sub(1).map(|m| text_at(significant[m]));
        let prev2 = n.checked_sub(2).map(|m| pieces[significant[m]]);
        let next = significant.get(n + 1).map(|&m| text_at(m));
        let after_next = significant.get(n + 2).map(|&m| text_at(m));
        let role = if prev == Some(".") {
            NameRole::Member
        } else if (text == "slot" || text == "emit") && next == Some(":") && after_next != Some(":")
        {
            NameRole::RefKeyword
        } else if prev == Some(":") {
            match prev2 {
                Some(ExprPiece::Name("slot", _)) => NameRole::SlotRef,
                Some(ExprPiece::Name("emit", _)) => NameRole::EmitRef,
                _ => NameRole::Bare,
            }
        } else {
            NameRole::Bare
        };
        roles.push((k, role));
    }
    for (k, role) in roles {
        if let ExprPiece::Name(text, _) = pieces[k] {
            pieces[k] = ExprPiece::Name(text, role);
        }
    }
    pieces
}

/// Rewrite the callee's names in `expr` to their bound values.
///
/// A bare name or the `x` of `slot: x` is replaced when it is bound; a bare
/// name that a `For` binding in `shadowed` covers is the loop variable and
/// is kept. Member names, string contents and everything else are copied.
fn rewrite_expression_bindings(
    expr: &str,
    bindings: &HashMap<String, LayoutPropValue>,
    shadowed: &HashSet<String>,
) -> String {
    let mut out = String::with_capacity(expr.len());
    // Each bound value is rendered once however often it is read.
    let mut rendered: HashMap<&str, String> = HashMap::new();
    for piece in expression_pieces(expr) {
        match (piece, bound_in_expression(piece, bindings, shadowed)) {
            (ExprPiece::Name(name, _), Some(value)) => out.push_str(
                rendered
                    .entry(name)
                    .or_insert_with(|| layout_prop_value_as_expression(value)),
            ),
            _ => out.push_str(piece_text(piece)),
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Callee scope check
// ---------------------------------------------------------------------------
//
// Substitution can only rewrite names it knows. Three kinds of name in a
// package layout would survive it and land in the consumer's scope:
//
// - a free name in an expression that is not one of the component's slots
//   (`If ( when: ( hint > 0 ) )` with no `slot hint`). The layout validator
//   does not look inside expressions, so it compiled;
// - a bare NAME prop value in a position the emitters lower to an
//   identifier (`Text ( content: authToken )` becomes React `{authToken}`).
//   It is a `Keyword` in the IR, which substitution never rewrote, so even
//   a component's own `content: title` showed the consumer's `title`;
// - a reference to the child-mount slot anywhere but the mount. Nothing
//   binds that slot by prop, so the reference is never rewritten.
//
// Any of them, left in the inlined tree, means the consumer's name: capture
// at best, a dependency reading a consumer value on purpose at worst. All
// are checked when the component is loaded, before it is ever inlined. A
// bare NAME that names one of the component's own slots is not an error: it
// is rewritten to `slot: <name>`, so substitution binds it like any other
// slot reference.
//
// Which bare NAMEs are literals:
//
//   position                                   bare NAME is
//   ─────────────────────────────────────────  ──────────────────────────
//   `true` / `false`, anywhere                 a literal
//   a KEYWORD_LITERAL_PROPS position           a literal enum value
//     (`axis: both`, `a11y-role: heading`)
//   a `For`'s `as:` / `index:`                 a binder
//   a call site's prop bound to a `one-of`     a literal, if it is one of
//     slot of the component it mounts          that slot's declared values;
//                                              otherwise an identifier, as
//                                              below (`tone: tone` forwards
//                                              the caller's own `tone`)
//   anywhere else                              an identifier: a `For`
//                                              binding in scope, or a slot
//                                              of this component, or an error

/// The slot named by `root`'s `slot: <name>` child mount, if it has one.
/// The moslayout compiler allows at most one mount per layout.
fn find_child_mount(root: &LayoutNode) -> Option<String> {
    if let Some(name) = root.child_slot_name() {
        return Some(name.to_string());
    }
    root.children.iter().find_map(find_child_mount)
}

/// What `check_callee_scope` needs to know about the components a layout
/// mounts: the package's own exports (a bare tag naming one is a call site,
/// as in `CallScope::call_target`) and the slots of each component mounted.
struct NestedInterfaces {
    pkg: String,
    exports: Exports,
    slots: HashMap<(String, String), Arc<Interface>>,
    /// Every distinct component the layout mounts, in pre-order, whether
    /// or not its interface loaded.
    mounted: Vec<(String, String)>,
}

impl NestedInterfaces {
    /// The `(package, component)` that `node` mounts, if it is a call site.
    fn target(&self, node: &LayoutNode) -> Option<(String, String)> {
        if let Some((pkg, comp)) = node.package_ref() {
            return Some((pkg.to_string(), comp.to_string()));
        }
        self.exports
            .contains(&node.tag)
            .then(|| (self.pkg.clone(), node.tag.clone()))
    }

    /// Whether `word`, bound to `prop` at a call site of `target`, is one of
    /// the values of the `one-of` slot it binds. Only a declared value is a
    /// literal: any other bare NAME there is an identifier (`tone: tone`
    /// forwards the caller's own `tone`; `tone: authToken` reads nothing the
    /// caller declares). Unknown (an interface that failed to load) counts
    /// as no, so the value gets the identifier check: fail closed.
    fn is_one_of_value(&self, target: &(String, String), prop: &str, word: &str) -> bool {
        self.slots
            .get(target)
            .is_some_and(|interface| interface.is_one_of_value(prop, word))
    }
}

/// Whether bare `word`, the value of `prop` on a node tagged `tag`, is a
/// literal rather than a name: the table above. `target` is the component
/// the node mounts when it is a call site. Shared by the scope check and the
/// hygiene rename, so the two always agree on what is a name.
fn is_bare_literal(
    tag: &str,
    target: Option<&(String, String)>,
    prop: &str,
    word: &str,
    nested: &NestedInterfaces,
) -> bool {
    match target {
        Some(target) => {
            word == "true" || word == "false" || nested.is_one_of_value(target, prop, word)
        }
        None => {
            (tag == "For" && (prop == "as" || prop == "index"))
                || moslayout_compiler::is_keyword_literal(tag, prop, word)
        }
    }
}

/// Check package component `pkg::comp`'s layout `root`, and rewrite each
/// bare NAME that names one of its slots to a `slot:` reference.
///
/// Returns the errors, at most [`MAX_REPORTED_ERRORS`] of them, and how
/// many more were found:
/// [`LayoutResolveError::UndeclaredExpressionIdentifier`] once per free
/// name, and [`LayoutResolveError::ChildMountSlotReferenced`] once.
fn check_callee_scope(
    pkg: &str,
    comp: &str,
    root: &mut LayoutNode,
    slots: &[mosmodel_compiler::SlotDecl],
    child_mount: Option<&str>,
    nested: &NestedInterfaces,
) -> (Vec<LayoutResolveError>, usize) {
    let mut scope = CalleeScope::new(pkg, comp, slots, child_mount, nested);
    scope.visit(root, &mut HashSet::new());
    (scope.errors, scope.omitted)
}

/// The part of [`check_callee_scope`] that needs only the component's own
/// interface: every name inside an expression. It changes nothing and loads
/// nothing, so it can run before the layout is validated.
fn check_callee_expressions(
    pkg: &str,
    comp: &str,
    root: &LayoutNode,
    slots: &[mosmodel_compiler::SlotDecl],
    child_mount: Option<&str>,
) -> (Vec<LayoutResolveError>, usize) {
    fn walk(scope: &mut CalleeScope<'_>, node: &LayoutNode, loops: &mut HashSet<String>) {
        for prop in &node.props {
            if let LayoutPropValue::Expr(text) = &prop.value {
                scope.visit_expression(text, loops);
            }
        }
        let added = bind_loop(node, loops);
        for child in &node.children {
            walk(scope, child, loops);
        }
        unbind_loop(loops, added);
    }
    // Expressions never ask what a call site mounts.
    let nested = NestedInterfaces {
        pkg: pkg.to_string(),
        exports: Exports::default(),
        slots: HashMap::new(),
        mounted: Vec::new(),
    };
    let mut scope = CalleeScope::new(pkg, comp, slots, child_mount, &nested);
    walk(&mut scope, root, &mut HashSet::new());
    (scope.errors, scope.omitted)
}

struct CalleeScope<'a> {
    pkg: &'a str,
    comp: &'a str,
    /// Slot name, in kebab-case or camelCase, to its declared name.
    by_name: HashMap<String, String>,
    child_mount: Option<&'a str>,
    nested: &'a NestedInterfaces,
    errors: Vec<LayoutResolveError>,
    /// Errors found past [`MAX_REPORTED_ERRORS`].
    omitted: usize,
    /// Names already reported, so each is reported once per component.
    reported: HashSet<String>,
}

/// At most this many characters of an expression are quoted in an error.
const MAX_QUOTED_EXPRESSION: usize = 200;

/// `text`, cut to [`MAX_QUOTED_EXPRESSION`] characters (never inside one).
fn quote_expression(text: &str) -> String {
    match text.char_indices().nth(MAX_QUOTED_EXPRESSION) {
        Some((cut, _)) => format!("{}…", &text[..cut]),
        None => text.to_string(),
    }
}

impl<'a> CalleeScope<'a> {
    fn new(
        pkg: &'a str,
        comp: &'a str,
        slots: &[mosmodel_compiler::SlotDecl],
        child_mount: Option<&'a str>,
        nested: &'a NestedInterfaces,
    ) -> Self {
        // Both spellings of every slot, built once: lookups are per name, and
        // a layout can hold thousands of names.
        let mut by_name = HashMap::with_capacity(slots.len() * 2);
        for slot in slots {
            by_name.insert(slot.name.clone(), slot.name.clone());
            by_name.insert(to_camel_case_first_lower(&slot.name), slot.name.clone());
        }
        Self {
            pkg,
            comp,
            by_name,
            child_mount,
            nested,
            errors: Vec::new(),
            omitted: 0,
            reported: HashSet::new(),
        }
    }

    /// The declared slot `name` refers to, matching the kebab-case name or
    /// its camelCase form (`selected-index` or `selectedIndex`).
    fn slot_named(&self, name: &str) -> Option<String> {
        self.by_name
            .get(name)
            .or_else(|| self.by_name.get(&to_camel_case_first_lower(name)))
            .cloned()
    }

    fn report(&mut self, error: LayoutResolveError) {
        if self.errors.len() < MAX_REPORTED_ERRORS {
            self.errors.push(error.bounded());
        } else {
            self.omitted = self.omitted.saturating_add(1);
        }
    }

    fn mount_read(&mut self, slot: &str) {
        if self.reported.insert(format!("slot:{slot}")) {
            let error = LayoutResolveError::ChildMountSlotReferenced {
                package: self.pkg.to_string(),
                component: self.comp.to_string(),
                slot: slot.to_string(),
            };
            self.report(error);
        }
    }

    fn undeclared(&mut self, name: &str, expression: &str) {
        if self.reported.insert(name.to_string()) {
            let error = LayoutResolveError::UndeclaredExpressionIdentifier {
                package: self.pkg.to_string(),
                component: self.comp.to_string(),
                identifier: name.to_string(),
                expression: quote_expression(expression),
            };
            self.report(error);
        }
    }

    fn visit(&mut self, node: &mut LayoutNode, loops: &mut HashSet<String>) {
        let is_mount = node.is_child_slot_mount();
        let target = self.nested.target(node);
        let tag = node.tag.clone();
        for prop in &mut node.props {
            match &prop.value {
                // The mount's own `slot: <name>` is the one legal read.
                LayoutPropValue::SlotRef(_) if is_mount => {}
                LayoutPropValue::SlotRef(name) if Some(name.as_str()) == self.child_mount => {
                    let name = name.clone();
                    self.mount_read(&name)
                }
                LayoutPropValue::Expr(text) => {
                    let text = text.clone();
                    self.visit_expression(&text, loops)
                }
                LayoutPropValue::Keyword(word) => {
                    let literal =
                        is_bare_literal(&tag, target.as_ref(), &prop.name, word, self.nested);
                    if literal || loops.contains(word) {
                        continue;
                    }
                    let word = word.clone();
                    match self.slot_named(&word) {
                        Some(slot) if Some(slot.as_str()) == self.child_mount => {
                            self.mount_read(&slot)
                        }
                        // The component's own slot: make it a reference that
                        // substitution binds, as `slot: <name>` would be.
                        Some(slot) => prop.value = LayoutPropValue::SlotRef(slot),
                        None => {
                            let written = format!("{}: {word}", prop.name);
                            self.undeclared(&word, &written)
                        }
                    }
                }
                _ => {}
            }
        }
        let added = bind_loop(node, loops);
        for child in &mut node.children {
            self.visit(child, loops);
        }
        unbind_loop(loops, added);
    }

    fn visit_expression(&mut self, text: &str, loops: &HashSet<String>) {
        for piece in expression_pieces(text) {
            let ExprPiece::Name(name, role) = piece else {
                continue;
            };
            let slot = match role {
                NameRole::Member | NameRole::RefKeyword => continue,
                // `emit:` inside an expression is validated by the emitters
                // that accept it; it is not a value a consumer could supply.
                NameRole::EmitRef => continue,
                NameRole::Bare if name == "true" || name == "false" => continue,
                NameRole::Bare if loops.contains(name) => continue,
                NameRole::SlotRef | NameRole::Bare => self.slot_named(name),
            };
            match slot {
                Some(slot) if Some(slot.as_str()) == self.child_mount => self.mount_read(&slot),
                Some(_) => {}
                None => self.undeclared(name, text),
            }
        }
    }
}

fn layout_prop_value_as_expression(value: &LayoutPropValue) -> String {
    match value {
        LayoutPropValue::SlotRef(name) => to_camel_case_first_lower(name),
        LayoutPropValue::EmitRef(name) => to_camel_case_first_lower(name),
        LayoutPropValue::Keyword(name) => to_camel_case_first_lower(name),
        LayoutPropValue::Number(n) => n.to_string(),
        LayoutPropValue::String(s) => js_string_literal(s),
        LayoutPropValue::Expr(text) => format!("( {text} )"),
    }
}

/// `js_string_literal(value).len()`, without building it.
fn js_string_literal_len(value: &str) -> usize {
    let escapes = value
        .bytes()
        .filter(|b| matches!(b, b'\\' | b'"' | b'\n' | b'\r' | b'\t'))
        .count();
    value.len().saturating_add(escapes).saturating_add(2)
}

fn js_string_literal(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => out.push(ch),
        }
    }
    out.push('"');
    out
}

fn is_identifier_start(b: u8) -> bool {
    b == b'_' || b.is_ascii_alphabetic()
}

fn is_identifier_continue(b: u8) -> bool {
    is_identifier_start(b) || b.is_ascii_digit()
}

fn to_camel_case_first_lower(s: &str) -> String {
    let mut out = String::new();
    let mut cap_next = false;
    let mut first = true;
    for ch in s.chars() {
        if ch == '-' {
            cap_next = true;
            continue;
        }
        if first {
            out.push(ch.to_ascii_lowercase());
            first = false;
        } else if cap_next {
            out.push(ch.to_ascii_uppercase());
            cap_next = false;
        } else {
            out.push(ch);
        }
    }
    out
}

/// How many nodes in `node`'s subtree [`qualify_local_refs`] will qualify:
/// unqualified tags that name one of the package's own exports. The same
/// test, so the charge and the write agree.
fn local_ref_count(node: &LayoutNode, pkg_exports: &HashSet<String>) -> usize {
    let own = usize::from(node.package_ref().is_none() && pkg_exports.contains(&node.tag));
    node.children.iter().fold(own, |count, child| {
        count.saturating_add(local_ref_count(child, pkg_exports))
    })
}

/// How many part names a repeat mount of `root` renames: every named node
/// below it, and `root` itself unless the caller named it.
fn renamed_part_count(root: &LayoutNode, caller_named_root: bool) -> usize {
    fn named(node: &LayoutNode) -> usize {
        node.children
            .iter()
            .fold(usize::from(node.part_name.is_some()), |count, child| {
                count.saturating_add(named(child))
            })
    }
    let own = usize::from(!caller_named_root && root.part_name.is_some());
    root.children
        .iter()
        .fold(own, |count, child| count.saturating_add(named(child)))
}

fn qualify_local_refs(node: &mut LayoutNode, pkg: &str, pkg_exports: &HashSet<String>) {
    if node.package_ref().is_none() && pkg_exports.contains(&node.tag) {
        node.tag = format!("pkg::{}::{}", pkg, node.tag);
    }
    for child in &mut node.children {
        qualify_local_refs(child, pkg, pkg_exports);
    }
}

/// Refuse `attempted` if it resolves outside `canon_root` or to nothing.
/// A file that is simply absent passes: reading it reports it missing.
fn verify_inside_package(
    pkg: &str,
    comp: &str,
    attempted: &Path,
    canon_root: &Path,
) -> Result<(), LayoutResolveError> {
    match resolve_inside(attempted, canon_root) {
        Ok(_) => Ok(()),
        Err(Unread::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(unread) => Err(source_refusal(pkg, comp, attempted, unread)),
    }
}

/// Return the first still-qualified package reference tag in `root`, if any.
pub fn first_qualified_tag(root: &LayoutNode) -> Option<&str> {
    if root.package_ref().is_some() {
        return Some(&root.tag);
    }
    for child in &root.children {
        if let Some(tag) = first_qualified_tag(child) {
            return Some(tag);
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    /// The check of the opened file is what stops a file swapped after the
    /// path was checked (#22496). Each case hands `read_opened` a file that
    /// differs from what `before` described.
    #[test]
    fn an_opened_file_that_changed_since_its_check_is_refused() {
        let tmp = TempDir::new().unwrap();
        let small = tmp.path().join("small");
        let other = tmp.path().join("other");
        let big = tmp.path().join("big");
        fs::write(&small, "x").unwrap();
        fs::write(&other, "y").unwrap();
        fs::write(&big, "z".repeat(100)).unwrap();
        let before = fs::metadata(&small).unwrap();
        let refused = |file: &Path, max: u64| match read_opened(
            &small,
            &before,
            fs::File::open(file).unwrap(),
            max,
        ) {
            Err(Unread::Refused(detail)) => detail,
            Ok(text) => panic!("read {text:?}"),
            Err(_) => panic!("expected a refusal"),
        };
        // Swapped for a bigger file: refused by size, whatever the platform.
        assert!(refused(&big, 10).contains("larger than the 10-byte limit"));
        // Swapped for another file of a legal size: refused on Unix.
        if cfg!(unix) {
            assert!(refused(&other, 10).contains("changed while it was being opened"));
        }
        // Control: the file that was checked is read.
        let read = read_opened(&small, &before, fs::File::open(&small).unwrap(), 10);
        assert_eq!(read.ok().as_deref(), Some("x"));
    }

    /// The three checks the #22496 review added, each without a race.
    /// `read_bounded` is handed a link where a file was checked to be
    /// (finding 1), and the open is handed a link and a FIFO directly
    /// (findings 1 and 3). Before the fix the first read the link's target,
    /// the second followed it, and the third blocked for ever.
    #[cfg(unix)]
    #[test]
    fn a_link_or_a_fifo_where_a_file_was_checked_is_refused() {
        use std::os::unix::fs::symlink;
        let tmp = TempDir::new().unwrap();
        let target = tmp.path().join("target");
        let link = tmp.path().join("link");
        let fifo = tmp.path().join("fifo");
        fs::write(&target, "outside").unwrap();
        symlink(&target, &link).unwrap();
        let made = std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap();
        assert!(made.success());

        // 1. A link is seen as a link, not as what it points to.
        match read_bounded(&link, 100) {
            Err(Unread::Refused(detail)) => assert!(detail.contains("not a regular file")),
            Ok(text) => panic!("followed the link and read {text:?}"),
            Err(_) => panic!("expected a refusal"),
        }
        // 1. The open itself does not follow a link.
        assert!(open_unfollowed(&link).is_err(), "the open followed a link");
        // 1. A file checked by `lstat`, then a link opened in its place:
        //    a different file, refused.
        let before = fs::symlink_metadata(&link).unwrap();
        let opened = fs::File::open(&target).unwrap();
        assert!(matches!(
            read_opened(&link, &before, opened, 100),
            Err(Unread::Refused(_))
        ));
        // 3. Opening a FIFO returns at once, and the handle is refused.
        let (done, outcome) = std::sync::mpsc::channel();
        let opening = fifo.clone();
        std::thread::spawn(move || {
            let _ = done.send(open_unfollowed(&opening).map(|file| file.metadata()));
        });
        let metadata = outcome
            .recv_timeout(std::time::Duration::from_secs(20))
            .expect("opening a FIFO blocked")
            .expect("a FIFO opens without blocking")
            .unwrap();
        assert!(matches!(
            check_regular(&fifo, &metadata, 100),
            Err(Unread::Refused(_))
        ));
        // Control: a regular file opens and reads.
        assert_eq!(read_bounded(&target, 100).ok().as_deref(), Some("outside"));
    }

    // ── The open-flag table ─────────────────────────────────────────────
    //
    // The numbers are typed by hand and only the host's own can be tried
    // against a kernel. So every platform's numbers are pinned here a
    // second time, independently of the table: a slip in either one shows
    // as a disagreement, on any host. No file, clock or process is used.

    /// `(target_os, target_arch, O_NOFOLLOW, O_NONBLOCK, O_NOCTTY)`, one
    /// line per supported target, in the hexadecimal `libc` mostly uses.
    const PINNED: &[(&str, &str, i32, i32, i32)] = &[
        ("linux", "x86_64", 0x20000, 0x800, 0x100),
        ("linux", "x86", 0x20000, 0x800, 0x100),
        ("linux", "riscv64", 0x20000, 0x800, 0x100),
        ("linux", "s390x", 0x20000, 0x800, 0x100),
        ("linux", "loongarch64", 0x20000, 0x800, 0x100),
        ("linux", "aarch64", 0x8000, 0x800, 0x100),
        ("linux", "arm", 0x8000, 0x800, 0x100),
        ("linux", "powerpc", 0x8000, 0x800, 0x100),
        ("linux", "powerpc64", 0x8000, 0x800, 0x100),
        ("android", "x86_64", 0x20000, 0x800, 0x100),
        ("android", "x86", 0x20000, 0x800, 0x100),
        ("android", "riscv64", 0x20000, 0x800, 0x100),
        ("android", "aarch64", 0x8000, 0x800, 0x100),
        ("android", "arm", 0x8000, 0x800, 0x100),
        ("macos", "x86_64", 0x100, 0x4, 0x20000),
        ("macos", "aarch64", 0x100, 0x4, 0x20000),
        ("ios", "x86_64", 0x100, 0x4, 0x20000),
        ("ios", "x86", 0x100, 0x4, 0x20000),
        ("ios", "aarch64", 0x100, 0x4, 0x20000),
        ("ios", "arm", 0x100, 0x4, 0x20000),
        ("tvos", "x86_64", 0x100, 0x4, 0x20000),
        ("tvos", "aarch64", 0x100, 0x4, 0x20000),
        ("watchos", "x86_64", 0x100, 0x4, 0x20000),
        ("watchos", "x86", 0x100, 0x4, 0x20000),
        ("watchos", "aarch64", 0x100, 0x4, 0x20000),
        ("watchos", "arm", 0x100, 0x4, 0x20000),
        ("visionos", "aarch64", 0x100, 0x4, 0x20000),
    ];

    type FlagRows<'a> = &'a [(&'a str, &'a [&'a str], OpenFlags)];

    /// What `rows` says for one target.
    fn row_for(rows: FlagRows<'_>, os: &str, arch: &str) -> Option<OpenFlags> {
        rows.iter()
            .find(|(row_os, arches, _)| *row_os == os && arches.contains(&arch))
            .map(|(_, _, flags)| *flags)
    }

    /// Every operating system and architecture name asked about: the ones
    /// with flags and the ones that must not have any.
    const EVERY_OS: &[&str] = &[
        "linux",
        "android",
        "macos",
        "ios",
        "tvos",
        "watchos",
        "visionos",
        "windows",
        "freebsd",
        "netbsd",
        "openbsd",
        "dragonfly",
        "illumos",
        "solaris",
        "haiku",
        "fuchsia",
        "redox",
        "emscripten",
        "wasi",
        "none",
    ];
    const EVERY_ARCH: &[&str] = &[
        "x86_64",
        "x86",
        "aarch64",
        "arm",
        "riscv64",
        "riscv32",
        "powerpc",
        "powerpc64",
        "s390x",
        "loongarch64",
        "mips",
        "mips64",
        "sparc",
        "sparc64",
        "m68k",
        "hexagon",
        "csky",
        "wasm32",
    ];

    /// Every `(os, arch)` where `rows` and [`PINNED`] differ. The domain is
    /// finite, so this is exhaustive: a missing row, an extra one and a
    /// wrong number are all found.
    fn disagreements(rows: FlagRows<'_>) -> Vec<String> {
        let mut found = Vec::new();
        for os in EVERY_OS {
            for arch in EVERY_ARCH {
                let pinned =
                    PINNED
                        .iter()
                        .find(|p| p.0 == *os && p.1 == *arch)
                        .map(|p| OpenFlags {
                            nofollow: p.2,
                            nonblock: p.3,
                            noctty: p.4,
                        });
                let table = row_for(rows, os, arch);
                if table != pinned {
                    found.push(format!("{os}/{arch}: table {table:?}, pinned {pinned:?}"));
                }
            }
        }
        found
    }

    #[test]
    fn every_targets_open_flags_are_the_pinned_ones() {
        assert_eq!(disagreements(OPEN_FLAG_ROWS), Vec::<String>::new());
        // Each pinned name is one the sweep above asks about.
        for p in PINNED {
            assert!(EVERY_OS.contains(&p.0) && EVERY_ARCH.contains(&p.1));
        }
        // No target is named twice (two `cfg` arms would then collide, but
        // only when compiling for that target).
        let mut seen = std::collections::BTreeSet::new();
        for (os, arches, _) in OPEN_FLAG_ROWS {
            for arch in *arches {
                assert!(seen.insert((*os, *arch)), "{os}/{arch} has two rows");
            }
        }
        assert_eq!(seen.len(), PINNED.len());
    }

    /// Negative control for the test above: a corrupted copy of the table
    /// is reported, whichever row and whichever number is corrupted.
    #[test]
    fn a_corrupted_open_flag_table_is_reported() {
        for row in 0..OPEN_FLAG_ROWS.len() {
            for field in 0..3 {
                let mut rows = OPEN_FLAG_ROWS.to_vec();
                let flags = &mut rows[row].2;
                match field {
                    0 => flags.nofollow ^= 1,
                    1 => flags.nonblock ^= 1,
                    _ => flags.noctty ^= 1,
                }
                assert_eq!(disagreements(&rows).len(), rows[row].1.len());
            }
            let mut rows = OPEN_FLAG_ROWS.to_vec();
            rows.remove(row);
            assert!(!disagreements(&rows).is_empty(), "a lost row went unseen");
        }
    }

    /// `OPEN_FLAGS` is chosen by `cfg`; std describes the host separately,
    /// in `env::consts`. The arm compiled here is the table's entry for
    /// that description.
    #[test]
    fn the_hosts_open_flags_are_its_table_entry() {
        use std::env::consts::{ARCH, OS};
        assert_eq!(OPEN_FLAGS, row_for(OPEN_FLAG_ROWS, OS, ARCH), "{OS}/{ARCH}");
    }

    /// The flag numbers in [`OpenFlags`] are typed by hand, and a wrong
    /// one sets another flag without any error. So each is proved by what
    /// the kernel does with it, on the platform running the test. Set
    /// `nofollow` to 0 and the link is followed; set `nonblock` to 0 and
    /// the FIFO open never returns. (`noctty` has no observable effect
    /// without a new session and a terminal, which need more than std: it
    /// rests on the header alone.)
    #[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
    #[test]
    fn the_open_flags_do_on_this_kernel_what_they_are_named_for() {
        use std::io::Read;
        use std::os::unix::fs::symlink;
        // Asked of the table, not of `OPEN_FLAGS`: a host that has a row
        // but lost its `cfg` arm must fail below, not skip.
        let (os, arch) = (std::env::consts::OS, std::env::consts::ARCH);
        if row_for(OPEN_FLAG_ROWS, os, arch).is_none() {
            eprintln!("not run: no open flags are known for {os}/{arch}");
            return;
        }
        // `ELOOP`: Linux `asm-generic/errno.h`, XNU `bsd/sys/errno.h`.
        const ELOOP: i32 = if cfg!(target_vendor = "apple") {
            62
        } else {
            40
        };

        let tmp = TempDir::new().unwrap();
        let target = tmp.path().join("target");
        let link = tmp.path().join("link");
        let fifo = tmp.path().join("fifo");
        fs::write(&target, "text").unwrap();
        symlink(&target, &link).unwrap();
        assert!(std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap()
            .success());

        let refused = open_unfollowed(&link).expect_err("the open followed a link");
        assert_eq!(refused.raw_os_error(), Some(ELOOP), "{refused}");

        // A FIFO with no writer. On a thread, so that a blocking open is a
        // failure and not a hang.
        let (done, outcome) = std::sync::mpsc::channel();
        let opening = fifo.clone();
        std::thread::spawn(move || {
            let _ = done.send(open_unfollowed(&opening).map(drop));
        });
        outcome
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("opening a FIFO with no writer blocked")
            .expect("a FIFO opens without blocking");

        let mut text = String::new();
        open_unfollowed(&target)
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        assert_eq!(text, "text");
    }

    /// `O_CLOEXEC` is left to std; this is the check that std does set it,
    /// with our flags and without. The kernel prints a handle's flags, in
    /// octal, in `/proc/self/fdinfo`; `O_CLOEXEC` is `0o2000000` in
    /// `asm-generic/fcntl.h`, which every architecture here uses.
    #[cfg(all(
        any(target_os = "linux", target_os = "android"),
        any(
            target_arch = "x86_64",
            target_arch = "x86",
            target_arch = "riscv64",
            target_arch = "aarch64",
            target_arch = "arm",
            target_arch = "powerpc",
            target_arch = "powerpc64",
            target_arch = "s390x",
            target_arch = "loongarch64"
        )
    ))]
    #[test]
    fn std_opens_close_on_exec() {
        let tmp = TempDir::new().unwrap();
        // Canonical, to compare with what `/proc` says a handle is open on.
        let path = fs::canonicalize(tmp.path()).unwrap().join("file");
        fs::write(&path, "x").unwrap();
        for flags in [OPEN_FLAGS, None] {
            let _file = open_with(&path, flags).unwrap();
            // This handle's number: the one entry of `/proc/self/fd` that
            // links to the file, which no other test knows of.
            let number = fs::read_dir("/proc/self/fd")
                .unwrap()
                .filter_map(Result::ok)
                .find(|entry| fs::read_link(entry.path()).is_ok_and(|to| to == path))
                .expect("the open handle is listed")
                .file_name();
            let info = fs::read_to_string(Path::new("/proc/self/fdinfo").join(number)).unwrap();
            let octal = info
                .lines()
                .find_map(|line| line.strip_prefix("flags:"))
                .expect("fdinfo has a flags line");
            let bits = u32::from_str_radix(octal.trim(), 8).unwrap();
            assert_ne!(bits & 0o2000000, 0, "no O_CLOEXEC in {bits:o}");
        }
    }

    /// The open used where no flag values are known: a plain read-only
    /// open. It reads a file, reports a missing one, and, as documented on
    /// [`open_unfollowed`], follows a link. The handle check is then what
    /// refuses the link.
    #[test]
    fn the_open_without_flags_reads_and_leaves_refusal_to_the_handle_check() {
        let tmp = TempDir::new().unwrap();
        let target = tmp.path().join("target");
        fs::write(&target, "text").unwrap();
        let before = fs::symlink_metadata(&target).unwrap();
        let file = open_with(&target, None).unwrap();
        let read = read_opened(&target, &before, file, 100);
        assert_eq!(read.ok().as_deref(), Some("text"));
        assert_eq!(
            open_with(&tmp.path().join("absent"), None)
                .unwrap_err()
                .kind(),
            std::io::ErrorKind::NotFound
        );
        #[cfg(unix)]
        {
            let link = tmp.path().join("link");
            std::os::unix::fs::symlink(&target, &link).unwrap();
            let checked = fs::symlink_metadata(&link).unwrap();
            let file = open_with(&link, None).expect("a plain open follows the link");
            assert!(matches!(
                read_opened(&link, &checked, file, 100),
                Err(Unread::Refused(_))
            ));
        }
    }

    /// Where a link leads decides `Escaped` or missing, and the answer for
    /// a link out does not depend on whether its target exists.
    #[cfg(unix)]
    #[test]
    fn resolve_inside_tells_only_inside_from_not() {
        use std::os::unix::fs::symlink;
        let tmp = TempDir::new().unwrap();
        let root = tmp.path().join("pkg");
        fs::create_dir_all(root.join("src")).unwrap();
        fs::create_dir_all(root.join("real-src")).unwrap();
        fs::write(tmp.path().join("there"), "x").unwrap();
        let root = fs::canonicalize(&root).unwrap();
        let escaped = |path: &Path| matches!(resolve_inside(path, &root), Err(Unread::Escaped));
        let missing = |path: &Path| {
            matches!(resolve_inside(path, &root),
                Err(Unread::Io(e)) if e.kind() == std::io::ErrorKind::NotFound)
        };
        symlink(tmp.path().join("there"), root.join("src/out")).unwrap();
        symlink(tmp.path().join("not-there"), root.join("src/nothing")).unwrap();
        symlink(root.join("src/absent"), root.join("src/inside-nothing")).unwrap();
        symlink(tmp.path(), root.join("out-dir")).unwrap();
        symlink(root.join("real-src"), root.join("in-dir")).unwrap();
        assert!(escaped(&root.join("src/out")));
        assert!(escaped(&root.join("src/nothing")));
        // A link to nothing is refused wherever it points.
        assert!(escaped(&root.join("src/inside-nothing")));
        // Through a directory link out: escaped whether the file exists.
        assert!(escaped(&root.join("out-dir/there")));
        assert!(escaped(&root.join("out-dir/not-there")));
        // Through a directory link that stays inside: only missing.
        assert!(missing(&root.join("in-dir/absent")));
        // No link at all: missing.
        assert!(missing(&root.join("src/absent")));
        // Control: a plain file inside resolves.
        fs::write(root.join("src/C.mll"), "x").unwrap();
        assert!(resolve_inside(&root.join("src/C.mll"), &root).is_ok());
    }

    /// The source read checks containment itself (#22496), not only
    /// `component_paths` before it: a file can be swapped for a link
    /// between the two. Called directly, so the earlier check is not there.
    #[cfg(unix)]
    #[test]
    fn a_source_read_refuses_a_link_out_of_its_package_by_itself() {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path().join("pkg");
        fs::create_dir_all(root.join("src")).unwrap();
        fs::write(tmp.path().join("outside.mll"), "layout C { Box }").unwrap();
        std::os::unix::fs::symlink(tmp.path().join("outside.mll"), root.join("src/C.mll")).unwrap();
        let root = fs::canonicalize(&root).unwrap();
        let path = root.join("src/C.mll");
        assert!(matches!(
            read_component_source("p", "C", &path, &root),
            Err(LayoutResolveError::SymlinkEscape { .. })
        ));
        // Control: an in-package file is read.
        fs::remove_file(&path).unwrap();
        fs::write(&path, "layout C { Box }").unwrap();
        assert!(read_component_source("p", "C", &path, &root).is_ok());
    }

    /// `printed_len` counts exactly what `Display` writes, for the edges
    /// of `f64`: the longest (the smallest subnormal, negated: 327), the
    /// largest, zero, and the non-finite values (#22377).
    #[test]
    fn printed_len_is_display_length() {
        let edges = [
            0.0,
            -0.0,
            7.0,
            0.1,
            1e17,
            f64::MAX,
            -f64::MAX,
            f64::MIN_POSITIVE,
            -f64::MIN_POSITIVE,
            5e-324,
            -5e-324,
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
        ];
        for number in edges {
            assert_eq!(printed_len(number), number.to_string().len(), "{number}");
        }
        assert_eq!(printed_len(-5e-324), 327);
        assert_eq!(printed_len(f64::MAX), 309);
    }

    // -- #22354: what an error holds and prints --------------------------

    #[test]
    fn a_detail_is_cut_exactly_past_the_cap_and_on_a_character_boundary() {
        let at = "d".repeat(MAX_ERROR_DETAIL_BYTES);
        assert_eq!(bounded_detail(at.clone()), at);
        let past = format!("{at}e");
        let cut = bounded_detail(past);
        assert_eq!(cut, format!("{at}… (1 bytes omitted)"));
        // A 3-byte character straddling the cap is dropped whole.
        let straddling = format!("{}€tail", "d".repeat(MAX_ERROR_DETAIL_BYTES - 1));
        let cut = bounded_detail(straddling);
        assert!(cut.starts_with(&"d".repeat(MAX_ERROR_DETAIL_BYTES - 1)));
        assert!(cut.ends_with("… (7 bytes omitted)"), "{cut}");
        assert_eq!(prefix("€", 2), "");
    }

    #[test]
    fn build_time_errors_print_a_package_s_text_escaped_and_bounded() {
        let hostile = format!("X\u{1b}[2J\n\u{202E}{}", "a".repeat(10_000));
        let bad = ResolveError::BadDependencyManifest {
            package: "mosaic-pkg-x".into(),
            error: hostile.clone(),
        }
        .to_string();
        let io = ResolveError::Io(hostile).to_string();
        for text in [&bad, &io] {
            assert!(
                !text.chars().any(|c| c.is_control() || is_bidi_control(c)),
                "{text:.200}"
            );
            assert!(text.contains(r"\u{1b}[2J\u{a}\u{202e}"), "{text:.200}");
        }
        assert!(bad.len() < MAX_ERROR_DETAIL_BYTES + 200, "{}", bad.len());
        assert!(bad.contains("bytes omitted"));
    }
    use std::fs;
    use tempfile::TempDir;

    // ---- tiny test helpers ----

    /// Write a `mosaic-package.toml` into `dir` with the given fields.
    fn write_manifest(dir: &Path, name: &str, exports: &[&str], deps: &[(&str, &str)]) {
        write_versioned_manifest(dir, name, "0.1.0", exports, deps);
    }

    /// [`write_manifest`] with an explicit `[package].version`.
    fn write_versioned_manifest(
        dir: &Path,
        name: &str,
        version: &str,
        exports: &[&str],
        deps: &[(&str, &str)],
    ) {
        let deps_block: String = deps
            .iter()
            .map(|(k, v)| format!("{k} = \"{v}\"\n"))
            .collect();
        let exports_list = exports
            .iter()
            .map(|e| format!("\"{e}\""))
            .collect::<Vec<_>>()
            .join(", ");
        let toml = format!(
            r#"
[package]
name = "{name}"
version = "{version}"
description = "test package"
license = "MIT"

[components]
exports = [{exports_list}]

[dependencies]
{deps_block}
[kernel]
version = "1"
"#
        );
        fs::write(dir.join("mosaic-package.toml"), toml).unwrap();
    }

    /// Create a package directory at `parent/dirname` with a manifest,
    /// returning its path.
    fn make_pkg(parent: &Path, dirname: &str, manifest_name: &str, exports: &[&str]) -> PathBuf {
        let path = parent.join(dirname);
        fs::create_dir_all(&path).unwrap();
        write_manifest(&path, manifest_name, exports, &[]);
        path
    }

    fn write_component(pkg_root: &Path, name: &str, mil: &str, mll: &str) {
        let src = pkg_root.join("src");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join(format!("{name}.mil")), mil).unwrap();
        fs::write(src.join(format!("{name}.mll")), mll).unwrap();
    }

    fn consumer_layout(source: &str) -> LayoutDef {
        let ast = moslayout_compiler::parse_layout(source).expect("parse layout");
        moslayout_compiler::analyze(&ast).expect("analyze layout")
    }

    fn tree_contains_child_mount(node: &LayoutNode) -> bool {
        node.is_child_slot_mount() || node.children.iter().any(tree_contains_child_mount)
    }

    // ---- Test 1: empty package, no manifest, no deps ----

    #[test]
    fn empty_package_no_manifest_kernel_only() {
        let tmp = TempDir::new().unwrap();
        // No manifest written — package_root is just an empty dir.
        let r = build(tmp.path(), &[]).expect("manifest-less must succeed");
        assert!(matches!(r.resolve("Box"), Some(Resolution::Kernel)));
        assert!(matches!(r.resolve("HostScroll"), Some(Resolution::Kernel)));
        assert!(r.resolve("Grid").is_none());
        assert_eq!(r.component_count(), 0);
    }

    // ---- Test 2: manifest with no dependencies ----

    #[test]
    fn manifest_no_dependencies() {
        let tmp = TempDir::new().unwrap();
        write_manifest(tmp.path(), "mosaic-pkg-user", &[], &[]);
        let r = build(tmp.path(), &[]).expect("no-deps must succeed");
        assert!(matches!(r.resolve("Row"), Some(Resolution::Kernel)));
        assert!(r.resolve("Whatever").is_none());
        assert_eq!(r.component_count(), 0);
    }

    // ---- Test 3: single dep, one export ----

    #[test]
    fn single_dep_one_export() {
        let tmp = TempDir::new().unwrap();
        let pkgs = tmp.path().join("packages");
        fs::create_dir_all(&pkgs).unwrap();
        make_pkg(&pkgs, "mosaic-pkg-grid", "mosaic-pkg-grid", &["Grid"]);

        let user = tmp.path().join("user");
        fs::create_dir_all(&user).unwrap();
        write_manifest(
            &user,
            "mosaic-pkg-user",
            &[],
            &[("mosaic-pkg-grid", "0.1.0")],
        );

        let r = build(&user, std::slice::from_ref(&pkgs)).expect("build ok");
        match r.resolve("Grid") {
            Some(Resolution::Component {
                package, component, ..
            }) => {
                assert_eq!(package, "mosaic-pkg-grid");
                assert_eq!(component, "Grid");
            }
            other => panic!("expected Component, got {other:?}"),
        }
    }

    // ---- Test 4: dep with multiple exports ----

    #[test]
    fn dep_multiple_exports() {
        let tmp = TempDir::new().unwrap();
        let pkgs = tmp.path().join("packages");
        fs::create_dir_all(&pkgs).unwrap();
        make_pkg(
            &pkgs,
            "mosaic-pkg-grid",
            "mosaic-pkg-grid",
            &["Grid", "Cell", "ColumnDef"],
        );

        let user = tmp.path().join("user");
        fs::create_dir_all(&user).unwrap();
        write_manifest(
            &user,
            "mosaic-pkg-user",
            &[],
            &[("mosaic-pkg-grid", "0.1.0")],
        );

        let r = build(&user, &[pkgs]).expect("build ok");
        assert!(r.knows("Grid"));
        assert!(r.knows("Cell"));
        assert!(r.knows("ColumnDef"));
        assert_eq!(r.component_count(), 3);
    }

    // ---- Test 5: two deps, no collision ----

    #[test]
    fn two_deps_no_collision() {
        let tmp = TempDir::new().unwrap();
        let pkgs = tmp.path().join("packages");
        fs::create_dir_all(&pkgs).unwrap();
        make_pkg(&pkgs, "mosaic-pkg-grid", "mosaic-pkg-grid", &["Grid"]);
        make_pkg(
            &pkgs,
            "mosaic-pkg-tabs",
            "mosaic-pkg-tabs",
            &["Tabs", "Tab"],
        );

        let user = tmp.path().join("user");
        fs::create_dir_all(&user).unwrap();
        write_manifest(
            &user,
            "mosaic-pkg-user",
            &[],
            &[("mosaic-pkg-grid", "0.1.0"), ("mosaic-pkg-tabs", "0.1.0")],
        );

        let r = build(&user, &[pkgs]).expect("build ok");
        assert!(r.knows("Grid"));
        assert!(r.knows("Tabs"));
        assert!(r.knows("Tab"));
        assert_eq!(r.component_count(), 3);
    }

    // ---- Test 6: two deps with colliding exports ----

    #[test]
    fn duplicate_export_errors() {
        let tmp = TempDir::new().unwrap();
        let pkgs = tmp.path().join("packages");
        fs::create_dir_all(&pkgs).unwrap();
        make_pkg(&pkgs, "mosaic-pkg-grid", "mosaic-pkg-grid", &["Grid"]);
        make_pkg(&pkgs, "mosaic-pkg-other", "mosaic-pkg-other", &["Grid"]);

        let user = tmp.path().join("user");
        fs::create_dir_all(&user).unwrap();
        write_manifest(
            &user,
            "mosaic-pkg-user",
            &[],
            &[("mosaic-pkg-grid", "0.1.0"), ("mosaic-pkg-other", "0.1.0")],
        );

        let err = build(&user, &[pkgs]).expect_err("must collide");
        match err {
            ResolveError::DuplicateExport { component, .. } => {
                assert_eq!(component, "Grid");
            }
            other => panic!("expected DuplicateExport, got {other:?}"),
        }
    }

    // ---- Test 7: dep not in any search path ----

    #[test]
    fn dependency_not_found_errors() {
        let tmp = TempDir::new().unwrap();
        let user = tmp.path().join("user");
        fs::create_dir_all(&user).unwrap();
        write_manifest(
            &user,
            "mosaic-pkg-user",
            &[],
            &[("mosaic-pkg-ghost", "0.1.0")],
        );

        // Empty search path → can't possibly find it.
        let err = build(&user, &[]).expect_err("must fail");
        assert!(
            matches!(err, ResolveError::DependencyNotFound { ref package, .. } if package == "mosaic-pkg-ghost")
        );
    }

    // ---- Test 8: dep with malformed manifest ----

    #[test]
    fn bad_dependency_manifest_errors() {
        let tmp = TempDir::new().unwrap();
        let pkgs = tmp.path().join("packages");
        let bad = pkgs.join("mosaic-pkg-bad");
        fs::create_dir_all(&bad).unwrap();
        // Write a manifest that is syntactically valid TOML but is missing
        // required fields, so the manifest parser rejects it.
        fs::write(bad.join("mosaic-package.toml"), "garbage = true\n").unwrap();

        let user = tmp.path().join("user");
        fs::create_dir_all(&user).unwrap();
        write_manifest(
            &user,
            "mosaic-pkg-user",
            &[],
            &[("mosaic-pkg-bad", "0.1.0")],
        );

        let err = build(&user, &[pkgs]).expect_err("must fail");
        assert!(
            matches!(err, ResolveError::BadDependencyManifest { ref package, .. } if package == "mosaic-pkg-bad")
        );
    }

    // ---- Test 9: Resolver::knows ----

    #[test]
    fn knows_returns_true_for_kernel_and_component_false_for_unknown() {
        let tmp = TempDir::new().unwrap();
        let pkgs = tmp.path().join("packages");
        fs::create_dir_all(&pkgs).unwrap();
        make_pkg(&pkgs, "mosaic-pkg-grid", "mosaic-pkg-grid", &["Grid"]);

        let user = tmp.path().join("user");
        fs::create_dir_all(&user).unwrap();
        write_manifest(
            &user,
            "mosaic-pkg-user",
            &[],
            &[("mosaic-pkg-grid", "0.1.0")],
        );

        let r = build(&user, &[pkgs]).expect("ok");
        assert!(r.knows("Box"));
        assert!(r.knows("Grid"));
        assert!(!r.knows("Floof"));
    }

    // ---- Test 10: resolve returns appropriate variants ----

    #[test]
    fn resolve_returns_correct_variants() {
        let tmp = TempDir::new().unwrap();
        let pkgs = tmp.path().join("packages");
        fs::create_dir_all(&pkgs).unwrap();
        make_pkg(&pkgs, "mosaic-pkg-grid", "mosaic-pkg-grid", &["Grid"]);

        let user = tmp.path().join("user");
        fs::create_dir_all(&user).unwrap();
        write_manifest(
            &user,
            "mosaic-pkg-user",
            &[],
            &[("mosaic-pkg-grid", "0.1.0")],
        );

        let r = build(&user, &[pkgs]).expect("ok");

        // Kernel:
        assert!(matches!(r.resolve("If"), Some(Resolution::Kernel)));
        // Component:
        assert!(matches!(
            r.resolve("Grid"),
            Some(Resolution::Component { .. })
        ));
        // Unknown:
        assert!(r.resolve("ZZZ").is_none());
    }

    // ---- Test 11: kernel set contains all UI29 §2.1 primitives ----

    #[test]
    fn kernel_set_covers_ui29_section_2_1() {
        // The twenty-nine primitives — fifteen from UI29 §2.1, plus
        // HostDialog added in UI29-1 (#3846), plus HostCheckbox and
        // HostRadio added in UI29-2 (#3978), plus HostLink,
        // HostTooltip, and HostNumberInput added in UI29-4, plus the
        // five UI31 HostTable structural sub-tags (HostTableColGroup,
        // HostTableHead, HostTableBody, HostTableFoot, Col), plus the
        // typed HostSurface native composition boundary, plus the
        // UI29-3 HostSlider range-input primitive, plus the UI38
        // HostSwitch on/off primitive.
        let expected_29 = [
            "Box",
            "Row",
            "Column",
            "Stack",
            "Text",
            "Image",
            "Spacer",
            "Divider",
            "Icon",
            "If",
            "For",
            "HostInput",
            "HostButton",
            "HostTable",
            "HostScroll",
            "HostDialog",
            "HostSurface",
            "HostCheckbox",
            "HostRadio",
            "HostLink",
            "HostTooltip",
            "HostNumberInput",
            "HostSlider",
            "HostSwitch",
            "HostTableColGroup",
            "HostTableHead",
            "HostTableBody",
            "HostTableFoot",
            "Col",
        ];
        for name in &expected_29 {
            assert!(
                KERNEL_PRIMITIVES.contains(name),
                "kernel must include `{name}`"
            );
        }
        // And `Else` because the parser treats it as its own tag.
        assert!(KERNEL_PRIMITIVES.contains(&"Else"));
        assert!(
            KERNEL_PRIMITIVES.contains(&"HostNavigationSplit"),
            "UI29-6 registered HostNavigationSplit as a kernel primitive"
        );
        // Sanity: no duplicates.
        let mut sorted: Vec<&&str> = KERNEL_PRIMITIVES.iter().collect();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), KERNEL_PRIMITIVES.len(), "no duplicates");
    }

    // ---- Test 11b: UI35 drag-and-drop family ----

    /// The kernel gained no drag primitive until UI35, which is why a board's
    /// defining gesture was inexpressible. Pinned separately from the UI29/UI31
    /// roster so a refactor that drops one of the pair is caught here, and so
    /// `resolve_tag` keeps classifying them as kernel rather than sending them
    /// down the package-reference path.
    #[test]
    fn kernel_set_covers_ui35_drag_and_drop() {
        for name in ["HostDraggable", "HostDropTarget"] {
            assert!(
                KERNEL_PRIMITIVES.contains(&name),
                "UI35 kernel must include `{name}`"
            );
        }
    }

    #[test]
    fn kernel_set_covers_host_surface() {
        assert!(KERNEL_PRIMITIVES.contains(&"HostSurface"));
    }

    #[test]
    fn kernel_set_covers_path_drawing_primitive() {
        assert!(
            KERNEL_PRIMITIVES.contains(&"Path"),
            "UI39 kernel must include `Path`"
        );
    }

    #[test]
    fn kernel_set_covers_host_progress_ring_primitive() {
        assert!(
            KERNEL_PRIMITIVES.contains(&"HostProgressRing"),
            "#13176 kernel must include `HostProgressRing`"
        );
    }

    // ---- Test 12: package_path is absolute ----

    #[test]
    fn package_path_is_absolute() {
        let tmp = TempDir::new().unwrap();
        let pkgs = tmp.path().join("packages");
        fs::create_dir_all(&pkgs).unwrap();
        make_pkg(&pkgs, "mosaic-pkg-grid", "mosaic-pkg-grid", &["Grid"]);

        let user = tmp.path().join("user");
        fs::create_dir_all(&user).unwrap();
        write_manifest(
            &user,
            "mosaic-pkg-user",
            &[],
            &[("mosaic-pkg-grid", "0.1.0")],
        );

        // Pass a *relative* search path on purpose — we want to verify
        // the resolver canonicalizes it before storing.  We do that by
        // changing into tmp and then using a relative path; if that's
        // unreliable in parallel tests, just pass the absolute path
        // and rely on canonicalize() to resolve `..` / symlinks.
        let r = build(&user, std::slice::from_ref(&pkgs)).expect("ok");
        match r.resolve("Grid") {
            Some(Resolution::Component { package_path, .. }) => {
                assert!(
                    package_path.is_absolute(),
                    "package_path must be absolute, got {package_path:?}"
                );
                // Should end with the package directory name.
                assert!(package_path.ends_with("mosaic-pkg-grid"));
            }
            other => panic!("expected Component, got {other:?}"),
        }
    }

    // ---- Extra test: dep dir without `mosaic-pkg-` prefix is also found ----

    #[test]
    fn dep_with_literal_name_match() {
        let tmp = TempDir::new().unwrap();
        let pkgs = tmp.path().join("packages");
        fs::create_dir_all(&pkgs).unwrap();
        // Directory is named exactly the same as the dep key.
        make_pkg(&pkgs, "widgets", "widgets", &["Spinner"]);

        let user = tmp.path().join("user");
        fs::create_dir_all(&user).unwrap();
        write_manifest(&user, "mosaic-pkg-user", &[], &[("widgets", "0.1.0")]);

        let r = build(&user, &[pkgs]).expect("ok");
        assert!(matches!(
            r.resolve("Spinner"),
            Some(Resolution::Component { .. })
        ));
    }

    #[test]
    fn layout_inliner_substitutes_pkg_refs_and_rewrites_bindings() {
        let tmp = TempDir::new().unwrap();
        let pkgs = tmp.path().join("packages");
        fs::create_dir_all(&pkgs).unwrap();
        let mini = make_pkg(&pkgs, "mosaic-pkg-mini", "mosaic-pkg-mini", &["Greet"]);
        write_component(
            &mini,
            "Greet",
            r#"component Greet { slot label : text ; emit onClick ; emit onFocus ; }"#,
            r#"layout Greet {
  HostButton [ greet-button ] (
    label : slot: label ,
    onClick : emit: onClick,
    onFocus : emit: onFocus
  )
}"#,
        );

        let resolver = LayoutPackageResolver::new(vec![pkgs]);
        let mut layout = consumer_layout(
            r#"layout Demo {
  pkg::mosaic-pkg-mini::Greet (
    label : slot: outer-label ,
    onClick : emit: outer-click
  )
}"#,
        );

        resolver.resolve(&mut layout).expect("layout resolves");

        assert!(first_qualified_tag(&layout.root).is_none());
        assert_eq!(layout.root.tag, "HostButton");
        assert!(!layout.root.props.iter().any(|prop| prop.name == "onFocus"));
        assert_eq!(layout.root.part_name.as_deref(), Some("greet-button"));
        assert!(
            layout.root.props.iter().any(|prop| {
                prop.name == "label"
                    && prop.value == LayoutPropValue::SlotRef("outer-label".to_string())
            }),
            "slot binding should be rewritten to the consumer slot"
        );
        assert!(
            layout.root.props.iter().any(|prop| {
                prop.name == "onClick"
                    && prop.value == LayoutPropValue::EmitRef("outer-click".to_string())
            }),
            "emit binding should be rewritten to the consumer emit"
        );
    }

    #[test]
    fn layout_inliner_applies_omitted_slot_defaults_and_callers_override_them() {
        let tmp = TempDir::new().unwrap();
        let pkgs = tmp.path().join("packages");
        fs::create_dir_all(&pkgs).unwrap();
        let mini = make_pkg(&pkgs, "mosaic-pkg-mini", "mosaic-pkg-mini", &["Input"]);
        write_component(
            &mini,
            "Input",
            r#"component Input {
  slot value : text = "" ;
  slot disabled : bool = false ;
  slot scale : number = 1 ;
}"#,
            r#"layout Input {
  HostInput (
    value: slot: value,
    disabled: slot: disabled,
    scale: slot: scale
  )
}"#,
        );

        let resolver = LayoutPackageResolver::new(vec![pkgs]);
        let mut defaults = consumer_layout(r#"layout Demo { pkg::mosaic-pkg-mini::Input }"#);
        resolver.resolve(&mut defaults).expect("defaults resolve");
        assert_eq!(
            defaults.root.props,
            vec![
                LayoutProp {
                    name: "value".to_string(),
                    value: LayoutPropValue::String(String::new()),
                },
                LayoutProp {
                    name: "disabled".to_string(),
                    value: LayoutPropValue::Keyword("false".to_string()),
                },
                LayoutProp {
                    name: "scale".to_string(),
                    value: LayoutPropValue::Number(1.0),
                },
            ]
        );

        let mut overridden = consumer_layout(
            r#"layout Demo {
  pkg::mosaic-pkg-mini::Input (
    value: "hello",
    disabled: true,
    scale: 2
  )
}"#,
        );
        resolver
            .resolve(&mut overridden)
            .expect("overrides resolve");
        assert_eq!(
            overridden.root.props,
            vec![
                LayoutProp {
                    name: "value".to_string(),
                    value: LayoutPropValue::String("hello".to_string()),
                },
                LayoutProp {
                    name: "disabled".to_string(),
                    value: LayoutPropValue::Keyword("true".to_string()),
                },
                LayoutProp {
                    name: "scale".to_string(),
                    value: LayoutPropValue::Number(2.0),
                },
            ]
        );
    }

    #[test]
    fn layout_inliner_splices_default_authored_children_without_rebinding_them() {
        let tmp = TempDir::new().unwrap();
        let pkgs = tmp.path().join("packages");
        fs::create_dir_all(&pkgs).unwrap();
        let foundation = make_pkg(
            &pkgs,
            "mosaic-std-foundation",
            "mosaic-std-foundation",
            &["Surface"],
        );
        write_component(
            &foundation,
            "Surface",
            r#"component Surface {
  slot label : text ;
  slot children : list<node> ;
}"#,
            r#"layout Surface {
  Column [ surface-root ] {
    Text [ surface-label ] ( content: slot: label )
    Box [ surface-body ] { slot: children }
  }
}"#,
        );

        let resolver = LayoutPackageResolver::new(vec![pkgs]);
        let mut layout = consumer_layout(
            r#"layout App {
  pkg::mosaic-std-foundation::Surface (
    label: slot: outer-label
  ) {
    Text [ caller-title ] ( content: slot: label )
    Row [ caller-actions ] {
      HostButton ( label: "Continue" )
    }
  }
}"#,
        );

        resolver.resolve(&mut layout).expect("surface resolves");

        assert_eq!(layout.root.tag, "Column");
        assert_eq!(layout.root.part_name.as_deref(), Some("surface-root"));
        assert_eq!(layout.root.children.len(), 2);
        assert!(layout.root.children[0].props.iter().any(|prop| {
            prop.name == "content"
                && prop.value == LayoutPropValue::SlotRef("outer-label".to_string())
        }));

        let body = &layout.root.children[1];
        assert_eq!(body.tag, "Box");
        assert_eq!(body.children.len(), 2);
        assert_eq!(body.children[0].part_name.as_deref(), Some("caller-title"));
        assert!(
            body.children[0].props.iter().any(|prop| {
                prop.name == "content"
                    && prop.value == LayoutPropValue::SlotRef("label".to_string())
            }),
            "caller-owned bindings must not be rewritten in the dependency scope"
        );
        assert_eq!(
            body.children[1].part_name.as_deref(),
            Some("caller-actions")
        );
        assert!(!tree_contains_child_mount(&layout.root));
    }

    #[test]
    fn layout_inliner_removes_an_unfilled_default_child_mount() {
        let tmp = TempDir::new().unwrap();
        let pkgs = tmp.path().join("packages");
        fs::create_dir_all(&pkgs).unwrap();
        let foundation = make_pkg(
            &pkgs,
            "mosaic-std-foundation",
            "mosaic-std-foundation",
            &["Surface"],
        );
        write_component(
            &foundation,
            "Surface",
            "component Surface { slot children : list<node> ; }",
            "layout Surface { Box [ surface-root ] { slot: children } }",
        );

        let resolver = LayoutPackageResolver::new(vec![pkgs]);
        let mut layout = consumer_layout("layout App { pkg::mosaic-std-foundation::Surface }");
        resolver
            .resolve(&mut layout)
            .expect("empty surface resolves");

        assert_eq!(layout.root.tag, "Box");
        assert!(layout.root.children.is_empty());
        assert!(!tree_contains_child_mount(&layout.root));
    }

    #[test]
    fn layout_inliner_rejects_children_when_component_has_no_mount() {
        let tmp = TempDir::new().unwrap();
        let pkgs = tmp.path().join("packages");
        fs::create_dir_all(&pkgs).unwrap();
        let mini = make_pkg(&pkgs, "mosaic-pkg-mini", "mosaic-pkg-mini", &["Greet"]);
        write_component(
            &mini,
            "Greet",
            "component Greet { slot label : text ; }",
            "layout Greet { Text ( content: slot: label ) }",
        );

        let resolver = LayoutPackageResolver::new(vec![pkgs]);
        let mut layout = consumer_layout(
            r#"layout App {
  pkg::mosaic-pkg-mini::Greet ( label: "Hello" ) {
    Text ( content: "must not disappear" )
  }
}"#,
        );
        let error = resolver
            .resolve(&mut layout)
            .expect_err("inline children must never be silently discarded");
        assert!(matches!(
            error,
            LayoutResolveError::InlineChildrenNotAccepted {
                package,
                component,
                child_count: 1,
            } if package == "mosaic-pkg-mini" && component == "Greet"
        ));
    }

    #[test]
    fn layout_inliner_rewrites_expression_binding_identifiers() {
        let tmp = TempDir::new().unwrap();
        let pkgs = tmp.path().join("packages");
        fs::create_dir_all(&pkgs).unwrap();
        let mini = make_pkg(
            &pkgs,
            "mosaic-pkg-selector",
            "mosaic-pkg-selector",
            &["Selector"],
        );
        write_component(
            &mini,
            "Selector",
            r#"component Selector {
  slot selected-index : number ;
  slot label : text ;
}"#,
            r#"layout Selector {
  If ( when: selectedIndex == 0 ) {
    Text [ selected-label ] ( slot: label )
  }
}"#,
        );

        let resolver = LayoutPackageResolver::new(vec![pkgs]);
        let mut layout = consumer_layout(
            r#"layout Demo {
  pkg::mosaic-pkg-selector::Selector (
    selected-index : slot: browser-selected-index ,
    label : slot: outer-label
  )
}"#,
        );

        resolver.resolve(&mut layout).expect("layout resolves");

        assert_eq!(layout.root.tag, "If");
        assert!(
            layout.root.props.iter().any(|prop| {
                prop.name == "when"
                    && prop.value == LayoutPropValue::Expr("browserSelectedIndex == 0".to_string())
            }),
            "expression binding should be rewritten to the consumer slot: {:#?}",
            layout.root.props
        );
        assert!(
            layout.root.children[0].props.iter().any(|prop| {
                prop.name == "slot"
                    && prop.value == LayoutPropValue::SlotRef("outer-label".to_string())
            }),
            "nested direct slot binding should still be rewritten"
        );
    }

    /// #15432: a literal bool bound into a component's `If` used to leave
    /// `when: false`, which the validator rejects. The branch is now chosen at
    /// resolution time.
    #[test]
    fn literal_bool_binding_folds_the_branch_it_selects() {
        let tmp = TempDir::new().unwrap();
        let pkgs = tmp.path().join("packages");
        fs::create_dir_all(&pkgs).unwrap();
        let mini = make_pkg(&pkgs, "mosaic-pkg-axis", "mosaic-pkg-axis", &["Axis"]);
        write_component(
            &mini,
            "Axis",
            r#"component Axis {
  slot vertical : bool ;
  slot label : text ;
}"#,
            r#"layout Axis {
  Column [ root ] {
    If ( when: slot: vertical ) {
      Column [ stacked ] { }
    }
    Else {
      Row [ inline ] { }
    }
    Text [ caption ] ( slot: label )
  }
}"#,
        );
        let resolver = LayoutPackageResolver::new(vec![pkgs]);

        for (literal, kept) in [("false", "inline"), ("true", "stacked")] {
            let mut layout = consumer_layout(&format!(
                r#"layout Demo {{
  pkg::mosaic-pkg-axis::Axis ( vertical : {literal} , label : slot: outer )
}}"#
            ));
            resolver.resolve(&mut layout).expect("layout resolves");
            let parts: Vec<_> = layout
                .root
                .children
                .iter()
                .map(|child| (child.tag.as_str(), child.part_name.as_deref()))
                .collect();
            let (tag, part) = if literal == "true" {
                ("Column", kept)
            } else {
                ("Row", kept)
            };
            assert_eq!(
                parts,
                vec![(tag, Some(part)), ("Text", Some("caption"))],
                "vertical: {literal}"
            );
        }

        // A slot binding is not a literal and must stay a runtime branch.
        let mut layout = consumer_layout(
            r#"layout Demo {
  pkg::mosaic-pkg-axis::Axis ( vertical : slot: stacked , label : slot: outer )
}"#,
        );
        resolver.resolve(&mut layout).expect("layout resolves");
        let tags: Vec<_> = layout
            .root
            .children
            .iter()
            .map(|c| c.tag.as_str())
            .collect();
        assert_eq!(tags, vec!["If", "Else", "Text"]);
    }

    #[test]
    fn constant_fold_drops_an_unmatched_false_branch_and_keeps_expressions() {
        let node =
            |tag: &str, when: Option<LayoutPropValue>, children: Vec<LayoutNode>| LayoutNode {
                tag: tag.to_string(),
                part_name: None,
                props: when
                    .into_iter()
                    .map(|value| LayoutProp {
                        name: "when".to_string(),
                        value,
                    })
                    .collect(),
                children,
            };
        let leaf = |tag: &str| node(tag, None, vec![]);
        let mut root = node(
            "Column",
            None,
            vec![
                node(
                    "If",
                    Some(LayoutPropValue::Keyword("false".into())),
                    vec![leaf("A")],
                ),
                leaf("B"),
                node(
                    "If",
                    Some(LayoutPropValue::Expr(" true ".into())),
                    vec![leaf("C"), leaf("D")],
                ),
                node("Else", None, vec![leaf("E")]),
                node(
                    "If",
                    Some(LayoutPropValue::Expr("i == 0".into())),
                    vec![leaf("F")],
                ),
            ],
        );
        fold_constant_conditionals(&mut root);
        let tags: Vec<_> = root.children.iter().map(|c| c.tag.as_str()).collect();
        assert_eq!(tags, vec!["B", "C", "D", "If"]);
    }

    /// A literal string or number bound into a gated slot folds by kernel
    /// truthiness: empty text and zero are false.
    #[test]
    fn literal_text_and_number_bindings_fold_by_truthiness() {
        let when = |value: LayoutPropValue| LayoutNode {
            tag: "If".to_string(),
            part_name: None,
            props: vec![LayoutProp {
                name: "when".to_string(),
                value,
            }],
            children: vec![],
        };
        assert_eq!(
            literal_condition(&when(LayoutPropValue::String(String::new()))),
            Some(false)
        );
        assert_eq!(
            literal_condition(&when(LayoutPropValue::String("Inbox".into()))),
            Some(true)
        );
        assert_eq!(
            literal_condition(&when(LayoutPropValue::Number(0.0))),
            Some(false)
        );
        assert_eq!(
            literal_condition(&when(LayoutPropValue::Number(3.0))),
            Some(true)
        );
        assert_eq!(
            literal_condition(&when(LayoutPropValue::SlotRef("s".into()))),
            None
        );
    }

    #[test]
    fn expression_binding_rewrite_skips_member_names_and_strings() {
        let mut bindings = HashMap::new();
        bindings.insert(
            "selectedIndex".to_string(),
            LayoutPropValue::SlotRef("browser-selected-index".to_string()),
        );

        assert_eq!(
            rewrite_expression_bindings(
                r#"i == selectedIndex && item.selectedIndex != "selectedIndex""#,
                &bindings,
                &HashSet::new()
            ),
            r#"i == browserSelectedIndex && item.selectedIndex != "selectedIndex""#
        );
    }

    #[test]
    fn layout_inliner_detects_package_reference_cycles() {
        let tmp = TempDir::new().unwrap();
        let pkgs = tmp.path().join("packages");
        fs::create_dir_all(&pkgs).unwrap();
        let cyclic = make_pkg(&pkgs, "mosaic-pkg-cyclic", "mosaic-pkg-cyclic", &["A", "B"]);
        write_component(&cyclic, "A", r#"component A { }"#, r#"layout A { B }"#);
        write_component(&cyclic, "B", r#"component B { }"#, r#"layout B { A }"#);

        let resolver = LayoutPackageResolver::new(vec![pkgs]);
        let mut layout = consumer_layout(r#"layout Demo { pkg::mosaic-pkg-cyclic::A { } }"#);

        let err = resolver.resolve(&mut layout).unwrap_err();
        assert!(
            matches!(err, LayoutResolveError::CircularPackageReference { .. }),
            "expected cycle error, got {err:?}"
        );
    }
    // ---- Mounting a component more than once (UI34 §5 step 4) ----

    /// A package with `Empty` (two parts), `Card` (splices caller children)
    /// and `Pair` (mounts `Empty` itself).
    fn multi_mount_packages() -> (TempDir, PathBuf) {
        let tmp = TempDir::new().unwrap();
        let pkgs = tmp.path().join("packages");
        fs::create_dir_all(&pkgs).unwrap();
        let kit = make_pkg(&pkgs, "kit", "kit", &["Empty", "Card", "Pair"]);
        write_component(
            &kit,
            "Empty",
            "component Empty { slot title : text ; }",
            "layout Empty { Column [ empty ] { Text [ empty-title ] ( content: slot: title ) } }",
        );
        write_component(
            &kit,
            "Card",
            "component Card { slot children : list<node> ; }",
            "layout Card { Box [ card ] { slot: children } }",
        );
        write_component(
            &kit,
            "Pair",
            "component Pair { }",
            "layout Pair { Row [ pair ] { Empty ( title: \"inner\" ) } }",
        );
        (tmp, pkgs)
    }

    fn part_names(node: &LayoutNode, out: &mut Vec<String>) {
        if let Some(name) = &node.part_name {
            out.push(name.clone());
        }
        for child in &node.children {
            part_names(child, out);
        }
    }

    #[test]
    fn a_second_mount_is_suffixed_and_the_first_keeps_its_names() {
        let (_tmp, pkgs) = multi_mount_packages();
        let resolver = LayoutPackageResolver::new(vec![pkgs]);
        let mut layout = consumer_layout(
            r#"layout App { Column [ app ] {
  pkg::kit::Empty ( title: "one" )
  pkg::kit::Empty ( title: "two" )
  pkg::kit::Empty ( title: "three" )
} }"#,
        );
        let renames = resolver
            .resolve_with_renames(&mut layout)
            .expect("resolves");
        let mut names = Vec::new();
        part_names(&layout.root, &mut names);
        assert_eq!(
            names,
            [
                "app",
                "empty",
                "empty-title",
                "empty-m2",
                "empty-title-m2",
                "empty-m3",
                "empty-title-m3"
            ]
        );
        let pairs: Vec<(&str, &str)> = renames
            .iter()
            .map(|r| (r.from.as_str(), r.to.as_str()))
            .collect();
        assert_eq!(
            pairs,
            [
                ("empty", "empty-m2"),
                ("empty-title", "empty-title-m2"),
                ("empty", "empty-m3"),
                ("empty-title", "empty-title-m3")
            ]
        );
        assert!(renames
            .iter()
            .all(|r| r.package == "kit" && r.component == "Empty"));
        moslayout_compiler::validate(&layout, None).expect("unique part names");
    }

    #[test]
    fn a_single_mount_is_unchanged_and_reports_no_renames() {
        let (_tmp, pkgs) = multi_mount_packages();
        let resolver = LayoutPackageResolver::new(vec![pkgs]);
        let mut layout = consumer_layout(r#"layout App { pkg::kit::Empty ( title: "one" ) }"#);
        assert!(resolver
            .resolve_with_renames(&mut layout)
            .unwrap()
            .is_empty());
        let mut names = Vec::new();
        part_names(&layout.root, &mut names);
        assert_eq!(names, ["empty", "empty-title"]);
    }

    #[test]
    fn caller_parts_are_never_suffixed() {
        let (_tmp, pkgs) = multi_mount_packages();
        let resolver = LayoutPackageResolver::new(vec![pkgs]);
        let mut layout = consumer_layout(
            r#"layout App { Column [ app ] {
  pkg::kit::Card { Text [ first-body ] ( content: "a" ) }
  pkg::kit::Card [ named-card ] { Text [ second-body ] ( content: "b" ) }
} }"#,
        );
        resolver.resolve(&mut layout).expect("resolves");
        let mut names = Vec::new();
        part_names(&layout.root, &mut names);
        // The second Card's root is caller-named and its child caller-authored.
        assert_eq!(
            names,
            ["app", "card", "first-body", "named-card", "second-body"]
        );
    }

    #[test]
    fn a_component_mounted_inside_another_counts_across_the_whole_tree() {
        let (_tmp, pkgs) = multi_mount_packages();
        let resolver = LayoutPackageResolver::new(vec![pkgs]);
        let mut layout = consumer_layout(
            r#"layout App { Column [ app ] {
  pkg::kit::Empty ( title: "top" )
  pkg::kit::Pair
  pkg::kit::Pair
} }"#,
        );
        resolver.resolve(&mut layout).expect("resolves");
        let mut names = Vec::new();
        part_names(&layout.root, &mut names);
        assert_eq!(
            names,
            [
                "app",
                "empty",
                "empty-title",
                "pair",
                "empty-m2",
                "empty-title-m2",
                "pair-m2",
                "empty-m3",
                "empty-title-m3"
            ]
        );
        moslayout_compiler::validate(&layout, None).expect("unique part names");
    }

    // ---- Required bindings: SlotBindingMissing (UI34 §7, E6 F1) ----
    //
    // Each test names the probe of mosaic-unbound-slot-semantics-v1 §1.3 it
    // pins. Every fixture is one package, `mosaic-pkg-lib`, exporting `Card`,
    // and a consumer layout that mounts it.

    /// `mosaic-pkg-lib` exporting `Card` with the given `.mil` and `.mll`.
    fn card_package(mil: &str, mll: &str) -> (TempDir, LayoutPackageResolver) {
        let tmp = TempDir::new().unwrap();
        let pkgs = tmp.path().join("packages");
        fs::create_dir_all(&pkgs).unwrap();
        let lib = make_pkg(&pkgs, "mosaic-pkg-lib", "mosaic-pkg-lib", &["Card"]);
        write_component(&lib, "Card", mil, mll);
        (tmp, LayoutPackageResolver::new(vec![pkgs]))
    }

    /// The `(component, slot)` of every `SlotBindingMissing` in `error`.
    fn missing_slots(error: &LayoutResolveError) -> Vec<(String, String)> {
        let errors = match error {
            LayoutResolveError::Multiple { errors, .. } => errors.as_slice(),
            single => std::slice::from_ref(single),
        };
        errors
            .iter()
            .map(|error| match error {
                LayoutResolveError::SlotBindingMissing {
                    component, slot, ..
                } => (component.clone(), slot.clone()),
                other => panic!("expected SlotBindingMissing, got {other:?}"),
            })
            .collect()
    }

    fn pair(component: &str, slot: &str) -> (String, String) {
        (component.to_string(), slot.to_string())
    }

    /// P1: a required slot the call site omits is an error naming the
    /// package's component and slot, not the consumer's `UnknownSlot`.
    #[test]
    fn an_unbound_required_slot_is_slot_binding_missing() {
        let (_tmp, resolver) = card_package(
            "component Card { slot title : text ; slot hint : text ; }",
            r#"layout Card { Column [ card ] {
  Text [ card-title ] ( content: slot: title )
  Text [ card-hint ] ( content: slot: hint )
} }"#,
        );
        let mut layout = consumer_layout(
            r#"layout ProbeApp { Column [ app-root ] {
  pkg::mosaic-pkg-lib::Card ( title: slot: heading )
} }"#,
        );

        let error = resolver.resolve(&mut layout).expect_err("hint is unbound");
        assert_eq!(
            error,
            LayoutResolveError::SlotBindingMissing {
                consumer: "ProbeApp".to_string(),
                package: "mosaic-pkg-lib".to_string(),
                component: "Card".to_string(),
                slot: "hint".to_string(),
                call_site: "Column[app-root] > pkg::mosaic-pkg-lib::Card#1".to_string(),
                defaultable: true,
            }
        );
        // Reported before substitution: the consumer's tree is untouched.
        assert_eq!(
            first_qualified_tag(&layout.root),
            Some("pkg::mosaic-pkg-lib::Card")
        );
    }

    /// The message names the package, the component and the slot, says
    /// where the call site is, and gives both fixes.
    #[test]
    fn slot_binding_missing_message_names_the_package_and_component() {
        let (_tmp, resolver) = card_package(
            "component Card { slot hint : text ; }",
            "layout Card { Text [ card-hint ] ( content: slot: hint ) }",
        );
        let mut layout = consumer_layout("layout ProbeApp { pkg::mosaic-pkg-lib::Card [ hero ] }");

        let message = resolver
            .resolve(&mut layout)
            .expect_err("hint is unbound")
            .to_string();
        assert_eq!(
            message,
            "`ProbeApp` mounts `pkg::mosaic-pkg-lib::Card` at \
             pkg::mosaic-pkg-lib::Card[hero] without binding its required slot `hint`; \
             bind `hint` at the call site, or give it a default in Card.mil \
             (`slot hint : <type> = <value> ;`)"
        );
    }

    /// A slot whose type cannot have a default (here `list<text>`, P5b) is
    /// told only to bind it.
    #[test]
    fn a_non_defaultable_slot_is_only_told_to_bind() {
        let (_tmp, resolver) = card_package(
            "component Card { slot tags : list<text> ; }",
            r#"layout Card { Column [ card ] {
  For ( each: slot: tags , as: tag ) { Text ( content: tag ) }
} }"#,
        );
        let mut layout = consumer_layout("layout ProbeApp { pkg::mosaic-pkg-lib::Card }");

        let error = resolver.resolve(&mut layout).expect_err("tags is unbound");
        assert!(matches!(
            &error,
            LayoutResolveError::SlotBindingMissing { slot, defaultable: false, .. }
                if slot == "tags"
        ));
        assert!(error
            .to_string()
            .ends_with("bind `tags` at the call site (a slot of this type cannot have a default)"));
    }

    /// Every miss is reported in one build, across slots and across call
    /// sites, in walk order.
    #[test]
    fn every_missing_binding_is_reported_together() {
        let (_tmp, resolver) = card_package(
            r#"component Card {
  slot title : text ;
  slot count : number ;
  slot compact : bool ;
}"#,
            r#"layout Card { Column [ card ] {
  Text ( content: slot: title )
  If ( when: slot: compact ) { Text ( content: "compact" ) }
} }"#,
        );
        let mut layout = consumer_layout(
            r#"layout ProbeApp { Column [ app-root ] {
  pkg::mosaic-pkg-lib::Card ( title: "first" )
  Row [ second-row ] { pkg::mosaic-pkg-lib::Card }
} }"#,
        );

        let error = resolver.resolve(&mut layout).expect_err("four misses");
        assert_eq!(
            missing_slots(&error),
            vec![
                pair("Card", "count"),
                pair("Card", "compact"),
                pair("Card", "title"),
                pair("Card", "count"),
                pair("Card", "compact"),
            ]
        );
        let LayoutResolveError::Multiple { errors, .. } = &error else {
            panic!("expected Multiple, got {error:?}");
        };
        assert!(matches!(
            &errors[2],
            LayoutResolveError::SlotBindingMissing { call_site, .. }
                if call_site == "Column[app-root] > Row[second-row] > pkg::mosaic-pkg-lib::Card#1"
        ));
        let message = error.to_string();
        assert!(message.starts_with("5 errors resolving package references:\n  1. "));
        assert!(message.contains("\n  5. `ProbeApp` mounts `pkg::mosaic-pkg-lib::Card`"));
    }

    /// P2, P9b and D-default: an omitted slot with a default takes it, as
    /// before. P11: an unfilled `list<node>` mount needs no binding. P8: an
    /// unforwarded emit needs none either.
    #[test]
    fn defaulted_slots_child_mounts_and_emits_need_no_binding() {
        let (_tmp, resolver) = card_package(
            r#"component Card {
  slot title : text ;
  slot hint : text = "" ;
  slot compact : bool = false ;
  slot count : number = 0 ;
  slot children : list<node> ;
  emit onPick ;
}"#,
            r#"layout Card { Column [ card ] {
  Text [ card-title ] ( content: slot: title )
  Text [ card-hint ] ( content: slot: hint )
  If ( when: slot: compact ) { Text ( content: "compact" ) }
  Box [ card-body ] { slot: children }
} }"#,
        );
        let mut layout =
            consumer_layout(r#"layout ProbeApp { pkg::mosaic-pkg-lib::Card ( title: "Inbox" ) }"#);

        resolver
            .resolve(&mut layout)
            .expect("only title is required");
        assert!(first_qualified_tag(&layout.root).is_none());
        assert_eq!(
            layout.root.children[1].props,
            vec![LayoutProp {
                name: "content".to_string(),
                value: LayoutPropValue::String(String::new()),
            }]
        );
    }

    /// P3, the silent capture: the consumer happens to declare its own
    /// `hint`. Before, the package's unbound `slot: hint` became the
    /// consumer's `hint` after inlining and the build succeeded.
    #[test]
    fn an_unbound_slot_is_never_captured_by_a_same_named_consumer_slot() {
        let (_tmp, resolver) = card_package(
            "component Card { slot title : text ; slot hint : text ; }",
            r#"layout Card { Column [ card ] {
  Text [ card-title ] ( content: slot: title )
  Text [ card-hint ] ( content: slot: hint )
} }"#,
        );
        // The consumer's own `hint` slot is in scope here, and it is used.
        let mut layout = consumer_layout(
            r#"layout ProbeApp { Column [ app-root ] {
  Text [ app-hint ] ( content: slot: hint )
  pkg::mosaic-pkg-lib::Card ( title: slot: heading )
} }"#,
        );

        let error = resolver
            .resolve(&mut layout)
            .expect_err("the consumer's hint must not fill the package's");
        assert_eq!(missing_slots(&error), vec![pair("Card", "hint")]);
    }

    /// P12, the expression leak: `count` is read only inside an expression,
    /// so no `slot: count` prop was ever left behind to fail validation, and
    /// the generated code named an undeclared `count`.
    #[test]
    fn a_slot_read_only_in_an_expression_must_still_be_bound() {
        let (_tmp, resolver) = card_package(
            "component Card { slot count : number ; }",
            r#"layout Card { Column [ card ] {
  If ( when: ( count > 0 ) ) { Text ( content: "some" ) }
} }"#,
        );
        let mut layout = consumer_layout("layout ProbeApp { pkg::mosaic-pkg-lib::Card }");

        let error = resolver.resolve(&mut layout).expect_err("count is unbound");
        assert_eq!(missing_slots(&error), vec![pair("Card", "count")]);
    }

    /// The interface is the contract (spec Q6): a required slot the layout
    /// never reads must still be bound.
    #[test]
    fn a_required_slot_the_layout_never_reads_must_still_be_bound() {
        let (_tmp, resolver) = card_package(
            "component Card { slot title : text ; slot unused : text ; }",
            "layout Card { Text ( content: slot: title ) }",
        );
        let mut layout =
            consumer_layout(r#"layout ProbeApp { pkg::mosaic-pkg-lib::Card ( title: "x" ) }"#);

        let error = resolver
            .resolve(&mut layout)
            .expect_err("unused is unbound");
        assert_eq!(missing_slots(&error), vec![pair("Card", "unused")]);
    }

    /// A binding counts only under the slot's declared name. Substitution
    /// looks a `slot: body-value` prop up as `body-value`, so `bodyValue:`
    /// would leave it in the tree unbound; the check must not accept it.
    #[test]
    fn a_binding_counts_only_under_the_declared_slot_name() {
        let (_tmp, resolver) = card_package(
            "component Card { slot body-value : text ; }",
            "layout Card { Text ( content: slot: body-value ) }",
        );
        let mut camel =
            consumer_layout(r#"layout ProbeApp { pkg::mosaic-pkg-lib::Card ( bodyValue: "x" ) }"#);
        let error = resolver
            .resolve(&mut camel)
            .expect_err("bodyValue is not body-value");
        assert_eq!(missing_slots(&error), vec![pair("Card", "body-value")]);

        let mut kebab =
            consumer_layout(r#"layout ProbeApp { pkg::mosaic-pkg-lib::Card ( body-value: "x" ) }"#);
        resolver.resolve(&mut kebab).expect("body-value is bound");
        assert_eq!(
            kebab.root.props[0].value,
            LayoutPropValue::String("x".to_string())
        );
    }

    /// A miss inside a package component's own layout, through a sibling
    /// referenced without `pkg::`, is reported against that component, not
    /// against the app. Caller-authored children are checked in the
    /// caller's scope.
    #[test]
    fn nested_and_caller_authored_call_sites_are_reported_against_their_author() {
        let tmp = TempDir::new().unwrap();
        let pkgs = tmp.path().join("packages");
        fs::create_dir_all(&pkgs).unwrap();
        let lib = make_pkg(
            &pkgs,
            "mosaic-pkg-lib",
            "mosaic-pkg-lib",
            &["Panel", "Badge"],
        );
        write_component(
            &lib,
            "Badge",
            "component Badge { slot label : text ; }",
            "layout Badge { Text [ badge ] ( content: slot: label ) }",
        );
        write_component(
            &lib,
            "Panel",
            "component Panel { slot children : list<node> ; }",
            // `Badge`, unqualified, mounted without its `label`.
            "layout Panel { Column [ panel ] { Badge  Box [ panel-body ] { slot: children } } }",
        );
        let resolver = LayoutPackageResolver::new(vec![pkgs]);
        let mut layout = consumer_layout(
            r#"layout ProbeApp { pkg::mosaic-pkg-lib::Panel {
  pkg::mosaic-pkg-lib::Badge
} }"#,
        );

        let error = resolver.resolve(&mut layout).expect_err("two misses");
        let LayoutResolveError::Multiple { errors, .. } = &error else {
            panic!("expected Multiple, got {error:?}");
        };
        let sites: Vec<(&str, &str)> = errors
            .iter()
            .map(|error| match error {
                LayoutResolveError::SlotBindingMissing {
                    consumer,
                    call_site,
                    ..
                } => (consumer.as_str(), call_site.as_str()),
                other => panic!("expected SlotBindingMissing, got {other:?}"),
            })
            .collect();
        assert_eq!(
            sites,
            vec![
                ("pkg::mosaic-pkg-lib::Panel", "Column[panel] > Badge#1"),
                (
                    "ProbeApp",
                    "pkg::mosaic-pkg-lib::Panel > pkg::mosaic-pkg-lib::Badge#1"
                ),
            ]
        );
    }

    /// A component mounted twice has its own layout checked once: the misses
    /// inside it are the same for every mount.
    #[test]
    fn a_package_layout_is_checked_once_however_often_it_is_mounted() {
        let tmp = TempDir::new().unwrap();
        let pkgs = tmp.path().join("packages");
        fs::create_dir_all(&pkgs).unwrap();
        let lib = make_pkg(
            &pkgs,
            "mosaic-pkg-lib",
            "mosaic-pkg-lib",
            &["Panel", "Badge"],
        );
        write_component(
            &lib,
            "Badge",
            "component Badge { slot label : text ; }",
            "layout Badge { Text [ badge ] ( content: slot: label ) }",
        );
        write_component(
            &lib,
            "Panel",
            "component Panel { }",
            "layout Panel { Column [ panel ] { Badge } }",
        );
        let resolver = LayoutPackageResolver::new(vec![pkgs]);
        let mut layout = consumer_layout(
            r#"layout ProbeApp { Column {
  pkg::mosaic-pkg-lib::Panel
  pkg::mosaic-pkg-lib::Panel
} }"#,
        );

        let error = resolver.resolve(&mut layout).expect_err("one miss");
        assert_eq!(missing_slots(&error), vec![pair("Badge", "label")]);
    }

    /// A package that cannot be found is reported once, beside any misses,
    /// however many call sites name it.
    #[test]
    fn load_errors_are_reported_once_beside_missing_bindings() {
        let (_tmp, resolver) = card_package(
            "component Card { slot title : text ; }",
            "layout Card { Text ( content: slot: title ) }",
        );
        let mut layout = consumer_layout(
            r#"layout ProbeApp { Column {
  pkg::mosaic-pkg-gone::Thing
  pkg::mosaic-pkg-lib::Card
  pkg::mosaic-pkg-gone::Thing
} }"#,
        );

        let error = resolver.resolve(&mut layout).expect_err("two errors");
        let LayoutResolveError::Multiple { errors, .. } = &error else {
            panic!("expected Multiple, got {error:?}");
        };
        assert_eq!(errors.len(), 2);
        assert_eq!(
            errors[0],
            LayoutResolveError::PackageNotFound {
                package: "mosaic-pkg-gone".to_string()
            }
        );
        assert!(matches!(
            &errors[1],
            LayoutResolveError::SlotBindingMissing { slot, .. } if slot == "title"
        ));
    }

    // ---- Security review of F1: the holes F1 left open ----

    /// The single error of `error`'s kind, when it is not a `Multiple`.
    fn only(error: LayoutResolveError) -> LayoutResolveError {
        assert!(
            !matches!(error, LayoutResolveError::Multiple { .. }),
            "expected one error, got {error:?}"
        );
        error
    }

    /// Finding 1: a `node` slot read as a prop is not filled by children,
    /// so it is required. Here the consumer has its own `content-surface`,
    /// the P3 shape: before, the package rendered the consumer's.
    #[test]
    fn a_node_slot_read_as_a_prop_must_be_bound() {
        let (_tmp, resolver) = card_package(
            "component Card { slot content-surface : node ; }",
            "layout Card { HostSurface [ card-surface ] ( content : slot: content-surface ) }",
        );
        let mut layout = consumer_layout(
            r#"layout ProbeApp { Column [ app-root ] {
  HostSurface [ app-surface ] ( content : slot: content-surface )
  pkg::mosaic-pkg-lib::Card
} }"#,
        );

        let error = resolver
            .resolve(&mut layout)
            .expect_err("unbound node slot");
        assert_eq!(missing_slots(&error), vec![pair("Card", "content-surface")]);
    }

    /// Finding 1: only the slot the mount names is exempt. A second
    /// `list<node>` slot that is not mounted is required like any other.
    #[test]
    fn only_the_mounted_slot_is_exempt_from_binding() {
        let (_tmp, resolver) = card_package(
            r#"component Card {
  slot children : list<node> ;
  slot extras : list<node> ;
}"#,
            r#"layout Card { Column [ card ] {
  Box [ card-body ] { slot: children }
  For ( each: slot: extras , as: extra ) { HostSurface ( content : extra ) }
} }"#,
        );
        let mut layout = consumer_layout("layout ProbeApp { pkg::mosaic-pkg-lib::Card }");

        let error = resolver
            .resolve(&mut layout)
            .expect_err("extras is unbound");
        assert_eq!(missing_slots(&error), vec![pair("Card", "extras")]);
    }

    /// Finding 1: the mount slot has no value outside the mount, so reading
    /// it as a prop is rejected when the component loads.
    #[test]
    fn reading_the_mount_slot_as_a_prop_is_rejected() {
        let (_tmp, resolver) = card_package(
            "component Card { slot children : list<node> ; }",
            r#"layout Card { Column [ card ] {
  If ( when: slot: children ) { Box [ card-body ] { slot: children } }
} }"#,
        );
        let mut layout = consumer_layout(
            r#"layout ProbeApp { pkg::mosaic-pkg-lib::Card { Text ( content: "hi" ) } }"#,
        );

        let error = only(
            resolver
                .resolve(&mut layout)
                .expect_err("mount read as prop"),
        );
        assert_eq!(
            error,
            LayoutResolveError::ChildMountSlotReferenced {
                package: "mosaic-pkg-lib".to_string(),
                component: "Card".to_string(),
                slot: "children".to_string(),
            }
        );
        assert!(error
            .to_string()
            .contains("reads its child-mount slot `children` outside the `slot: children` mount"));
    }

    /// Finding 1: the same through an expression, in either spelling.
    #[test]
    fn reading_the_mount_slot_in_an_expression_is_rejected() {
        for expression in ["( !body-content )", "( slot: body-content || false )"] {
            let (_tmp, resolver) = card_package(
                "component Card { slot body-content : list<node> ; }",
                &format!(
                    "layout Card {{ Column [ card ] {{ If ( when: {expression} ) {{ Box {{ slot: body-content }} }} }} }}"
                ),
            );
            let mut layout = consumer_layout("layout ProbeApp { pkg::mosaic-pkg-lib::Card }");

            let error = only(resolver.resolve(&mut layout).expect_err(expression));
            assert!(
                matches!(&error, LayoutResolveError::ChildMountSlotReferenced { slot, .. }
                    if slot == "body-content"),
                "{expression}: {error:?}"
            );
        }
    }

    /// Finding 2: a free name in a package expression is rejected, so it can
    /// never resolve to the consumer's `hint` (here the consumer has one).
    #[test]
    fn an_undeclared_expression_identifier_is_rejected() {
        let (_tmp, resolver) = card_package(
            "component Card { slot title : text ; }",
            r#"layout Card { Column [ card ] {
  Text ( content: slot: title )
  If ( when: ( hint > 0 ) ) { Text ( content: "leak" ) }
} }"#,
        );
        let mut layout = consumer_layout(
            r#"layout ProbeApp { Column [ app-root ] {
  Text [ app-hint ] ( content: slot: hint )
  pkg::mosaic-pkg-lib::Card ( title: "x" )
} }"#,
        );

        let error = only(resolver.resolve(&mut layout).expect_err("hint is free"));
        assert_eq!(
            error,
            LayoutResolveError::UndeclaredExpressionIdentifier {
                package: "mosaic-pkg-lib".to_string(),
                component: "Card".to_string(),
                identifier: "hint".to_string(),
                expression: "( hint > 0 )".to_string(),
            }
        );
        assert_eq!(
            error.to_string(),
            "package `mosaic-pkg-lib` component `Card` uses `hint` in the expression \
             `( hint > 0 )`, but `hint` is neither a slot declared in Card.mil nor a \
             `For` binding in scope; declare the slot, or use a name that is one"
        );
    }

    /// Finding 2: what an expression may name. Slots in either spelling and
    /// through `slot:`, `For` bindings of every enclosing loop (but not of a
    /// sibling loop), `true`/`false`, members after `.`, string contents and
    /// numbers. Each free name is reported once, in order.
    #[test]
    fn the_expression_scope_check_admits_exactly_the_grammar_s_names() {
        let (_tmp, resolver) = card_package(
            r#"component Card {
  slot rows : list<list<text>> ;
  slot selected-key : text ;
  slot count : number ;
}"#,
            r#"layout Card { Column [ card ] {
  For ( each: slot: rows , as: row , index: r ) {
    For ( each: slot: rows , as: inner ) {
      If ( when: ( row[0] == selectedKey && inner.size != "ghost" && r > 1.5 ) ) { Text ( content: "a" ) }
      If ( when: ( slot: selected-key == "x" || selected-key == count || true ) ) { Text ( content: "b" ) }
    }
  }
  If ( when: ( inner == ghost || ghost != false || row.title ) ) { Text ( content: "c" ) }
} }"#,
        );
        let mut layout = consumer_layout(
            r#"layout ProbeApp { pkg::mosaic-pkg-lib::Card ( rows: slot: r , selected-key: "k" , count: 1 ) }"#,
        );

        let error = resolver.resolve(&mut layout).expect_err("three free names");
        let LayoutResolveError::Multiple { errors, omitted: 0 } = &error else {
            panic!("expected Multiple, got {error:?}");
        };
        let names: Vec<&str> = errors
            .iter()
            .map(|error| match error {
                LayoutResolveError::UndeclaredExpressionIdentifier { identifier, .. } => {
                    identifier.as_str()
                }
                other => panic!("expected UndeclaredExpressionIdentifier, got {other:?}"),
            })
            .collect();
        // `inner` and `row` are out of their loops here; `ghost` is free
        // twice but reported once.
        assert_eq!(names, vec!["inner", "ghost", "row"]);
    }

    /// Finding 2: `slot: x` inside an expression must name a declared slot.
    #[test]
    fn a_slot_ref_to_an_undeclared_slot_inside_an_expression_is_rejected() {
        let (_tmp, resolver) = card_package(
            "component Card { }",
            r#"layout Card { If ( when: ( slot: hint == "x" ) ) { Text ( content: "y" ) } }"#,
        );
        let mut layout = consumer_layout("layout ProbeApp { pkg::mosaic-pkg-lib::Card }");

        let error = only(resolver.resolve(&mut layout).expect_err("hint is free"));
        assert!(matches!(
            &error,
            LayoutResolveError::UndeclaredExpressionIdentifier { identifier, .. } if identifier == "hint"
        ));
    }

    /// #23011: the resolver looks only for free names itself; everything else
    /// the layout validator refuses in an expression still stops the load.
    #[test]
    fn a_member_read_in_a_package_expression_is_refused_by_the_validator() {
        for expr in ["title.length", "title[\"length\"]"] {
            let (_tmp, resolver) = card_package(
                "component Card { slot title : text ; }",
                &format!("layout Card {{ If ( when: ( {expr} ) ) {{ Text ( content: \"y\" ) }} }}"),
            );
            let mut layout =
                consumer_layout("layout ProbeApp { pkg::mosaic-pkg-lib::Card ( title: \"x\" ) }");

            let error = only(resolver.resolve(&mut layout).expect_err(expr));
            assert!(
                matches!(
                    &error,
                    LayoutResolveError::NestedCompileError { detail, .. }
                        if detail.contains("has members") || detail.contains("have members")
                ),
                "{expr}: {error:?}"
            );
        }
    }

    /// Finding 3: a call-site prop that names no callee slot is not a
    /// binding. Before, `row: slot: x` turned the loop's `row.title` into
    /// `x.title`.
    #[test]
    fn an_undeclared_call_site_prop_is_not_substituted() {
        let (_tmp, resolver) = card_package(
            "component Card { slot rows : list<list<text>> ; }",
            r#"layout Card { Column [ card ] {
  For ( each: slot: rows , as: row ) {
    If ( when: ( row[0] ) ) { Text ( content: "t" ) }
  }
} }"#,
        );
        let mut layout = consumer_layout(
            "layout ProbeApp { pkg::mosaic-pkg-lib::Card ( rows: slot: items , row: slot: x ) }",
        );

        resolver.resolve(&mut layout).expect("row: is ignored");
        let if_node = &layout.root.children[0].children[0];
        assert_eq!(
            if_node.props[0].value,
            LayoutPropValue::Expr("( row [ 0 ] )".to_string())
        );
    }

    /// Finding 3: a `For` binding shadows a slot of the same name inside its
    /// body ("For wins", UI29 §3.4), so only the uses outside the loop are
    /// rewritten.
    #[test]
    fn a_for_binding_shadows_a_bound_slot_inside_its_body() {
        let (_tmp, resolver) = card_package(
            "component Card { slot rows : list<text> ; slot row : text ; }",
            r#"layout Card { Column [ card ] {
  If ( when: ( row == "a" ) ) { Text ( content: "outside" ) }
  For ( each: slot: rows , as: row ) {
    If ( when: ( row == "b" ) ) { Text ( content: "inside" ) }
  }
} }"#,
        );
        let mut layout = consumer_layout(
            "layout ProbeApp { pkg::mosaic-pkg-lib::Card ( rows: slot: items , row: slot: picked ) }",
        );

        resolver.resolve(&mut layout).expect("resolves");
        let outside = &layout.root.children[0];
        let inside = &layout.root.children[1].children[0];
        assert_eq!(
            outside.props[0].value,
            LayoutPropValue::Expr(r#"( picked == "a" )"#.to_string())
        );
        assert_eq!(
            inside.props[0].value,
            LayoutPropValue::Expr(r#"( row == "b" )"#.to_string())
        );
    }

    /// A kebab-case name in an expression is one name, as the grammar's
    /// NAME token is, not `selected - index`: there is no minus operator.
    #[test]
    fn expression_pieces_keep_kebab_names_whole_and_assign_roles() {
        let names: Vec<(&str, NameRole)> = expression_pieces(
            r#"item.title == slot: selected-key && !row-x2 && emit: onPick != "a-b" && 1.5 > x"#,
        )
        .into_iter()
        .filter_map(|piece| match piece {
            ExprPiece::Name(name, role) => Some((name, role)),
            _ => None,
        })
        .collect();
        assert_eq!(
            names,
            vec![
                ("item", NameRole::Bare),
                ("title", NameRole::Member),
                ("slot", NameRole::RefKeyword),
                ("selected-key", NameRole::SlotRef),
                ("row-x2", NameRole::Bare),
                ("emit", NameRole::RefKeyword),
                ("onPick", NameRole::EmitRef),
                ("x", NameRole::Bare),
            ]
        );
    }

    /// Finding 4: at most `MAX_REPORTED_ERRORS` errors are kept; the rest are
    /// counted and the message says how many.
    #[test]
    fn the_error_list_is_capped() {
        let (_tmp, resolver) = card_package(
            "component Card { slot a : text ; slot b : text ; slot c : text ; }",
            "layout Card { Column [ card ] { } }",
        );
        let calls = "pkg::mosaic-pkg-lib::Card\n".repeat(50);
        let mut layout = consumer_layout(&format!("layout ProbeApp {{ Column {{\n{calls}}} }}"));

        let error = resolver.resolve(&mut layout).expect_err("150 misses");
        let LayoutResolveError::Multiple { errors, omitted } = &error else {
            panic!("expected Multiple, got {error:?}");
        };
        assert_eq!((errors.len(), *omitted), (MAX_REPORTED_ERRORS, 50));
        let message = error.to_string();
        assert!(message.starts_with("150 errors resolving package references:"));
        assert!(message.ends_with("\n  … and 50 more"));
        assert_eq!(message.lines().count(), 1 + MAX_REPORTED_ERRORS + 1);
    }

    // ---- Security review round 2: bare NAME prop values ----

    /// The inlined props of the node with part `part`.
    fn props_of<'a>(node: &'a LayoutNode, part: &str) -> &'a [LayoutProp] {
        fn find<'a>(node: &'a LayoutNode, part: &str) -> Option<&'a LayoutNode> {
            if node.part_name.as_deref() == Some(part) {
                return Some(node);
            }
            node.children.iter().find_map(|child| find(child, part))
        }
        &find(node, part)
            .unwrap_or_else(|| panic!("no part {part}"))
            .props
    }

    /// Deliberate read: `content: authToken` with no such slot would lower to
    /// React `{authToken}`, the consumer's variable. It is rejected.
    ///
    /// Outside a call site, the layout validator now rejects it first, as
    /// `UnboundName` (UI29 §3.4, backlog 6f1p), so the component fails to
    /// compile before `check_callee_scope` runs. The callee-scope check still
    /// owns call-site values (see
    /// `bare_names_at_a_nested_call_site_follow_the_mounted_slot_type`).
    #[test]
    fn a_bare_name_naming_nothing_is_rejected() {
        let (_tmp, resolver) = card_package(
            "component Card { }",
            "layout Card { Text [ card-leak ] ( content: authToken ) }",
        );
        let mut layout = consumer_layout("layout ProbeApp { pkg::mosaic-pkg-lib::Card }");

        let error = only(
            resolver
                .resolve(&mut layout)
                .expect_err("authToken is free"),
        );
        assert!(
            matches!(
                &error,
                LayoutResolveError::NestedCompileError { package, component, detail }
                    if package == "mosaic-pkg-lib"
                        && component == "Card"
                        && detail.contains("UnboundName")
                        && detail.contains("bare name `authToken` in `Text ( content: authToken )`")
            ),
            "{error:?}"
        );
    }

    /// Accidental capture: `content: title` names Card's own `title`. It was
    /// never rewritten, so it showed the consumer's `title` even though the
    /// call site bound one. It now takes the binding, or the default.
    #[test]
    fn a_bare_name_naming_an_own_slot_takes_the_binding() {
        let (_tmp, resolver) = card_package(
            r#"component Card { slot title : text ; slot hint : text = "none" ; }"#,
            r#"layout Card { Column [ card ] {
  Text [ card-title ] ( content: title )
  Text [ card-hint ] ( content: hint )
} }"#,
        );
        let mut layout = consumer_layout(
            r#"layout ProbeApp { Column [ app-root ] {
  Text [ app-title ] ( content: slot: title )
  pkg::mosaic-pkg-lib::Card ( title: "Inbox" )
} }"#,
        );

        resolver.resolve(&mut layout).expect("resolves");
        assert_eq!(
            props_of(&layout.root, "card-title")[0].value,
            LayoutPropValue::String("Inbox".to_string())
        );
        assert_eq!(
            props_of(&layout.root, "card-hint")[0].value,
            LayoutPropValue::String("none".to_string())
        );
    }

    /// Mount bypass: a bare NAME is one more way to read the mount slot.
    #[test]
    fn a_bare_name_naming_the_mount_slot_is_rejected() {
        let (_tmp, resolver) = card_package(
            "component Card { slot children : list<node> ; }",
            r#"layout Card { Column [ card ] {
  Text [ card-leak ] ( content: children )
  Box { slot: children }
} }"#,
        );
        let mut layout = consumer_layout("layout ProbeApp { pkg::mosaic-pkg-lib::Card }");

        let error = only(resolver.resolve(&mut layout).expect_err("mount read"));
        assert!(matches!(
            &error,
            LayoutResolveError::ChildMountSlotReferenced { slot, .. } if slot == "children"
        ));
    }

    /// What stays a literal: enum values in `KEYWORD_LITERAL_PROPS`
    /// positions, even when a slot or a `For` binding has the same name
    /// (VisiCalcStartup has `a11y-role: heading` beside `slot heading`);
    /// `true`/`false`; and `For` bindings, which win over a slot of the same
    /// name inside the loop.
    #[test]
    fn enum_values_booleans_and_loop_bindings_are_left_alone() {
        let (_tmp, resolver) = card_package(
            r#"component Card {
  slot heading : text ;
  slot rows : list<text> ;
  slot line : text ;
}"#,
            r#"layout Card { Column [ card ] {
  Text [ card-heading ] ( content: "h" , a11y-role: heading )
  HostScroll [ card-scroll ] ( axis: horizontal ) { Text ( content: "s" ) }
  HostInput [ card-input ] ( disabled: true )
  For ( each: slot: rows , as: line ) {
    Path [ card-line ] ( kind: line , x1: 0 , y1: 0 , x2: 1 , y2: 1 )
    HostButton [ card-button ] ( label: line )
  }
} }"#,
        );
        let mut layout = consumer_layout(
            r#"layout ProbeApp { pkg::mosaic-pkg-lib::Card ( heading: "x" , rows: slot: items , line: "y" ) }"#,
        );

        resolver.resolve(&mut layout).expect("resolves");
        let kw = |part: &str, prop: &str| {
            props_of(&layout.root, part)
                .iter()
                .find(|p| p.name == prop)
                .map(|p| p.value.clone())
        };
        let keyword = |k: &str| Some(LayoutPropValue::Keyword(k.to_string()));
        assert_eq!(kw("card-heading", "a11y-role"), keyword("heading"));
        assert_eq!(kw("card-scroll", "axis"), keyword("horizontal"));
        assert_eq!(kw("card-input", "disabled"), keyword("true"));
        assert_eq!(kw("card-line", "kind"), keyword("line"));
        assert_eq!(kw("card-button", "label"), keyword("line"));
    }

    /// A component mounted inside a package: its call-site props bind the
    /// mounted component's slots. A bare NAME bound to a `one-of` slot is
    /// one of its values; any other is an identifier like everywhere else.
    #[test]
    fn bare_names_at_a_nested_call_site_follow_the_mounted_slot_type() {
        let tmp = TempDir::new().unwrap();
        let pkgs = tmp.path().join("packages");
        fs::create_dir_all(&pkgs).unwrap();
        let lib = make_pkg(
            &pkgs,
            "mosaic-pkg-lib",
            "mosaic-pkg-lib",
            &["Panel", "Badge"],
        );
        write_component(
            &lib,
            "Badge",
            "component Badge { slot label : text ; slot tone : one-of calm loud ; }",
            "layout Badge { Text [ badge ] ( content: slot: label ) }",
        );
        write_component(
            &lib,
            "Panel",
            "component Panel { slot title : text ; }",
            "layout Panel { Column [ panel ] { Badge ( label: title , tone: calm ) } }",
        );
        let resolver = LayoutPackageResolver::new(vec![pkgs.clone()]);
        let mut layout =
            consumer_layout(r#"layout ProbeApp { pkg::mosaic-pkg-lib::Panel ( title: "T" ) }"#);
        resolver.resolve(&mut layout).expect("resolves");
        assert_eq!(
            props_of(&layout.root, "badge")[0].value,
            LayoutPropValue::String("T".to_string()),
            "Panel's own `title` reaches Badge's label"
        );

        write_component(
            &lib,
            "Panel",
            "component Panel { }",
            "layout Panel { Column [ panel ] { Badge ( label: secret , tone: calm ) } }",
        );
        let resolver = LayoutPackageResolver::new(vec![pkgs]);
        let mut layout = consumer_layout("layout ProbeApp { pkg::mosaic-pkg-lib::Panel }");
        let error = only(resolver.resolve(&mut layout).expect_err("secret is free"));
        assert!(matches!(
            &error,
            LayoutResolveError::UndeclaredExpressionIdentifier { identifier, .. } if identifier == "secret"
        ));
    }

    /// Round-2 LOW: callee-scope errors are capped like the others, and a
    /// long expression is quoted in part.
    #[test]
    fn callee_scope_errors_are_capped_and_expressions_quoted_in_part() {
        let names: Vec<String> = (0..150).map(|n| format!("free{n}")).collect();
        let long = format!("( {} )", names.join(" && "));
        let (_tmp, resolver) = card_package(
            "component Card { }",
            &format!("layout Card {{ If ( when: {long} ) {{ Text ( content: \"x\" ) }} }}"),
        );
        let mut layout = consumer_layout("layout ProbeApp { pkg::mosaic-pkg-lib::Card }");

        let error = resolver.resolve(&mut layout).expect_err("150 free names");
        let LayoutResolveError::Multiple { errors, omitted } = &error else {
            panic!("expected Multiple, got {error:?}");
        };
        assert_eq!((errors.len(), *omitted), (MAX_REPORTED_ERRORS, 50));
        let LayoutResolveError::UndeclaredExpressionIdentifier { expression, .. } = &errors[0]
        else {
            panic!(
                "expected UndeclaredExpressionIdentifier, got {:?}",
                errors[0]
            );
        };
        assert_eq!(expression.chars().count(), MAX_QUOTED_EXPRESSION + 1);
        assert!(expression.ends_with('…'));
    }

    /// Round-2 LOW: a component that fails to load is compiled once per
    /// resolver; later call sites get the cached error.
    #[test]
    fn a_failed_load_is_cached() {
        let (tmp, resolver) = card_package(
            "component Card { }",
            "layout Card { Text ( content: missing ) }",
        );
        let mut layout = consumer_layout("layout ProbeApp { pkg::mosaic-pkg-lib::Card }");
        let first = resolver.resolve(&mut layout).expect_err("missing is free");

        // Fixed on disk; the same resolver still answers from its cache.
        let lib = tmp.path().join("packages/mosaic-pkg-lib");
        write_component(
            &lib,
            "Card",
            "component Card { }",
            r#"layout Card { Text ( content: "ok" ) }"#,
        );
        let mut again = consumer_layout("layout ProbeApp { pkg::mosaic-pkg-lib::Card }");
        assert_eq!(resolver.resolve(&mut again).expect_err("cached"), first);
    }

    // ---- Security review round 4: `one-of` values ----

    /// `mosaic-pkg-lib` exporting `Panel` (given) and `Badge`, whose `tone`
    /// is `one-of calm loud`, shown as text, compared in expressions, inside
    /// a `For` whose binding is also called `loud`, and passed to the enum
    /// prop `HostTable ( dir: … )` through `dir`.
    fn badge_package(panel_mil: &str, panel_mll: &str) -> (TempDir, LayoutPackageResolver) {
        let tmp = TempDir::new().unwrap();
        let pkgs = tmp.path().join("packages");
        fs::create_dir_all(&pkgs).unwrap();
        let lib = make_pkg(
            &pkgs,
            "mosaic-pkg-lib",
            "mosaic-pkg-lib",
            &["Panel", "Badge"],
        );
        write_component(
            &lib,
            "Badge",
            r#"component Badge {
  slot tone : one-of calm loud ;
  slot dir : one-of ltr rtl ;
  slot open : bool ;
  slot items : list<text> ;
}"#,
            r#"layout Badge { Column [ badge ] {
  Text [ badge-tone ] ( content: tone )
  If ( when: ( tone == "loud" ) ) { Text [ badge-loud ] ( content: "L" ) }
  If ( when: ( tone == "calm" ) ) { Text [ badge-calm ] ( content: "C" ) }
  HostButton [ badge-button ] ( label: "b" , selected: ( tone == "calm" || open ) )
  HostTable [ badge-table ] ( dir: slot: dir ) { HostTableBody { Row { Box ( table-cell-role: data ) { Text ( content: "x" ) } } } }
  For ( each: slot: items , as: loud ) { Text [ badge-looped ] ( content: slot: tone ) }
} }"#,
        );
        write_component(&lib, "Panel", panel_mil, panel_mll);
        (tmp, LayoutPackageResolver::new(vec![pkgs]))
    }

    fn prop_value(root: &LayoutNode, part: &str, prop: &str) -> Option<LayoutPropValue> {
        props_of(root, part)
            .iter()
            .find(|p| p.name == prop)
            .map(|p| p.value.clone())
    }

    fn has_part(node: &LayoutNode, part: &str) -> bool {
        node.part_name.as_deref() == Some(part) || node.children.iter().any(|c| has_part(c, part))
    }

    /// Exploit: `tone: authToken` at a call site inside a package is not a
    /// value of `tone`, so it is an identifier, and Panel declares nothing
    /// by that name. Before, the `one-of` exemption let it through and
    /// Badge read it as React `{authToken}`.
    #[test]
    fn a_one_of_binding_that_is_not_a_declared_value_is_an_identifier() {
        let (_tmp, resolver) = badge_package(
            "component Panel { slot rows : list<text> ; }",
            "layout Panel { Badge ( tone: authToken , dir: ltr , open: false , items: slot: rows ) }",
        );
        let mut layout =
            consumer_layout("layout ProbeApp { pkg::mosaic-pkg-lib::Panel ( rows: slot: names ) }");

        let error = only(
            resolver
                .resolve(&mut layout)
                .expect_err("authToken is free"),
        );
        assert!(
            matches!(&error,
                LayoutResolveError::UndeclaredExpressionIdentifier { identifier, expression, .. }
                    if identifier == "authToken" && expression == "tone: authToken"),
            "{error:?}"
        );
    }

    /// `tone: loud` is the string "loud" everywhere in Badge: text in
    /// `content:`, a string in comparisons (which then fold, so React never
    /// sees TS2367's `"loud" == "calm"`), the value under a `For` that binds
    /// a variable called `loud`, and a `Keyword` again in the enum prop
    /// `dir:`.
    #[test]
    fn a_one_of_value_is_a_string_and_never_a_variable() {
        let (_tmp, resolver) = badge_package(
            "component Panel { slot is-open : bool ; slot rows : list<text> ; }",
            "layout Panel { Badge ( tone: loud , dir: rtl , open: slot: is-open , items: slot: rows ) }",
        );
        let mut layout = consumer_layout(
            "layout ProbeApp { pkg::mosaic-pkg-lib::Panel ( is-open: slot: flag , rows: slot: names ) }",
        );

        resolver.resolve(&mut layout).expect("resolves");
        let root = &layout.root;
        let text = |v: &str| Some(LayoutPropValue::String(v.to_string()));
        assert_eq!(prop_value(root, "badge-tone", "content"), text("loud"));
        assert_eq!(prop_value(root, "badge-looped", "content"), text("loud"));
        assert!(
            has_part(root, "badge-loud"),
            "( \"loud\" == \"loud\" ) keeps its branch"
        );
        assert!(
            !has_part(root, "badge-calm"),
            "( \"loud\" == \"calm\" ) drops its branch"
        );
        assert_eq!(
            prop_value(root, "badge-button", "selected"),
            Some(LayoutPropValue::Expr("( flag )".to_string()))
        );
        assert_eq!(
            prop_value(root, "badge-table", "dir"),
            Some(LayoutPropValue::Keyword("rtl".to_string()))
        );
    }

    /// Forwarding: Panel's `Badge ( tone: tone )` names Panel's own `tone`,
    /// which is not a value of Badge's. It becomes `slot: tone`, so Panel's
    /// binding reaches Badge. Before, it stayed `Keyword("tone")` and Badge
    /// read the consumer's `tone`.
    #[test]
    fn forwarding_a_one_of_slot_binds_through() {
        let (_tmp, resolver) = badge_package(
            r#"component Panel {
  slot tone : one-of calm loud ;
  slot dir : one-of ltr rtl ;
  slot rows : list<text> ;
}"#,
            "layout Panel { Badge ( tone: tone , dir: dir , open: false , items: slot: rows ) }",
        );
        let mut layout = consumer_layout(
            "layout ProbeApp { pkg::mosaic-pkg-lib::Panel ( tone: calm , dir: rtl , rows: slot: names ) }",
        );
        resolver.resolve(&mut layout).expect("resolves");
        let root = &layout.root;
        assert_eq!(
            prop_value(root, "badge-tone", "content"),
            Some(LayoutPropValue::String("calm".to_string()))
        );
        assert!(has_part(root, "badge-calm") && !has_part(root, "badge-loud"));
        assert_eq!(
            prop_value(root, "badge-table", "dir"),
            Some(LayoutPropValue::Keyword("rtl".to_string()))
        );
    }

    /// Tie-break: a declared value that also names one of the caller's
    /// slots is the value. Panel has a slot called `loud`; `tone: loud`
    /// still means the value `loud`.
    #[test]
    fn a_declared_value_wins_over_a_caller_slot_of_the_same_name() {
        let (_tmp, resolver) = badge_package(
            "component Panel { slot loud : text ; slot rows : list<text> ; }",
            "layout Panel { Badge ( tone: loud , dir: ltr , open: true , items: slot: rows ) }",
        );
        let mut layout = consumer_layout(
            r#"layout ProbeApp { pkg::mosaic-pkg-lib::Panel ( loud: "SLOT" , rows: slot: names ) }"#,
        );
        resolver.resolve(&mut layout).expect("resolves");
        assert_eq!(
            prop_value(&layout.root, "badge-tone", "content"),
            Some(LayoutPropValue::String("loud".to_string()))
        );
    }

    /// In the consumer's own scope a bare NAME that is not a value is the
    /// consumer's variable (here its loop binding) and stays one.
    #[test]
    fn a_consumer_loop_variable_bound_to_a_one_of_slot_stays_a_variable() {
        let (_tmp, resolver) = badge_package("component Panel { }", "layout Panel { Box { } }");
        let mut layout = consumer_layout(
            r#"layout ProbeApp { Column { For ( each: slot: tones , as: t ) {
  pkg::mosaic-pkg-lib::Badge ( tone: t , dir: ltr , open: false , items: slot: names )
} } }"#,
        );
        resolver.resolve(&mut layout).expect("resolves");
        assert_eq!(
            prop_value(&layout.root, "badge-tone", "content"),
            Some(LayoutPropValue::Keyword("t".to_string()))
        );
    }

    // ---- Bare names resolve lexically; inlining is hygienic (UI29 §3.4, 6f1m) ----
    //
    // A bare NAME means the nearest enclosing `For` binding, else the
    // component's own slot. The consumer's names (bound values and spliced
    // children) keep meaning the consumer's, even under a callee loop that
    // binds the same name.

    /// The `For` nodes of `node`'s subtree in document order, as their
    /// `(as, index)` bindings. A `For` cannot carry a part name, so tests
    /// find loops this way.
    fn loop_binders(node: &LayoutNode, out: &mut Vec<(String, Option<String>)>) {
        if node.tag == "For" {
            let binding = |name: &str| {
                node.props.iter().find_map(|p| match (&*p.name, &p.value) {
                    (n, LayoutPropValue::Keyword(v)) if n == name => Some(v.clone()),
                    _ => None,
                })
            };
            out.push((binding("as").expect("as:"), binding("index")));
        }
        for child in &node.children {
            loop_binders(child, out);
        }
    }

    fn binders(layout: &LayoutDef) -> Vec<(String, Option<String>)> {
        let mut out = Vec::new();
        loop_binders(&layout.root, &mut out);
        out
    }

    fn keyword(word: &str) -> Option<LayoutPropValue> {
        Some(LayoutPropValue::Keyword(word.to_string()))
    }

    /// The headline of 6f1m: a bare NAME naming an own slot is that slot,
    /// in either spelling and in any name position (here a primitive prop
    /// and a nested call site), and takes the call site's value exactly as
    /// `slot: NAME` would. Nothing named `display-name` survives inlining.
    #[test]
    fn an_own_slot_bare_name_takes_the_value_in_every_spelling_and_position() {
        let tmp = TempDir::new().unwrap();
        let pkgs = tmp.path().join("packages");
        fs::create_dir_all(&pkgs).unwrap();
        let lib = make_pkg(&pkgs, "mosaic-pkg-lib", "mosaic-pkg-lib", &["Card", "Tag"]);
        write_component(
            &lib,
            "Tag",
            "component Tag { slot label : text ; }",
            "layout Tag { Text [ tag ] ( content: label ) }",
        );
        write_component(
            &lib,
            "Card",
            "component Card { slot display-name : text ; }",
            r#"layout Card { Column [ card ] {
  Text [ card-kebab ] ( content: display-name )
  HostButton [ card-camel ] ( label: displayName )
  Tag ( label: display-name )
} }"#,
        );
        let resolver = LayoutPackageResolver::new(vec![pkgs]);
        let mut layout = consumer_layout(
            r#"layout ProbeApp { pkg::mosaic-pkg-lib::Card ( display-name: "Ada" ) }"#,
        );

        resolver.resolve(&mut layout).expect("resolves");
        let ada = Some(LayoutPropValue::String("Ada".to_string()));
        assert_eq!(prop_value(&layout.root, "card-kebab", "content"), ada);
        assert_eq!(prop_value(&layout.root, "card-camel", "label"), ada);
        assert_eq!(prop_value(&layout.root, "tag", "content"), ada);
    }

    /// Innermost wins: inside `For ( as: title )` the bare `title` is the
    /// loop variable; outside it, Card's own slot. The binding captures no
    /// consumer name, so it keeps its authored spelling.
    #[test]
    fn a_loop_binding_shadows_an_own_slot_bare_name_only_inside_its_body() {
        let (_tmp, resolver) = card_package(
            "component Card { slot title : text ; slot rows : list<text> ; }",
            r#"layout Card { Column [ card ] {
  Text [ card-title ] ( content: title )
  For ( each: slot: rows , as: title ) { Text [ card-row ] ( content: title ) }
} }"#,
        );
        let mut layout = consumer_layout(
            r#"layout ProbeApp { pkg::mosaic-pkg-lib::Card ( title: "Inbox" , rows: slot: items ) }"#,
        );

        resolver.resolve(&mut layout).expect("resolves");
        assert_eq!(
            prop_value(&layout.root, "card-title", "content"),
            Some(LayoutPropValue::String("Inbox".to_string()))
        );
        assert_eq!(
            prop_value(&layout.root, "card-row", "content"),
            keyword("title")
        );
        assert_eq!(binders(&layout), vec![("title".to_string(), None)]);
    }

    /// Hygiene: the consumer binds its loop variable `row` to Card's
    /// `title`, and Card reads `title` (bare, and in an expression) inside
    /// its own `For ( as: row )`. Card's binding is renamed, with its uses;
    /// the consumer's `row` reaches the body intact. The same holds when the
    /// value is the consumer's slot (`slot: row`), which every emitter
    /// writes as the identifier `row` too.
    #[test]
    fn a_callee_loop_never_captures_a_consumer_value() {
        let (_tmp, resolver) = card_package(
            "component Card { slot title : text ; slot rows : list<text> ; }",
            r#"layout Card { Column [ card ] {
  For ( each: slot: rows , as: row ) {
    Text [ card-title ] ( content: title )
    Text [ card-row ] ( content: row )
    HostButton [ card-match ] ( label: "m" , selected: ( row == title ) )
  }
} }"#,
        );
        for (value, landed) in [
            ("row", LayoutPropValue::Keyword("row".to_string())),
            ("slot: row", LayoutPropValue::SlotRef("row".to_string())),
        ] {
            let mut layout = consumer_layout(&format!(
                "layout ProbeApp {{ Column {{ For ( each: slot: items , as: row ) {{
  pkg::mosaic-pkg-lib::Card ( title: {value} , rows: slot: items )
}} }} }}"
            ));

            resolver.resolve(&mut layout).expect("resolves");
            assert_eq!(
                binders(&layout),
                vec![("row".to_string(), None), ("row-in1".to_string(), None)],
                "{value}"
            );
            assert_eq!(
                prop_value(&layout.root, "card-title", "content"),
                Some(landed),
                "{value}"
            );
            assert_eq!(
                prop_value(&layout.root, "card-row", "content"),
                keyword("row-in1")
            );
            assert_eq!(
                prop_value(&layout.root, "card-match", "selected"),
                Some(LayoutPropValue::Expr("( rowIn1 == row )".to_string()))
            );
        }
    }

    /// The `index:` binding is renamed the same way, and on its own: `as:`
    /// captures nothing here, so it keeps its name.
    #[test]
    fn a_capturing_index_binding_is_renamed_alone() {
        let (_tmp, resolver) = card_package(
            "component Card { slot title : text ; slot rows : list<text> ; }",
            r#"layout Card { Column [ card ] {
  For ( each: slot: rows , as: row , index: i ) {
    Text [ card-title ] ( content: title )
    Text [ card-index ] ( content: i )
  }
} }"#,
        );
        let mut layout = consumer_layout(
            "layout ProbeApp { Column { For ( each: slot: items , as: item , index: i ) {
  pkg::mosaic-pkg-lib::Card ( title: i , rows: slot: items )
} } }",
        );

        resolver.resolve(&mut layout).expect("resolves");
        assert_eq!(
            binders(&layout),
            vec![
                ("item".to_string(), Some("i".to_string())),
                ("row".to_string(), Some("i-in1".to_string())),
            ]
        );
        assert_eq!(
            prop_value(&layout.root, "card-title", "content"),
            keyword("i")
        );
        assert_eq!(
            prop_value(&layout.root, "card-index", "content"),
            keyword("i-in1")
        );
    }

    /// Children the caller splices into a mount inside a callee loop are the
    /// caller's, so they are not captured either. A mount outside every
    /// loop needs no rename, and gets none.
    #[test]
    fn spliced_children_are_never_captured_by_a_callee_loop() {
        let consumer = r#"layout ProbeApp { Column { For ( each: slot: items , as: row ) {
  pkg::mosaic-pkg-lib::Card ( rows: slot: items ) { Text [ app-row ] ( content: row ) }
} } }"#;
        for (mount_in_loop, card_binder) in [(true, "row-in1"), (false, "row")] {
            let body = if mount_in_loop {
                "For ( each: slot: rows , as: row ) { Text [ card-row ] ( content: row ) Box { slot: children } }"
            } else {
                "For ( each: slot: rows , as: row ) { Text [ card-row ] ( content: row ) } Box { slot: children }"
            };
            let (_tmp, resolver) = card_package(
                "component Card { slot rows : list<text> ; slot children : list<node> ; }",
                &format!("layout Card {{ Column [ card ] {{ {body} }} }}"),
            );
            let mut layout = consumer_layout(consumer);

            resolver.resolve(&mut layout).expect("resolves");
            assert_eq!(
                binders(&layout),
                vec![("row".to_string(), None), (card_binder.to_string(), None)]
            );
            assert_eq!(
                prop_value(&layout.root, "app-row", "content"),
                keyword("row")
            );
            assert_eq!(
                prop_value(&layout.root, "card-row", "content"),
                keyword(card_binder)
            );
        }
    }

    /// What a rename leaves alone: a literal of the same spelling (`kind:
    /// line`), a `slot:` reference, and the body of a nested `For` that binds
    /// the name again. The nested loop's `each:` is evaluated outside it, so
    /// it reads the renamed outer variable.
    #[test]
    fn a_rename_stops_at_literals_slot_refs_and_a_rebinding_loop() {
        let (_tmp, resolver) = card_package(
            "component Card { slot title : text ; slot line : text = \"l\" ; slot grid : list<list<text>> ; }",
            r#"layout Card { Column [ card ] {
  For ( each: slot: grid , as: line ) {
    Path [ card-path ] ( kind: line , x1: 0 , y1: 0 , x2: 1 , y2: 1 )
    Text [ card-title ] ( content: title )
    Text [ card-slot ] ( content: slot: line )
    For ( each: line , as: line ) { Text [ card-inner ] ( content: line ) }
  }
} }"#,
        );
        let mut layout = consumer_layout(
            "layout ProbeApp { Column { For ( each: slot: items , as: line ) {
  pkg::mosaic-pkg-lib::Card ( title: line , grid: slot: cells )
} } }",
        );

        resolver.resolve(&mut layout).expect("resolves");
        assert_eq!(
            binders(&layout),
            vec![
                ("line".to_string(), None),
                ("line-in1".to_string(), None),
                ("line".to_string(), None),
            ]
        );
        assert_eq!(
            prop_value(&layout.root, "card-path", "kind"),
            keyword("line")
        );
        assert_eq!(
            prop_value(&layout.root, "card-title", "content"),
            keyword("line")
        );
        assert_eq!(
            prop_value(&layout.root, "card-slot", "content"),
            Some(LayoutPropValue::String("l".to_string()))
        );
        assert_eq!(
            prop_value(&layout.root, "card-inner", "content"),
            keyword("line")
        );
        let mut inner_each = None;
        visit_nodes(&layout.root, &mut |node: &LayoutNode| {
            if node.tag == "For"
                && node
                    .children
                    .iter()
                    .any(|c| c.part_name.as_deref() == Some("card-inner"))
            {
                inner_each = node
                    .props
                    .iter()
                    .find(|p| p.name == "each")
                    .map(|p| p.value.clone());
            }
        });
        assert_eq!(inner_each, keyword("line-in1"));
    }

    /// Names match in camelCase, the identifier every emitter writes, so
    /// `as: my-row` captures a consumer `myRow`. The fresh name skips one the
    /// callee already uses (`my-row-in1`), and a loop that captures nothing
    /// keeps its name.
    #[test]
    fn capture_is_judged_in_camel_case_and_fresh_names_are_unused() {
        let (_tmp, resolver) = card_package(
            "component Card { slot title : text ; slot rows : list<text> ; }",
            r#"layout Card { Column [ card ] {
  For ( each: slot: rows , as: my-row ) {
    Text [ card-a ] ( content: title )
    Text [ card-b ] ( content: my-row )
  }
  For ( each: slot: rows , as: my-row-in1 ) { Text [ card-c ] ( content: my-row-in1 ) }
} }"#,
        );
        let mut layout = consumer_layout(
            "layout ProbeApp { Column { For ( each: slot: items , as: myRow ) {
  pkg::mosaic-pkg-lib::Card ( title: myRow , rows: slot: items )
} } }",
        );

        resolver.resolve(&mut layout).expect("resolves");
        assert_eq!(
            binders(&layout),
            vec![
                ("myRow".to_string(), None),
                ("my-row-in2".to_string(), None),
                ("my-row-in1".to_string(), None),
            ]
        );
        assert_eq!(
            prop_value(&layout.root, "card-a", "content"),
            keyword("myRow")
        );
        assert_eq!(
            prop_value(&layout.root, "card-b", "content"),
            keyword("my-row-in2")
        );
        assert_eq!(
            prop_value(&layout.root, "card-c", "content"),
            keyword("my-row-in1")
        );
    }

    /// Nested inlining: Panel's loop `calm` would capture the consumer's
    /// `calm` that Panel passes on to Badge, so it is renamed. At Badge's
    /// call site, `tone: calm` is a declared `one-of` value, a literal and
    /// not a use of the loop variable, so it stays `calm` and reaches Badge
    /// as the string.
    #[test]
    fn hygiene_holds_through_nested_inlining_and_skips_one_of_values() {
        let tmp = TempDir::new().unwrap();
        let pkgs = tmp.path().join("packages");
        fs::create_dir_all(&pkgs).unwrap();
        let lib = make_pkg(
            &pkgs,
            "mosaic-pkg-lib",
            "mosaic-pkg-lib",
            &["Panel", "Badge"],
        );
        write_component(
            &lib,
            "Badge",
            "component Badge { slot label : text ; slot tone : one-of calm loud ; }",
            r#"layout Badge { Column [ badge ] {
  Text [ badge-label ] ( content: label )
  Text [ badge-tone ] ( content: tone )
} }"#,
        );
        write_component(
            &lib,
            "Panel",
            "component Panel { slot title : text ; slot rows : list<text> ; }",
            r#"layout Panel { Column [ panel ] {
  For ( each: slot: rows , as: calm ) {
    Text [ panel-row ] ( content: calm )
    Badge ( label: title , tone: calm )
  }
} }"#,
        );
        let resolver = LayoutPackageResolver::new(vec![pkgs]);
        let mut layout = consumer_layout(
            "layout ProbeApp { Column { For ( each: slot: items , as: calm ) {
  pkg::mosaic-pkg-lib::Panel ( title: calm , rows: slot: items )
} } }",
        );

        resolver.resolve(&mut layout).expect("resolves");
        assert_eq!(
            binders(&layout),
            vec![("calm".to_string(), None), ("calm-in1".to_string(), None)]
        );
        assert_eq!(
            prop_value(&layout.root, "panel-row", "content"),
            keyword("calm-in1")
        );
        assert_eq!(
            prop_value(&layout.root, "badge-label", "content"),
            keyword("calm")
        );
        assert_eq!(
            prop_value(&layout.root, "badge-tone", "content"),
            Some(LayoutPropValue::String("calm".to_string()))
        );
    }

    #[test]
    fn constant_expressions_fold_only_what_every_backend_agrees_on() {
        let cases = [
            (
                r#"( "loud" == "calm" )"#,
                FoldOutcome::Value(LayoutPropValue::Keyword("false".into())),
            ),
            (
                r#"( "calm" == "calm" )"#,
                FoldOutcome::Value(LayoutPropValue::Keyword("true".into())),
            ),
            (r#"( "a" != "b" && x )"#, FoldOutcome::Text("( x )".into())),
            (
                r#"( "a" == "b" || x . y [ 0 ] )"#,
                FoldOutcome::Text("( x . y [ 0 ] )".into()),
            ),
            (
                r#"( x || "a" == "b" )"#,
                FoldOutcome::Text("( x || false )".into()),
            ),
            (
                "( ! ( 2 > 1 ) )",
                FoldOutcome::Value(LayoutPropValue::Keyword("false".into())),
            ),
            (r#"( "a" == 1 )"#, FoldOutcome::Unchanged),
            ("( x == 1 )", FoldOutcome::Unchanged),
            (r#"( "q\"uote" )"#, FoldOutcome::Unchanged),
            ("( slot : open && true )", FoldOutcome::Unchanged),
            (
                "( true && slot : open )",
                FoldOutcome::Text("( slot : open )".into()),
            ),
            ("( 1 = 2 )", FoldOutcome::Unchanged),
        ];
        for (expr, expected) in cases {
            assert_eq!(fold_expression(expr), expected, "{expr}");
        }
    }

    // ---- Version requirements (mosaic-package-publishing-v1 §7.4) ----

    /// A search path holding `mosaic-pkg-kit` at `kit_version`, and a
    /// consumer at `<tmp>/user` that requires it as `requirement`.
    fn versioned_world(kit_version: &str, requirement: &str) -> (TempDir, PathBuf, PathBuf) {
        let tmp = TempDir::new().unwrap();
        let pkgs = tmp.path().join("packages");
        let kit = pkgs.join("mosaic-pkg-kit");
        fs::create_dir_all(&kit).unwrap();
        write_versioned_manifest(&kit, "mosaic-pkg-kit", kit_version, &["Kit"], &[]);
        write_component(
            &kit,
            "Kit",
            "component Kit { }",
            "layout Kit { Text [ kit ] ( content: \"kit\" ) }",
        );
        let user = tmp.path().join("user");
        fs::create_dir_all(&user).unwrap();
        write_manifest(&user, "user-app", &[], &[("mosaic-pkg-kit", requirement)]);
        (tmp, pkgs, user)
    }

    fn build_mismatch(kit_version: &str, requirement: &str) -> VersionMismatch {
        let (_tmp, pkgs, user) = versioned_world(kit_version, requirement);
        match build(&user, &[pkgs]) {
            Err(ResolveError::VersionMismatch(mismatch)) => *mismatch,
            other => panic!("expected VersionMismatch, got {other:?}"),
        }
    }

    #[test]
    fn build_accepts_a_caret_compatible_dependency() {
        for (found, requirement) in [
            ("0.16.0", "0.16.0"),
            ("0.16.3", "0.16.0"),
            ("1.9.0", "1.2.3"),
            ("0.16.0", "=0.16.0"),
            ("1.0.0", "1.0.0-rc.1"),
        ] {
            let (_tmp, pkgs, user) = versioned_world(found, requirement);
            let r = build(&user, &[pkgs])
                .unwrap_or_else(|e| panic!("{requirement:?} should accept {found}: {e}"));
            assert!(r.knows("Kit"));
        }
    }

    #[test]
    fn build_rejects_a_caret_incompatible_dependency_and_names_both_ends() {
        // The exact shape of the stale toolkit pins this check exists for.
        let mismatch = build_mismatch("0.16.0", "0.11.0");
        assert_eq!(mismatch.dependent, "user-app");
        assert_eq!(mismatch.dependency, "mosaic-pkg-kit");
        assert_eq!(mismatch.requirement.to_string(), "0.11.0");
        assert_eq!(mismatch.found, "0.16.0");
        assert!(mismatch.found_at.ends_with("mosaic-pkg-kit"));
        assert!(mismatch.found_at.is_absolute());
        assert!(mismatch
            .dependent_manifest
            .ends_with("user/mosaic-package.toml"));

        let message = ResolveError::VersionMismatch(Box::new(mismatch)).to_string();
        for needle in [
            "user-app requires mosaic-pkg-kit \"0.11.0\" (>=0.11.0, <0.12.0)",
            "found mosaic-pkg-kit 0.16.0",
            "update the requirement in",
        ] {
            assert!(
                message.contains(needle),
                "{needle:?} missing from: {message}"
            );
        }

        // An older dependency than required fails too, and so does crossing
        // a major version.
        assert_eq!(build_mismatch("0.15.9", "0.16.0").found, "0.15.9");
        assert_eq!(build_mismatch("2.0.0", "1.2.3").found, "2.0.0");
    }

    #[test]
    fn build_rejects_an_exact_mismatch() {
        let mismatch = build_mismatch("0.16.1", "=0.16.0");
        assert_eq!(mismatch.requirement.range(), "=0.16.0");
        assert!(mismatch.to_string().contains("\"=0.16.0\" (=0.16.0)"));
    }

    #[test]
    fn build_never_matches_an_unrequested_pre_release() {
        let mismatch = build_mismatch("0.17.0-rc.1", "0.16.0");
        assert_eq!(mismatch.found, "0.17.0-rc.1");
        build_mismatch("0.16.1-beta", "0.16.0");
    }

    #[test]
    fn build_still_reports_a_missing_dependency_as_not_found() {
        let (_tmp, _pkgs, user) = versioned_world("0.1.0", "0.1.0");
        let err = build(&user, &[]).expect_err("nothing on the search path");
        assert!(
            matches!(err, ResolveError::DependencyNotFound { ref package, .. } if package == "mosaic-pkg-kit"),
            "got {err:?}"
        );
    }

    #[test]
    fn check_dependencies_covers_the_consumer() {
        for (found, requirement, ok) in [
            ("0.16.3", "0.16.0", true),
            ("0.16.0", "=0.16.0", true),
            ("0.16.0", "0.11.0", false),
            ("0.16.1", "=0.16.0", false),
        ] {
            let (_tmp, pkgs, user) = versioned_world(found, requirement);
            let manifest_path = user.join("mosaic-package.toml");
            let manifest = mosaic_package_manifest::parse_path(&manifest_path).unwrap();
            let result = LayoutPackageResolver::new(vec![pkgs])
                .check_dependencies(&manifest, &manifest_path);
            match (ok, result) {
                (true, Ok(())) => {}
                (false, Err(LayoutResolveError::VersionMismatch(mismatch))) => {
                    assert_eq!(mismatch.dependent, "user-app");
                    assert_eq!(mismatch.found, found);
                    assert_eq!(mismatch.dependent_manifest, manifest_path);
                }
                (ok, other) => panic!("{requirement:?} vs {found}: ok={ok}, got {other:?}"),
            }
        }
    }

    #[test]
    fn check_dependencies_leaves_a_missing_dependency_to_the_reference() {
        // Not on the search path: no version to compare, and no error until a
        // layout actually references it (that is Phase 1b's rule to change).
        let (_tmp, _pkgs, user) = versioned_world("0.1.0", "0.1.0");
        let manifest_path = user.join("mosaic-package.toml");
        let manifest = mosaic_package_manifest::parse_path(&manifest_path).unwrap();
        LayoutPackageResolver::new(vec![])
            .check_dependencies(&manifest, &manifest_path)
            .expect("a missing dependency is not a version mismatch");

        let mut layout = consumer_layout("layout Demo { pkg::mosaic-pkg-kit::Kit }");
        let err = LayoutPackageResolver::new(vec![])
            .resolve(&mut layout)
            .expect_err("the reference still fails");
        assert!(
            matches!(err, LayoutResolveError::PackageNotFound { ref package } if package == "mosaic-pkg-kit"),
            "got {err:?}"
        );
    }

    /// `mosaic-pkg-mid` (exports `Mid`, which mounts `pkg::mosaic-pkg-leaf::Leaf`)
    /// requires `mosaic-pkg-leaf` as `requirement`; the leaf is at
    /// `leaf_version`.
    fn transitive_world(leaf_version: &str, requirement: &str) -> (TempDir, PathBuf) {
        let tmp = TempDir::new().unwrap();
        let pkgs = tmp.path().join("packages");
        let leaf = pkgs.join("mosaic-pkg-leaf");
        fs::create_dir_all(&leaf).unwrap();
        write_versioned_manifest(&leaf, "mosaic-pkg-leaf", leaf_version, &["Leaf"], &[]);
        write_component(
            &leaf,
            "Leaf",
            "component Leaf { }",
            "layout Leaf { Text [ leaf ] ( content: \"leaf\" ) }",
        );
        let mid = pkgs.join("mosaic-pkg-mid");
        fs::create_dir_all(&mid).unwrap();
        write_manifest(
            &mid,
            "mosaic-pkg-mid",
            &["Mid"],
            &[("mosaic-pkg-leaf", requirement)],
        );
        write_component(
            &mid,
            "Mid",
            "component Mid { }",
            "layout Mid { Column [ mid ] { pkg::mosaic-pkg-leaf::Leaf } }",
        );
        (tmp, pkgs)
    }

    #[test]
    fn the_layout_inliner_checks_every_package_it_inlines_from() {
        let (_tmp, pkgs) = transitive_world("0.2.0", "0.2.0");
        let mut layout = consumer_layout("layout Demo { pkg::mosaic-pkg-mid::Mid }");
        LayoutPackageResolver::new(vec![pkgs])
            .resolve(&mut layout)
            .expect("a satisfied requirement inlines as before");
        assert!(first_qualified_tag(&layout.root).is_none());

        for (leaf_version, requirement) in [("0.3.0", "0.2.0"), ("0.2.1", "=0.2.0")] {
            let (_tmp, pkgs) = transitive_world(leaf_version, requirement);
            let mut layout = consumer_layout("layout Demo { pkg::mosaic-pkg-mid::Mid }");
            let err = LayoutPackageResolver::new(vec![pkgs])
                .resolve(&mut layout)
                .expect_err("the middle package's requirement is not met");
            match err {
                LayoutResolveError::VersionMismatch(mismatch) => {
                    assert_eq!(mismatch.dependent, "mosaic-pkg-mid");
                    assert_eq!(mismatch.dependency, "mosaic-pkg-leaf");
                    assert_eq!(mismatch.found, leaf_version);
                    assert!(mismatch
                        .dependent_manifest
                        .ends_with("mosaic-pkg-mid/mosaic-package.toml"));
                }
                other => panic!("expected VersionMismatch, got {other:?}"),
            }
        }
    }

    // ---- Undeclared package references (publishing-v1 §10 Phase 1b) ----
    //
    // Fixture: `packages/` holds `mosaic-pkg-lib` (exports `Card`, no slots)
    // and `mosaic-pkg-other` (exports `Chip`), both at 0.1.0. The consumer
    // is `probe-app` in `apps/probe-app`, whose `[dependencies]` each test
    // chooses.

    struct DeclFixture {
        _tmp: TempDir,
        pkgs: PathBuf,
        app: PathBuf,
    }

    impl DeclFixture {
        fn new() -> Self {
            let tmp = TempDir::new().unwrap();
            let pkgs = tmp.path().join("packages");
            fs::create_dir_all(&pkgs).unwrap();
            let lib = make_pkg(&pkgs, "mosaic-pkg-lib", "mosaic-pkg-lib", &["Card"]);
            write_component(
                &lib,
                "Card",
                "component Card { }",
                "layout Card { Column [ card ] }",
            );
            let other = make_pkg(&pkgs, "mosaic-pkg-other", "mosaic-pkg-other", &["Chip"]);
            write_component(
                &other,
                "Chip",
                "component Chip { }",
                "layout Chip { Row [ chip ] }",
            );
            let app = tmp.path().join("apps/probe-app");
            fs::create_dir_all(&app).unwrap();
            Self {
                _tmp: tmp,
                pkgs,
                app,
            }
        }

        /// A resolver whose consumer is `probe-app` declaring `deps`.
        fn resolver(&self, deps: &[(&str, &str)]) -> LayoutPackageResolver {
            write_manifest(&self.app, "probe-app", &["ProbeApp"], deps);
            let manifest_path = self.app.join("mosaic-package.toml");
            let manifest = mosaic_package_manifest::parse_path(&manifest_path).unwrap();
            LayoutPackageResolver::new(vec![self.pkgs.clone()])
                .with_consumer(&manifest, &manifest_path)
        }

        fn app_manifest(&self) -> PathBuf {
            self.app.join("mosaic-package.toml")
        }
    }

    /// The `(manifest, package)` of every `UndeclaredPackageReference` in
    /// `error`, in report order, and how many other errors it holds.
    fn undeclared(error: &LayoutResolveError) -> (Vec<(PathBuf, String)>, usize) {
        let errors = match error {
            LayoutResolveError::Multiple { errors, .. } => errors.as_slice(),
            single => std::slice::from_ref(single),
        };
        let mut found = Vec::new();
        let mut others = 0;
        for error in errors {
            match error {
                LayoutResolveError::UndeclaredPackageReference(reference) => {
                    found.push((reference.manifest_path.clone(), reference.package.clone()))
                }
                _ => others += 1,
            }
        }
        (found, others)
    }

    /// A consumer that mounts a package its manifest does not declare is
    /// refused, before anything is substituted, naming the manifest to fix
    /// and the version on the search path.
    #[test]
    fn an_undeclared_package_reference_is_refused() {
        let fixture = DeclFixture::new();
        let resolver = fixture.resolver(&[]);
        let mut layout = consumer_layout(
            "layout ProbeApp { Column [ app-root ] { pkg::mosaic-pkg-lib::Card [ hero ] } }",
        );

        let error = resolver
            .resolve(&mut layout)
            .expect_err("lib is undeclared");
        assert_eq!(
            error,
            LayoutResolveError::UndeclaredPackageReference(Box::new(UndeclaredPackageReference {
                consumer: "ProbeApp".to_string(),
                package: "mosaic-pkg-lib".to_string(),
                component: "Card".to_string(),
                call_site: "Column[app-root] > pkg::mosaic-pkg-lib::Card[hero]".to_string(),
                manifest_path: fixture.app_manifest(),
                found_version: Some("0.1.0".to_string()),
            }))
        );
        assert_eq!(
            error.to_string(),
            format!(
                "`ProbeApp` mounts `pkg::mosaic-pkg-lib::Card` at \
                 Column[app-root] > pkg::mosaic-pkg-lib::Card[hero], but `mosaic-pkg-lib` \
                 is not a declared dependency; add `mosaic-pkg-lib = \"0.1.0\"` to \
                 [dependencies] in {}",
                fixture.app_manifest().display()
            )
        );
        assert_eq!(
            first_qualified_tag(&layout.root),
            Some("pkg::mosaic-pkg-lib::Card")
        );
    }

    /// The same reference, declared, resolves.
    #[test]
    fn a_declared_package_reference_resolves() {
        let fixture = DeclFixture::new();
        let resolver = fixture.resolver(&[("mosaic-pkg-lib", "0.1.0")]);
        let mut layout = consumer_layout(
            "layout ProbeApp { Column [ app-root ] { pkg::mosaic-pkg-lib::Card } }",
        );

        resolver.resolve(&mut layout).expect("lib is declared");
        assert_eq!(first_qualified_tag(&layout.root), None);
    }

    /// A package's own layout may name its own exports as `pkg::<self>::C`,
    /// the form the artifact builder rewrites bare sibling references to,
    /// and its components may mount siblings by bare name.
    #[test]
    fn a_self_reference_needs_no_declaration() {
        let fixture = DeclFixture::new();
        let lib = fixture.pkgs.join("mosaic-pkg-lib");
        write_manifest(&lib, "mosaic-pkg-lib", &["Card", "Badge", "Panel"], &[]);
        write_component(
            &lib,
            "Badge",
            "component Badge { }",
            "layout Badge { Text ( content: \"b\" ) }",
        );
        // Nested: a component of the package mounting a sibling bare.
        write_component(
            &lib,
            "Panel",
            "component Panel { }",
            "layout Panel { Column { Badge } }",
        );
        let manifest_path = lib.join("mosaic-package.toml");
        let manifest = mosaic_package_manifest::parse_path(&manifest_path).unwrap();
        let resolver = LayoutPackageResolver::new(vec![fixture.pkgs.clone()])
            .with_consumer(&manifest, &manifest_path);
        let mut layout = consumer_layout(
            "layout Card { Column [ card ] { pkg::mosaic-pkg-lib::Badge pkg::mosaic-pkg-lib::Panel } }",
        );

        resolver
            .resolve(&mut layout)
            .expect("self-references are allowed");
        assert_eq!(first_qualified_tag(&layout.root), None);
    }

    /// A resolver with no consumer manifest has nothing to check the
    /// consumer's own references against, so it accepts them, as before.
    #[test]
    fn without_a_consumer_manifest_the_consumer_is_unchecked() {
        let fixture = DeclFixture::new();
        let resolver = LayoutPackageResolver::new(vec![fixture.pkgs.clone()]);
        let mut layout = consumer_layout("layout ProbeApp { pkg::mosaic-pkg-lib::Card }");

        resolver
            .resolve(&mut layout)
            .expect("no declared set to check against");
    }

    /// A reference inside a package component is checked against that
    /// package's own manifest, with or without a consumer manifest, and
    /// reported against that component.
    #[test]
    fn a_nested_undeclared_reference_names_the_nested_manifest() {
        let fixture = DeclFixture::new();
        let outer = make_pkg(
            &fixture.pkgs,
            "mosaic-pkg-outer",
            "mosaic-pkg-outer",
            &["Shell"],
        );
        write_component(
            &outer,
            "Shell",
            "component Shell { }",
            "layout Shell { Column [ shell ] { Row { pkg::mosaic-pkg-lib::Card } } }",
        );
        let outer_manifest = outer.join("mosaic-package.toml");
        let expected =
            LayoutResolveError::UndeclaredPackageReference(Box::new(UndeclaredPackageReference {
                consumer: "pkg::mosaic-pkg-outer::Shell".to_string(),
                package: "mosaic-pkg-lib".to_string(),
                component: "Card".to_string(),
                call_site: "Column[shell] > Row#1 > pkg::mosaic-pkg-lib::Card#1".to_string(),
                manifest_path: outer_manifest.clone(),
                found_version: Some("0.1.0".to_string()),
            }));

        // The consumer declares outer, which is fine; outer does not
        // declare lib, which is not.
        let resolver = fixture.resolver(&[("mosaic-pkg-outer", "0.1.0")]);
        let mut layout = consumer_layout("layout ProbeApp { pkg::mosaic-pkg-outer::Shell }");
        assert_eq!(
            resolver.resolve(&mut layout).expect_err("outer → lib"),
            expected
        );

        // A resolver without a consumer manifest still checks the nested one.
        let bare = LayoutPackageResolver::new(vec![fixture.pkgs.clone()]);
        let mut layout = consumer_layout("layout ProbeApp { pkg::mosaic-pkg-outer::Shell }");
        assert_eq!(
            bare.resolve(&mut layout).expect_err("outer → lib"),
            expected
        );

        // Declaring it in outer's manifest fixes it.
        write_manifest(
            &outer,
            "mosaic-pkg-outer",
            &["Shell"],
            &[("mosaic-pkg-lib", "0.1.0")],
        );
        let fixed = LayoutPackageResolver::new(vec![fixture.pkgs.clone()]);
        let mut layout = consumer_layout("layout ProbeApp { pkg::mosaic-pkg-outer::Shell }");
        fixed.resolve(&mut layout).expect("outer declares lib");
    }

    /// Every undeclared package is reported in one build, once per
    /// manifest however many call sites name it, beside the other errors
    /// the same walk finds: a missing package, and a missing binding.
    #[test]
    fn undeclared_references_are_reported_together_once_each() {
        let fixture = DeclFixture::new();
        let lib = fixture.pkgs.join("mosaic-pkg-lib");
        write_component(
            &lib,
            "Card",
            "component Card { slot title : text ; }",
            "layout Card { Text ( content: slot: title ) }",
        );
        let resolver = fixture.resolver(&[]);
        let mut layout = consumer_layout(
            r#"layout ProbeApp { Column [ app-root ] {
  pkg::mosaic-pkg-lib::Card ( title: "one" )
  pkg::mosaic-pkg-other::Chip
  pkg::mosaic-pkg-lib::Card
  pkg::mosaic-pkg-other::Chip
  pkg::mosaic-pkg-gone::Thing
} }"#,
        );

        let error = resolver.resolve(&mut layout).expect_err("three undeclared");
        let manifest = fixture.app_manifest();
        assert_eq!(
            undeclared(&error),
            (
                vec![
                    (manifest.clone(), "mosaic-pkg-lib".to_string()),
                    (manifest.clone(), "mosaic-pkg-other".to_string()),
                    (manifest, "mosaic-pkg-gone".to_string()),
                ],
                // The unbound `title` of the second Card, and gone's
                // PackageNotFound.
                2
            )
        );
        let LayoutResolveError::Multiple { errors, omitted } = &error else {
            panic!("expected Multiple, got {error:?}");
        };
        assert_eq!(*omitted, 0);
        assert!(matches!(
            &errors[2],
            LayoutResolveError::SlotBindingMissing { slot, .. } if slot == "title"
        ));
        // Gone is not on the search path, so no version can be suggested.
        assert!(matches!(
            &errors[3],
            LayoutResolveError::UndeclaredPackageReference(reference)
                if reference.package == "mosaic-pkg-gone" && reference.found_version.is_none()
        ));
        assert!(errors[3]
            .to_string()
            .contains("add `mosaic-pkg-gone = \"<version>\"`"));
        assert_eq!(
            errors[4],
            LayoutResolveError::PackageNotFound {
                package: "mosaic-pkg-gone".to_string()
            }
        );
    }

    // ---- The repository's own packages, apps and manifests ----

    /// `code/` in this checkout: this crate is `code/packages/rust/<crate>`.
    fn repository_code_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../..")
            .canonicalize()
            .expect("code/ exists")
    }

    /// Every `mosaic-package.toml` under `dir`, skipping build output and
    /// installed dependencies (which may hold copies of the same files).
    fn collect_manifests(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_dir() {
                if name.starts_with('.')
                    || name == "target"
                    || name.starts_with("target-")
                    || name == "node_modules"
                    || name == "build"
                    || name == "dist"
                {
                    continue;
                }
                collect_manifests(&path, out);
            } else if file_type.is_file() && name == "mosaic-package.toml" {
                out.push(path);
            }
        }
    }

    /// Every layout of every exported component in the repository binds
    /// every required slot of every package component it mounts, and every
    /// exported component passes the callee scope check (no free names in
    /// its expressions, no read of its child-mount slot outside the mount).
    ///
    /// The latent-capture guard: before `SlotBindingMissing`, a consumer
    /// could leave a required slot unbound and still build, if it happened
    /// to have a slot of the same name (P3) or the package read the slot
    /// only in an expression (P12). This runs the check on each layout
    /// (`<C>.mll` and every `<C>.<variant>.mll`) as a package build sees it:
    /// local sibling references qualified first, then searched for in the
    /// package's parent directory, `code/packages` and `code/packages/mosaic`.
    /// The check descends into every package layout it reaches, so packages
    /// are covered as callees as well as consumers.
    ///
    /// When it was added, it found no layout in the repository relying on
    /// an unbound required slot, and no export with a scope error.
    ///
    /// It is also the undeclared-reference guard (publishing-v1 §10
    /// Phase 1b): each layout is checked with its own package's manifest
    /// as the consumer, and every package layout it reaches against that
    /// package's manifest, so a `pkg::P::` reference that neither names its
    /// own package nor a declared dependency fails here, naming the
    /// manifest. When that check was added, every reference in the
    /// repository was already declared.
    #[test]
    fn every_repository_layout_binds_every_required_slot() {
        let code = repository_code_root();
        let mut manifests = Vec::new();
        collect_manifests(&code, &mut manifests);
        manifests.sort();
        assert!(
            manifests.len() >= 40,
            "expected the repository's ~50 manifests, found {} under {}",
            manifests.len(),
            code.display()
        );

        let packages = code.join("packages");
        let mut resolved_layouts = 0;
        let mut call_sites = 0;
        let mut scoped_components = 0;
        let mut failures = Vec::new();
        for manifest_path in &manifests {
            let Ok(manifest) = mosaic_package_manifest::parse_path(manifest_path) else {
                // Unparseable manifests are another test's business.
                continue;
            };
            let package_root = manifest_path.parent().unwrap();
            let src = package_root.join("src");
            // The package's own manifest is the consumer, so its layouts'
            // `pkg::` references are checked against its `[dependencies]`
            // (Phase 1b) as a package build checks them.
            let resolver = LayoutPackageResolver::new(vec![
                package_root.parent().unwrap().to_path_buf(),
                packages.clone(),
                packages.join("mosaic"),
            ])
            .with_consumer(&manifest, manifest_path);
            for component in &manifest.components.exports {
                // Every export, mounted or not, must pass the callee scope
                // check: it is what any future consumer would inline.
                match resolver.resolve_component(&manifest.package.name, component) {
                    Ok(_) => scoped_components += 1,
                    Err(e @ LayoutResolveError::UndeclaredExpressionIdentifier { .. })
                    | Err(e @ LayoutResolveError::ChildMountSlotReferenced { .. })
                    | Err(e @ LayoutResolveError::Multiple { .. }) => {
                        failures.push(format!("{}:\n  {e}", package_root.display()));
                    }
                    // Not compiling on its own is the package build's business.
                    Err(_) => {}
                }
                // A component that does not compile on its own is its package
                // build's failure to report; here it is skipped. The count
                // assertions below catch a walk that skips everything.
                let Ok(mil) = fs::read_to_string(src.join(format!("{component}.mil"))) else {
                    continue;
                };
                let Ok(model) = mosmodel_compiler::compile(&mil) else {
                    continue;
                };
                let mut layouts: Vec<PathBuf> = fs::read_dir(&src)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .map(|entry| entry.path())
                    .filter(|path| {
                        let name = path.file_name().unwrap().to_string_lossy();
                        name == format!("{component}.mll")
                            || (name.starts_with(&format!("{component}."))
                                && name.ends_with(".mll")
                                && name.matches('.').count() == 2)
                    })
                    .collect();
                layouts.sort();
                for layout_path in layouts {
                    let source = fs::read_to_string(&layout_path).unwrap();
                    let Ok(mut out) =
                        moslayout_compiler::compile(&source, Some(&model.descriptor_json))
                    else {
                        continue;
                    };
                    qualify_local_refs_except(
                        &mut out.def.root,
                        component,
                        &manifest.package.name,
                        &manifest.components.exports,
                    );
                    resolved_layouts += 1;
                    call_sites += count_package_refs(&out.def.root);
                    if let Err(e) = resolver
                        .check_required_bindings(&out.def, &mut Spent::new(ResolveBudget::DEFAULT))
                    {
                        failures.push(format!("{}:\n  {e}", layout_path.display()));
                    }
                }
            }
        }

        assert!(
            resolved_layouts >= 80,
            "expected the repository's ~90 exported layouts, checked {resolved_layouts}"
        );
        assert!(
            call_sites >= 50,
            "expected the repository's ~57 package call sites, found {call_sites}"
        );
        assert!(
            scoped_components >= 80,
            "expected the repository's ~89 exports to load, loaded {scoped_components}"
        );
        assert!(
            failures.is_empty(),
            "layouts with unbound required slots, or components with scope errors:\n{}",
            failures.join("\n")
        );
    }

    /// The `pkg::` call sites written directly in `node`'s tree.
    fn count_package_refs(node: &LayoutNode) -> usize {
        usize::from(node.package_ref().is_some())
            + node.children.iter().map(count_package_refs).sum::<usize>()
    }

    /// The artifact builder's `qualify_local_component_references`: a
    /// package's own layout names its sibling exports without `pkg::`.
    fn qualify_local_refs_except(
        node: &mut LayoutNode,
        current: &str,
        pkg: &str,
        exports: &[String],
    ) {
        if node.package_ref().is_none()
            && node.tag != current
            && exports.iter().any(|export| export == &node.tag)
        {
            node.tag = format!("pkg::{pkg}::{}", node.tag);
        }
        for child in &mut node.children {
            qualify_local_refs_except(child, current, pkg, exports);
        }
    }

    /// Every `[dependencies]` requirement in the repository is satisfied by
    /// the package a build would find, under both locators.
    ///
    /// The stale-pin guard: before §7.4 a requirement was never compared, and
    /// five drifted (`mosaic-pkg-toolkit = "0.11.0"` against 0.16.0). A
    /// dependency release that breaks the caret range, or a requirement that
    /// names a version not on disk, now fails here with the file to fix.
    ///
    /// Search paths are the ones `mosaic-package-artifact-builder` derives
    /// for a package: its parent directory, `code/packages` and
    /// `code/packages/mosaic`.
    #[test]
    fn every_repository_requirement_is_satisfied() {
        let code = repository_code_root();
        let mut manifests = Vec::new();
        collect_manifests(&code, &mut manifests);
        manifests.sort();
        assert!(
            manifests.len() >= 40,
            "expected the repository's ~50 manifests, found {} under {}",
            manifests.len(),
            code.display()
        );

        let packages = code.join("packages");
        let mut checked_requirements = 0;
        let mut failures = Vec::new();
        for manifest_path in &manifests {
            let manifest = match mosaic_package_manifest::parse_path(manifest_path) {
                Ok(manifest) => manifest,
                Err(e) => {
                    failures.push(format!("{}: {e}", manifest_path.display()));
                    continue;
                }
            };
            if manifest.dependencies.is_empty() {
                continue;
            }
            checked_requirements += manifest.dependencies.len();
            let package_root = manifest_path.parent().unwrap();
            let search_paths = vec![
                package_root.parent().unwrap().to_path_buf(),
                packages.clone(),
                packages.join("mosaic"),
            ];

            // Directory-name locator (`build`, every declared dependency).
            if let Err(e) = build(package_root, &search_paths) {
                failures.push(format!("build({}): {e}", package_root.display()));
            }
            // Manifest-name locator (what a package build inlines through).
            // It skips a dependency it cannot find, so also require that
            // every declared dependency is found by name.
            let layout = LayoutPackageResolver::new(search_paths);
            if let Err(e) = layout.check_dependencies(&manifest, manifest_path) {
                failures.push(format!("layout({}): {e}", package_root.display()));
            }
            for dependency in manifest.dependencies.keys() {
                if let Err(e) = layout.locate_package(dependency) {
                    failures.push(format!("layout({}): {e}", package_root.display()));
                }
            }
        }

        assert!(
            checked_requirements >= 20,
            "expected the repository's ~26 requirements, checked {checked_requirements}"
        );
        assert!(
            failures.is_empty(),
            "unsatisfied or unparseable manifests:\n{}",
            failures.join("\n")
        );
    }
}

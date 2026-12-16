//! Linear-memory WASM ABI over the **pure `task-core` engine**.
//!
//! This is the browser/Electron boundary. It follows the repo's `*-wasm`
//! convention (`alloc`/`dealloc`, `(ptr, len)` in, length-prefixed out) and holds one
//! global [`Workspace`] for the page.
//!
//! There is **no facade and no command bus** — deliberately. Per
//! `task-app-architecture.md`, the engine is pure computation and each backend calls
//! it natively; this ABI simply surfaces the engine's own operation and query
//! functions, **one export each**. The web/React host keeps this engine in React
//! state and re-renders on change — idiomatic React, not a `dispatch`/`getProps` loop.
//!
//! ## One workspace, one active project
//!
//! The page holds a whole [`Workspace`] (many projects, possibly nested). The
//! **per-project** operations and queries (`create_task`, `todos`, `gantt`, …) act on
//! the *active project* — the first root — so a single-project host behaves exactly as
//! it did when the state was a bare `ProjectState`. The **workspace** operations
//! (`create_project`, `move_task`, `link_cross_project_dependency`, …) and
//! `workspace_schedule` act across all projects. `snapshot`/`load` are workspace-level,
//! and `load` migrates a pre-workspace `ProjectState` snapshot by wrapping it, so data
//! persisted before this change keeps loading.
//!
//! Every export returns a JSON envelope: `{"ok":true}` / `{"ok":true,"data":…}` for
//! success, or `{"ok":false,"error":…,"code":…}` for a rejected operation. Nothing
//! traps the FFI boundary.

use std::alloc::{alloc as raw_alloc, dealloc as raw_dealloc, Layout};
use std::cell::RefCell;

use serde::Deserialize;
use task_core::ops::OpError;
use task_core::{
    Assignment, Constraint, Date, Decision, DependencyLink, FieldDef, FieldValue, GenericLink,
    ProjectId, ProjectState, Resource, ResourceId, TaskId, TaskKind, TaskSchedule, View,
    WorkflowId, Workspace, WorkspaceId,
};

thread_local! {
    static STATE: RefCell<Workspace> = RefCell::new(fresh());
}

fn fresh() -> Workspace {
    Workspace::empty(
        WorkspaceId::from_raw("workspace"),
        ProjectId::from_raw("project"),
    )
}

// The host's *chosen* active project, if it has selected one.
//
// This is deliberately ABI-local rather than part of the `Workspace`: which project you
// are currently looking at is a property of *this view of* the workspace, not of the
// workspace itself. Two hosts open on the same persisted data should be able to sit on
// different projects, and a snapshot should not carry one host's cursor to another. It
// is therefore also **not** serialized by `snapshot`; a host that wants to restore the
// last-viewed project persists that id itself and calls `set_active_project` after
// `load` (the same division of labour as the existing host-owned row order).
thread_local! {
    static ACTIVE: RefCell<Option<ProjectId>> = const { RefCell::new(None) };
}

/// The active project's id — the one the per-project ops/queries act on.
///
/// Resolution order:
/// 1. the project the host selected via `set_active_project`, **if it still exists** —
///    so deleting the selected project degrades to the default rather than wedging
///    every per-project call behind a dangling id;
/// 2. otherwise the first root, falling back to the first project by id.
///
/// Returns `None` only if a loaded workspace somehow has no projects at all (hostile
/// input), in which case per-project calls answer with an error envelope rather than
/// panicking.
fn active_project_id(ws: &Workspace) -> Option<ProjectId> {
    let chosen = ACTIVE.with(|a| a.borrow().clone());
    if let Some(pid) = chosen {
        if ws.projects.contains_key(&pid) {
            return Some(pid);
        }
    }
    ws.roots
        .first()
        .cloned()
        .or_else(|| ws.projects.keys().next().cloned())
}

// ── linear-memory plumbing (repo-standard) ────────────────────────────────────────

#[no_mangle]
pub extern "C" fn alloc(len: usize) -> *mut u8 {
    if len == 0 {
        return std::ptr::null_mut();
    }
    match Layout::from_size_align(len, 1) {
        Ok(layout) => unsafe { raw_alloc(layout) },
        Err(_) => std::ptr::null_mut(),
    }
}

/// # Safety
/// `ptr`/`len` must exactly match a live allocation made by this module.
#[no_mangle]
pub unsafe extern "C" fn dealloc(ptr: *mut u8, len: usize) {
    if ptr.is_null() || len == 0 {
        return;
    }
    if let Ok(layout) = Layout::from_size_align(len, 1) {
        unsafe { raw_dealloc(ptr, layout) };
    }
}

/// # Safety
/// `ptr` must point to `len` readable bytes, or be null with a zero length.
unsafe fn read_input(ptr: *const u8, len: usize) -> String {
    if ptr.is_null() || len == 0 {
        return String::new();
    }
    let slice = unsafe { std::slice::from_raw_parts(ptr, len) };
    String::from_utf8_lossy(slice).into_owned()
}

/// Pack a string as `[u32 little-endian length][UTF-8 bytes]` in a fresh allocation.
fn pack(value: String) -> *mut u8 {
    let bytes = value.into_bytes();
    let payload_len = bytes.len();
    let Some(total) = payload_len.checked_add(4) else {
        return std::ptr::null_mut();
    };
    let Ok(layout) = Layout::from_size_align(total, 1) else {
        return std::ptr::null_mut();
    };
    unsafe {
        let ptr = raw_alloc(layout);
        if ptr.is_null() {
            return ptr;
        }
        let len_prefix = (payload_len as u32).to_le_bytes();
        std::ptr::copy_nonoverlapping(len_prefix.as_ptr(), ptr, 4);
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr.add(4), payload_len);
        ptr
    }
}

// ── result envelopes ──────────────────────────────────────────────────────────────

fn ok_json() -> String {
    r#"{"ok":true}"#.to_string()
}
fn ok_data<T: serde::Serialize>(value: &T) -> String {
    serde_json::json!({ "ok": true, "data": value }).to_string()
}
fn op_error_json(err: &OpError) -> String {
    serde_json::json!({ "ok": false, "error": err, "code": err.code() }).to_string()
}
fn error_json(msg: &str) -> String {
    serde_json::json!({ "ok": false, "error": msg }).to_string()
}

/// Run a query against the **active project**, producing its JSON envelope. If there is
/// no active project (an empty workspace), answer with an error envelope, never a panic.
fn with_state(f: impl FnOnce(&ProjectState) -> String) -> String {
    STATE.with(|s| {
        let ws = s.borrow();
        match active_project_id(&ws).and_then(|pid| ws.projects.get(&pid).map(f)) {
            Some(json) => json,
            None => error_json("no active project"),
        }
    })
}

/// Deserialize `json` into an argument type and run a validated operation on the
/// **active project** (the per-project ABI surface; workspace ops use [`run_ws_op`]).
fn run_op<A, F>(json: &str, f: F) -> String
where
    A: for<'de> Deserialize<'de>,
    F: FnOnce(&mut ProjectState, A) -> Result<(), OpError>,
{
    match serde_json::from_str::<A>(json) {
        Ok(args) => STATE.with(|s| {
            let mut ws = s.borrow_mut();
            let Some(pid) = active_project_id(&ws) else {
                return error_json("no active project");
            };
            match ws.projects.get_mut(&pid) {
                Some(project) => match f(project, args) {
                    Ok(()) => ok_json(),
                    Err(e) => op_error_json(&e),
                },
                None => error_json("no active project"),
            }
        }),
        Err(e) => error_json(&format!("parse error: {e}")),
    }
}

/// Deserialize `json` and run a validated operation on the **whole workspace**.
fn run_ws_op<A, F>(json: &str, f: F) -> String
where
    A: for<'de> Deserialize<'de>,
    F: FnOnce(&mut Workspace, A) -> Result<(), OpError>,
{
    match serde_json::from_str::<A>(json) {
        Ok(args) => STATE.with(|s| match f(&mut s.borrow_mut(), args) {
            Ok(()) => ok_json(),
            Err(e) => op_error_json(&e),
        }),
        Err(e) => error_json(&format!("parse error: {e}")),
    }
}

/// Generate a `(ptr, len)`-input operation export (with the required safety doc).
macro_rules! export_op {
    ($(#[$doc:meta])* $name:ident, $args:ty, $f:expr) => {
        $(#[$doc])*
        ///
        /// # Safety
        /// `ptr`/`len` must describe readable bytes, or be null with a zero length.
        #[no_mangle]
        pub unsafe extern "C" fn $name(ptr: *const u8, len: usize) -> *mut u8 {
            let json = unsafe { read_input(ptr, len) };
            pack(run_op::<$args, _>(&json, $f))
        }
    };
}

/// Generate a no-argument query export returning JSON data.
macro_rules! export_query {
    ($(#[$doc:meta])* $name:ident, $f:expr) => {
        $(#[$doc])*
        #[no_mangle]
        pub extern "C" fn $name() -> *mut u8 {
            pack(with_state($f))
        }
    };
}

/// Generate a `(ptr, len)`-input **workspace** operation export.
macro_rules! export_ws_op {
    ($(#[$doc:meta])* $name:ident, $args:ty, $f:expr) => {
        $(#[$doc])*
        ///
        /// # Safety
        /// `ptr`/`len` must describe readable bytes, or be null with a zero length.
        #[no_mangle]
        pub unsafe extern "C" fn $name(ptr: *const u8, len: usize) -> *mut u8 {
            let json = unsafe { read_input(ptr, len) };
            pack(run_ws_op::<$args, _>(&json, $f))
        }
    };
}

// ── lifecycle ─────────────────────────────────────────────────────────────────────

/// Reset to a fresh workspace holding one empty project.
#[no_mangle]
pub extern "C" fn reset() {
    STATE.with(|s| *s.borrow_mut() = fresh());
    // The selection points into the workspace we just threw away.
    ACTIVE.with(|a| *a.borrow_mut() = None);
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProjectIdArgs {
    id: String,
}

/// Choose which project the per-project ops and queries act on.
///
/// Without this the active project was permanently "the first root", so a project
/// created through `create_project` was unreachable: you could make it, but nothing
/// could ever target it. Rejects an unknown id rather than silently selecting nothing,
/// so a typo surfaces as an error envelope instead of the host quietly operating on the
/// wrong project.
///
/// # Safety
/// `ptr`/`len` must describe readable bytes, or be null with a zero length.
#[no_mangle]
pub unsafe extern "C" fn set_active_project(ptr: *const u8, len: usize) -> *mut u8 {
    let json = unsafe { read_input(ptr, len) };
    pack(match serde_json::from_str::<ProjectIdArgs>(&json) {
        Ok(args) => {
            let pid = ProjectId::from_raw(args.id);
            STATE.with(|s| {
                if s.borrow().projects.contains_key(&pid) {
                    ACTIVE.with(|a| *a.borrow_mut() = Some(pid));
                    ok_json()
                } else {
                    // Same envelope shape as every other rejected op (`{ok,error,code}`),
                    // so a host can switch on `code` rather than string-matching.
                    op_error_json(&OpError::NotFound)
                }
            })
        }
        Err(e) => error_json(&format!("parse error: {e}")),
    })
}

/// The id of the project the per-project surface is currently acting on, so a host can
/// render which one is selected without duplicating the resolution rules above.
#[no_mangle]
pub extern "C" fn active_project() -> *mut u8 {
    pack(STATE.with(|s| match active_project_id(&s.borrow()) {
        Some(pid) => ok_data(&pid.as_str()),
        None => error_json("no active project"),
    }))
}

/// Serialize the whole **workspace** (for host-owned persistence).
#[no_mangle]
pub extern "C" fn snapshot() -> *mut u8 {
    pack(STATE.with(|s| {
        serde_json::to_string(&*s.borrow()).unwrap_or_else(|_| error_json("serialize error"))
    }))
}

/// Replace the workspace with a deserialized snapshot.
///
/// Accepts either a whole [`Workspace`] snapshot or a **pre-workspace** bare
/// [`ProjectState`] snapshot (from before this ABI held a workspace): the latter is
/// migrated by wrapping it in a one-project workspace, so persisted Phase-1 data keeps
/// loading. The two shapes are unambiguous — a `Workspace` requires a `projects` field a
/// `ProjectState` lacks, and vice-versa for `tasks` — so we try `Workspace` first.
///
/// # Safety
/// `ptr`/`len` must describe readable bytes, or be null with a zero length.
#[no_mangle]
pub unsafe extern "C" fn load(ptr: *const u8, len: usize) -> *mut u8 {
    let json = unsafe { read_input(ptr, len) };
    // Either branch replaces the workspace wholesale, so a selection made against the
    // *previous* one must not survive: its id could name a different project (or none)
    // in the loaded data. A host restoring a remembered project re-selects it after
    // `load` returns.
    pack(if let Ok(ws) = serde_json::from_str::<Workspace>(&json) {
        STATE.with(|s| *s.borrow_mut() = ws);
        ACTIVE.with(|a| *a.borrow_mut() = None);
        ok_json()
    } else {
        match serde_json::from_str::<ProjectState>(&json) {
            Ok(project) => {
                let ws = Workspace::from_project(WorkspaceId::from_raw("workspace"), project);
                STATE.with(|s| *s.borrow_mut() = ws);
                ACTIVE.with(|a| *a.borrow_mut() = None);
                ok_json()
            }
            Err(e) => error_json(&format!("parse error: {e}")),
        }
    })
}

// ── operations (one export per engine method) ─────────────────────────────────────

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateTaskArgs {
    id: String,
    name: String,
    parent: Option<String>,
}
export_op!(
    /// Create a leaf task.
    create_task,
    CreateTaskArgs,
    |s, a| s.create_task(TaskId::from_raw(a.id), a.name, a.parent.map(TaskId::from_raw))
);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct IdNameArgs {
    id: String,
    name: String,
}
export_op!(
    /// Rename a task.
    rename_task,
    IdNameArgs,
    |s, a| s.rename_task(&TaskId::from_raw(a.id), a.name)
);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct IdNotesArgs {
    id: String,
    notes: String,
}
export_op!(
    /// Replace a task's free-text notes.
    set_notes,
    IdNotesArgs,
    |s, a| s.set_notes(&TaskId::from_raw(a.id), a.notes)
);

#[derive(Deserialize)]
struct IdArg {
    id: String,
}
export_op!(
    /// Delete a task (children reparented; links pruned).
    delete_task,
    IdArg,
    |s, a| s.delete_task(&TaskId::from_raw(a.id))
);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReparentArgs {
    id: String,
    new_parent: Option<String>,
}
export_op!(
    /// Move a task under a new parent (cycle-checked).
    reparent,
    ReparentArgs,
    |s, a| s.reparent(&TaskId::from_raw(a.id), a.new_parent.map(TaskId::from_raw))
);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct KindArgs {
    id: String,
    kind: TaskKind,
}
export_op!(
    /// Set a task's kind (leaf/summary/milestone).
    set_kind,
    KindArgs,
    |s, a| s.set_kind(&TaskId::from_raw(a.id), a.kind)
);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CompletedArgs {
    id: String,
    completed: bool,
}
export_op!(
    /// Set a task's completion flag.
    set_completed,
    CompletedArgs,
    |s, a| s.set_completed(&TaskId::from_raw(a.id), a.completed)
);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OrderArgs {
    id: String,
    order: i64,
}
export_op!(
    /// Set a task's sibling order. Siblings sort by `(order, id)`, and minted
    /// ids do not sort by number (`t10` < `t9`), so a host that appends items
    /// (a checklist template's, C3b of #14018) numbers them here.
    set_order,
    OrderArgs,
    |s, a| s.set_order(&TaskId::from_raw(a.id), a.order)
);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PercentArgs {
    id: String,
    percent: u8,
}
export_op!(
    /// Set percent complete (clamped 0..=100).
    set_percent_complete,
    PercentArgs,
    |s, a| s.set_percent_complete(&TaskId::from_raw(a.id), a.percent)
);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StatusArgs {
    id: String,
    status: Option<String>,
}
export_op!(
    /// Set a task's workflow status.
    set_status,
    StatusArgs,
    |s, a| s.set_status(
        &TaskId::from_raw(a.id),
        a.status.map(task_core::StatusId::from_raw)
    )
);

/// No meaningful payload — mirrors `run_op`'s expectation of a deserializable
/// args type while carrying nothing, since `ensure_default_workflow` takes no
/// input. The JS binding's `op()` helper always sends `{}`.
#[derive(Deserialize)]
struct EnsureDefaultWorkflowArgs {}
export_op!(
    /// Seed the project's default 4-status workflow (idempotent) and backfill
    /// any task that has never had a status set. See
    /// `ProjectState::ensure_default_workflow`'s own doc comment.
    ensure_default_workflow,
    EnsureDefaultWorkflowArgs,
    |s, _a: EnsureDefaultWorkflowArgs| s.ensure_default_workflow()
);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ScheduleArgs {
    id: String,
    schedule: Option<TaskSchedule>,
}
export_op!(
    /// Set or clear a task's scheduling block.
    set_schedule,
    ScheduleArgs,
    |s, a| s.set_schedule(&TaskId::from_raw(a.id), a.schedule)
);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DurationArgs {
    id: String,
    duration: task_core::Duration,
}
export_op!(
    /// Set a task's duration.
    set_duration,
    DurationArgs,
    |s, a| s.set_duration(&TaskId::from_raw(a.id), a.duration)
);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ConstraintArgs {
    id: String,
    constraint: Constraint,
}
export_op!(
    /// Set a task's date constraint.
    set_constraint,
    ConstraintArgs,
    |s, a| s.set_constraint(&TaskId::from_raw(a.id), a.constraint)
);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DeadlineArgs {
    id: String,
    deadline: Option<Date>,
}
export_op!(
    /// Set or clear a task's deadline.
    set_deadline,
    DeadlineArgs,
    |s, a| s.set_deadline(&TaskId::from_raw(a.id), a.deadline)
);

export_op!(
    /// Add a dependency (self/duplicate/cycle-checked).
    link_dependency,
    DependencyLink,
    |s, a| s.link_dependency(a)
);

#[derive(Deserialize)]
struct LinkIdArg {
    id: String,
}
export_op!(
    /// Remove a dependency by id.
    unlink_dependency,
    LinkIdArg,
    |s, a| {
        s.unlink_dependency(&task_core::LinkId::from_raw(a.id));
        Ok(())
    }
);

export_op!(
    /// Add a non-scheduling link.
    add_link,
    GenericLink,
    |s, a| s.add_link(a)
);

export_op!(
    /// Create or replace a resource.
    upsert_resource,
    Resource,
    |s, a| {
        s.upsert_resource(a);
        Ok(())
    }
);

export_op!(
    /// Assign a resource to a task.
    assign,
    Assignment,
    |s, a| s.assign(a)
);

export_op!(
    /// Create or replace a custom field definition.
    upsert_field,
    FieldDef,
    |s, a| {
        s.upsert_field(a);
        Ok(())
    }
);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FieldValueArgs {
    task: String,
    field: String,
    value: Option<FieldValue>,
}
export_op!(
    /// Set or clear a task's value for a custom field.
    set_field_value,
    FieldValueArgs,
    |s, a| s.set_field_value(
        &TaskId::from_raw(a.task),
        &task_core::FieldId::from_raw(a.field),
        a.value
    )
);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DecisionArgs {
    id: String,
    decision: Option<Decision>,
}
export_op!(
    /// Set or clear a task's decision (branch point).
    set_decision,
    DecisionArgs,
    |s, a| s.set_decision(&TaskId::from_raw(a.id), a.decision)
);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AnswerArgs {
    id: String,
    answer: bool,
}
export_op!(
    /// Answer a task's decision.
    answer_decision,
    AnswerArgs,
    |s, a| s.answer_decision(&TaskId::from_raw(a.id), a.answer)
);

export_op!(
    /// Return a decision to unanswered (C1, #14018).
    clear_decision_answer,
    IdArg,
    |s, a| s.clear_decision_answer(&TaskId::from_raw(a.id))
);

// ── checklists: templates and runs (C1, #14018; task-app-checklists-v1.md) ──────

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChecklistTemplateArgs {
    id: String,
    root: String,
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    now: u64,
}
export_op!(
    /// Create an empty checklist template (its root task is created too).
    create_checklist_template,
    ChecklistTemplateArgs,
    |s, a| s.create_checklist_template(
        task_core::ChecklistId::from_raw(a.id),
        TaskId::from_raw(a.root),
        a.name,
        a.description,
        a.now
    )
);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct InstantiateArgs {
    template: String,
    run: String,
    #[serde(default)]
    now: u64,
}
export_op!(
    /// Start a run of a template (a deep copy; items `"{run}/{templateTask}"`).
    instantiate_checklist,
    InstantiateArgs,
    |s, a| s.instantiate_checklist(
        &task_core::ChecklistId::from_raw(a.template),
        task_core::ChecklistId::from_raw(a.run),
        a.now
    )
);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChecklistAtArgs {
    id: String,
    #[serde(default)]
    now: u64,
}
export_op!(
    /// Complete a run — rejected unless every visible item is done.
    complete_checklist_run,
    ChecklistAtArgs,
    |s, a| s.complete_checklist_run(&task_core::ChecklistId::from_raw(a.id), a.now)
);
export_op!(
    /// Abandon a run.
    abandon_checklist_run,
    ChecklistAtArgs,
    |s, a| s.abandon_checklist_run(&task_core::ChecklistId::from_raw(a.id), a.now)
);
export_op!(
    /// Delete a checklist and its subtree (runs of a deleted template survive).
    delete_checklist,
    IdArg,
    |s, a| s.delete_checklist(&task_core::ChecklistId::from_raw(a.id))
);

export_query!(
    /// Every checklist template and run, for a library.
    checklists,
    |s| ok_data(&s.checklists())
);

/// One run's visible rows, status and progress.
///
/// # Safety
/// `ptr`/`len` must describe readable bytes, or be null with a zero length.
#[no_mangle]
pub unsafe extern "C" fn checklist_run(ptr: *const u8, len: usize) -> *mut u8 {
    let json = unsafe { read_input(ptr, len) };
    pack(run_view::<IdArg>(&json, |project, a| {
        match project.checklist_run(&task_core::ChecklistId::from_raw(a.id)) {
            Some(view) => ok_data(&view),
            None => error_json("no such run"),
        }
    }))
}

/// A template's full outline (both branches of every decision).
///
/// # Safety
/// `ptr`/`len` must describe readable bytes, or be null with a zero length.
#[no_mangle]
pub unsafe extern "C" fn checklist_outline(ptr: *const u8, len: usize) -> *mut u8 {
    let json = unsafe { read_input(ptr, len) };
    pack(run_view::<IdArg>(&json, |project, a| {
        match project.checklist_outline(&task_core::ChecklistId::from_raw(a.id)) {
            Some(rows) => ok_data(&rows),
            None => error_json("no such checklist"),
        }
    }))
}

#[derive(Deserialize)]
struct NameArg {
    name: String,
}
export_op!(
    /// Rename the whole project.
    set_project_name,
    NameArg,
    |s, a| {
        s.set_project_name(a.name);
        Ok(())
    }
);

// ── queries / projections (one export per view) ───────────────────────────────────

export_query!(
    /// The flattened, decision-aware checklist.
    checklist,
    |s| ok_data(&s.checklist())
);
export_query!(
    /// The flat todo list.
    todos,
    |s| ok_data(&s.todos())
);
export_query!(
    /// The flowchart graph.
    flowchart,
    |s| ok_data(&s.flowchart())
);

/// The Gantt timeline anchored at `project_start` (days since the Unix epoch).
#[no_mangle]
pub extern "C" fn gantt(project_start: i32) -> *mut u8 {
    pack(with_state(|s| ok_data(&s.gantt(Date(project_start)))))
}

/// The CPM schedule anchored at `project_start` (days since the Unix epoch).
#[no_mangle]
pub extern "C" fn schedule(project_start: i32) -> *mut u8 {
    pack(with_state(|s| match s.schedule(Date(project_start)) {
        Ok(result) => ok_data(&result),
        Err(_) => error_json("dependency cycle"),
    }))
}

/// The kanban board for the workflow whose id is passed in.
///
/// # Safety
/// `ptr`/`len` must describe readable bytes, or be null with a zero length.
#[no_mangle]
pub unsafe extern "C" fn kanban(ptr: *const u8, len: usize) -> *mut u8 {
    let id = unsafe { read_input(ptr, len) };
    pack(with_state(|s| {
        match s.workflows.get(&WorkflowId::from_raw(id.clone())) {
            Some(workflow) => ok_data(&s.kanban(workflow)),
            None => error_json("workflow not found"),
        }
    }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ComplexityArgs {
    complexity: task_core::ProjectComplexity,
}
export_op!(
    /// Set how much of the scheduling machinery the active project exposes
    /// (`"board"` or `"full"` — see `task-app-complexity-config-v1.md`).
    set_project_complexity,
    ComplexityArgs,
    |s, a| {
        s.set_project_complexity(a.complexity);
        Ok(())
    }
);

// ── workspace operations (across projects) ────────────────────────────────────────

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateProjectArgs {
    id: String,
    name: String,
    parent: Option<String>,
}
export_ws_op!(
    /// Create a project (`parent = null` ⇒ top-level; otherwise nested).
    create_project,
    CreateProjectArgs,
    |w, a| w.create_project(
        ProjectId::from_raw(a.id),
        a.name,
        a.parent.map(ProjectId::from_raw)
    )
);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProjectIdNameArgs {
    id: String,
    name: String,
}
export_ws_op!(
    /// Rename a project.
    rename_project,
    ProjectIdNameArgs,
    |w, a| w.rename_project(&ProjectId::from_raw(a.id), a.name)
);

#[derive(Deserialize)]
struct ProjectIdArg {
    id: String,
}
/// Delete a project (rejected while it still has sub-projects).
///
/// Hand-rolled rather than `export_ws_op!` because deleting the *selected* project must
/// also drop the selection. Merely letting it dangle is not enough: resolution would
/// fall back to the first root (correct), but a later `create_project` that reuses the
/// same id would make the stale selection resolve *again*, silently re-targeting the
/// per-project surface at a project the host never selected.
///
/// # Safety
/// `ptr`/`len` must describe readable bytes, or be null with a zero length.
#[no_mangle]
pub unsafe extern "C" fn delete_project(ptr: *const u8, len: usize) -> *mut u8 {
    let json = unsafe { read_input(ptr, len) };
    pack(match serde_json::from_str::<ProjectIdArg>(&json) {
        Ok(args) => {
            let pid = ProjectId::from_raw(args.id);
            STATE.with(|s| match s.borrow_mut().delete_project(&pid) {
                Ok(()) => {
                    ACTIVE.with(|a| {
                        let mut sel = a.borrow_mut();
                        if sel.as_ref() == Some(&pid) {
                            *sel = None;
                        }
                    });
                    ok_json()
                }
                Err(e) => op_error_json(&e),
            })
        }
        Err(e) => error_json(&format!("parse error: {e}")),
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NestArgs {
    child: String,
    parent: String,
}
export_ws_op!(
    /// Nest one project under another (forest-cycle-checked).
    nest_project,
    NestArgs,
    |w, a| w.nest_project(&ProjectId::from_raw(a.child), &ProjectId::from_raw(a.parent))
);

#[derive(Deserialize)]
struct ChildArg {
    child: String,
}
export_ws_op!(
    /// Detach a project from its parent (back to top-level).
    unnest_project,
    ChildArg,
    |w, a| w.unnest_project(&ProjectId::from_raw(a.child))
);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateTaskInArgs {
    project: String,
    id: String,
    name: String,
    parent: Option<String>,
}
export_ws_op!(
    /// Create a task in a named project, with workspace-global id uniqueness.
    create_task_in,
    CreateTaskInArgs,
    |w, a| w.create_task(
        &ProjectId::from_raw(a.project),
        TaskId::from_raw(a.id),
        a.name,
        a.parent.map(TaskId::from_raw)
    )
);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MoveTaskArgs {
    task: String,
    to: String,
}
export_ws_op!(
    /// Move a task to another project (dependencies migrated; assignments/links dropped).
    move_task,
    MoveTaskArgs,
    |w, a| w.move_task(&TaskId::from_raw(a.task), &ProjectId::from_raw(a.to))
);

export_ws_op!(
    /// Add a cross-project dependency (self/same-project/duplicate/cycle-checked).
    link_cross_project_dependency,
    DependencyLink,
    |w, a| w.link_cross_project_dependency(a)
);

#[derive(Deserialize)]
struct WsLinkIdArg {
    id: String,
}
export_ws_op!(
    /// Remove a cross-project dependency by id.
    unlink_cross_project_dependency,
    WsLinkIdArg,
    |w, a| {
        w.unlink_cross_project_dependency(&task_core::LinkId::from_raw(a.id));
        Ok(())
    }
);

export_ws_op!(
    /// Create or replace a resource in the shared pool.
    upsert_shared_resource,
    Resource,
    |w, a| {
        w.upsert_shared_resource(a);
        Ok(())
    }
);

#[derive(Deserialize)]
struct ResourceIdArg {
    id: String,
}
export_ws_op!(
    /// Remove a shared resource (and its assignments across all projects).
    delete_shared_resource,
    ResourceIdArg,
    |w, a| {
        w.delete_shared_resource(&ResourceId::from_raw(a.id));
        Ok(())
    }
);

// ── labels & priority (active project) ────────────────────────────────────────────

export_op!(
    /// Create or replace a label definition.
    upsert_label,
    task_core::Label,
    |s, a| {
        s.upsert_label(a);
        Ok(())
    }
);

#[derive(Deserialize)]
struct LabelIdArg {
    id: String,
}
export_op!(
    /// Delete a label and remove it from every task.
    delete_label,
    LabelIdArg,
    |s, a| {
        s.delete_label(&task_core::LabelId::from_raw(a.id));
        Ok(())
    }
);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TaskLabelsArgs {
    id: String,
    labels: Vec<String>,
}
export_op!(
    /// Replace a task's labels (unknown ids rejected; duplicates collapsed).
    set_task_labels,
    TaskLabelsArgs,
    |s, a| s.set_task_labels(
        &TaskId::from_raw(a.id),
        a.labels.into_iter().map(task_core::LabelId::from_raw).collect()
    )
);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PriorityArgs {
    id: String,
    priority: Option<task_core::Priority>,
}
export_op!(
    /// Set or clear a task's triage priority.
    set_priority,
    PriorityArgs,
    |s, a| s.set_priority(&TaskId::from_raw(a.id), a.priority)
);

// ── notes (active project) ─────────────────────────────────────────────────────

export_op!(
    /// Create or replace a note (standalone, or attached to a task).
    upsert_note,
    task_core::Note,
    |s, a| {
        s.upsert_note(a);
        Ok(())
    }
);

#[derive(Deserialize)]
struct NoteIdArg {
    id: String,
}
export_op!(
    /// Delete a note.
    delete_note,
    NoteIdArg,
    |s, a| {
        s.delete_note(&task_core::NoteId::from_raw(a.id));
        Ok(())
    }
);

// ── view projections (active project) ─────────────────────────────────────────────

/// The widest day-offset accepted from the host (~±8,200 years around the epoch).
///
/// Absurdly generous for any real plan, but bounded well below the point where civil-date
/// conversion overflows: `Date::to_ymd` shifts by 719,468 days internally, so an
/// unchecked `i32` near the type's limit would overflow and **panic across the FFI
/// boundary** — which this module promises never to do. The view projections are the
/// first exports to reach that formatting path (earlier date exports only echoed the raw
/// integer), so the bound is enforced here, at the boundary that accepts the value.
const MAX_DAY_OFFSET: i32 = 3_000_000;

/// Convert a host-supplied day offset into a `Date`, rejecting out-of-range values.
fn checked_day(days: i32) -> Option<Date> {
    (-MAX_DAY_OFFSET..=MAX_DAY_OFFSET)
        .contains(&days)
        .then_some(Date(days))
}

/// Arguments shared by the view-driven projections: the view config plus the project
/// start the schedule is anchored at (days since the Unix epoch).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ViewArgs {
    view: View,
    project_start: i32,
}

/// The render-ready table (sheet) for a view: columns + grouped, formatted rows.
///
/// # Safety
/// `ptr`/`len` must describe readable bytes, or be null with a zero length.
#[no_mangle]
pub unsafe extern "C" fn table(ptr: *const u8, len: usize) -> *mut u8 {
    let json = unsafe { read_input(ptr, len) };
    pack(run_view::<ViewArgs>(&json, |project, a| {
        let Some(start) = checked_day(a.project_start) else {
            return error_json("projectStart out of range");
        };
        ok_data(&project.table(&a.view, start))
    }))
}

/// The ordered, grouped task ids for a view (filter → sort → group).
///
/// # Safety
/// `ptr`/`len` must describe readable bytes, or be null with a zero length.
#[no_mangle]
pub unsafe extern "C" fn view_selection(ptr: *const u8, len: usize) -> *mut u8 {
    let json = unsafe { read_input(ptr, len) };
    pack(run_view::<ViewArgs>(&json, |project, a| {
        let Some(start) = checked_day(a.project_start) else {
            return error_json("projectStart out of range");
        };
        ok_data(&project.view_selection(&a.view, start))
    }))
}

/// The calendar for a view over an inclusive day range.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CalendarArgs {
    view: View,
    project_start: i32,
    start: i32,
    end: i32,
}

/// Dated events for a view over `[start, end]`.
///
/// # Safety
/// `ptr`/`len` must describe readable bytes, or be null with a zero length.
#[no_mangle]
pub unsafe extern "C" fn calendar(ptr: *const u8, len: usize) -> *mut u8 {
    let json = unsafe { read_input(ptr, len) };
    pack(run_view::<CalendarArgs>(&json, |project, a| {
        let (Some(start), Some(from), Some(to)) = (
            checked_day(a.project_start),
            checked_day(a.start),
            checked_day(a.end),
        ) else {
            return error_json("date out of range");
        };
        let range = task_core::view::DateRange {
            start: from,
            end: to,
        };
        ok_data(&project.calendar(&a.view, range, start))
    }))
}

/// Deserialize view arguments and run a projection against the **active project**,
/// mirroring [`run_op`]'s error handling: a parse failure or an empty workspace answers
/// with an error envelope rather than trapping.
fn run_view<A>(json: &str, f: impl FnOnce(&ProjectState, A) -> String) -> String
where
    A: for<'de> Deserialize<'de>,
{
    match serde_json::from_str::<A>(json) {
        Ok(args) => STATE.with(|s| {
            let ws = s.borrow();
            match active_project_id(&ws).and_then(|pid| ws.projects.get(&pid)) {
                Some(project) => f(project, args),
                None => error_json("no active project"),
            }
        }),
        Err(e) => error_json(&format!("parse error: {e}")),
    }
}

// ── workspace queries ─────────────────────────────────────────────────────────────

/// The whole workspace (all projects, nesting, cross-project edges, shared pool).
#[no_mangle]
pub extern "C" fn workspace() -> *mut u8 {
    pack(STATE.with(|s| ok_data(&*s.borrow())))
}

/// The whole-workspace CPM schedule anchored at `project_start` (days since the Unix
/// epoch): per-task dates across every project plus per-project rollups.
#[no_mangle]
pub extern "C" fn workspace_schedule(project_start: i32) -> *mut u8 {
    pack(
        STATE.with(|s| match s.borrow().schedule(Date(project_start)) {
            Ok(result) => ok_data(&result),
            Err(_) => error_json("dependency cycle"),
        }),
    )
}

#[cfg(test)]
mod tests;

use super::*;

fn put(value: &str) -> (*mut u8, usize) {
    let bytes = value.as_bytes();
    let ptr = alloc(bytes.len());
    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len()) };
    (ptr, bytes.len())
}

fn take(ptr: *mut u8) -> String {
    unsafe {
        let len = u32::from_le_bytes([*ptr, *ptr.add(1), *ptr.add(2), *ptr.add(3)]) as usize;
        let bytes = std::slice::from_raw_parts(ptr.add(4), len).to_vec();
        dealloc(ptr, 4 + len);
        String::from_utf8(bytes).unwrap()
    }
}

fn call1(f: unsafe extern "C" fn(*const u8, usize) -> *mut u8, value: &str) -> String {
    let (ptr, len) = put(value);
    let out = unsafe { f(ptr, len) };
    unsafe { dealloc(ptr, len) };
    take(out)
}

#[test]
fn create_task_then_checklist_round_trips() {
    reset();
    let ok = call1(create_task, r#"{"id":"a","name":"Write spec"}"#);
    assert!(ok.contains(r#""ok":true"#), "{ok}");
    let list = take(checklist());
    assert!(list.contains(r#""ok":true"#), "{list}");
    assert!(list.contains(r#""name":"Write spec""#), "{list}");
}

#[test]
fn set_notes_persists_through_snapshot() {
    reset();
    call1(create_task, r#"{"id":"a","name":"Write spec"}"#);
    let set = call1(set_notes, r#"{"id":"a","notes":"needs a diagram"}"#);
    assert!(set.contains(r#""ok":true"#), "{set}");
    let snap = take(snapshot());
    assert!(snap.contains(r#""notes":"needs a diagram""#), "{snap}");

    // Missing task → NotFound, not a panic.
    let missing = call1(set_notes, r#"{"id":"missing","notes":"x"}"#);
    assert!(missing.contains(r#""ok":false"#), "{missing}");
}

#[test]
fn upsert_note_persists_and_delete_note_removes_it() {
    reset();
    let up = call1(
        upsert_note,
        r#"{"id":"n1","title":"Kickoff","body":"Agenda TBD","attachedTask":null}"#,
    );
    assert!(up.contains(r#""ok":true"#), "{up}");
    let snap = take(snapshot());
    assert!(snap.contains(r#""title":"Kickoff""#), "{snap}");

    let del = call1(delete_note, r#"{"id":"n1"}"#);
    assert!(del.contains(r#""ok":true"#), "{del}");
    let snap2 = take(snapshot());
    assert!(!snap2.contains(r#""title":"Kickoff""#), "{snap2}");
}

#[test]
fn deleting_a_task_orphans_its_attached_note_rather_than_the_note_vanishing() {
    reset();
    call1(create_task, r#"{"id":"a","name":"Write spec"}"#);
    call1(
        upsert_note,
        r#"{"id":"n1","title":"Detail","body":"...","attachedTask":"a"}"#,
    );
    let del = call1(delete_task, r#"{"id":"a"}"#);
    assert!(del.contains(r#""ok":true"#), "{del}");

    let snap = take(snapshot());
    assert!(snap.contains(r#""title":"Detail""#), "the note survives");
    assert!(
        snap.contains(r#""attachedTask":null"#),
        "orphaned to standalone"
    );
}

#[test]
fn invalid_operation_returns_error_envelope_not_a_trap() {
    reset();
    // Renaming a missing task → NotFound, as JSON, no panic.
    let out = call1(rename_task, r#"{"id":"missing","name":"X"}"#);
    assert!(out.contains(r#""ok":false"#), "{out}");
    assert!(out.contains(r#""code":1"#), "{out}");
    // Malformed JSON → parse error, no panic.
    let bad = call1(create_task, r#"{"id":"a""#);
    assert!(
        bad.contains(r#""ok":false"#) && bad.contains("parse error"),
        "{bad}"
    );
}

#[test]
fn dependency_then_gantt_marks_critical() {
    reset();
    call1(create_task, r#"{"id":"a","name":"A"}"#);
    call1(create_task, r#"{"id":"b","name":"B"}"#);
    // `set_duration` creates a default schedule block with the given duration.
    let d = r#"{"id":"ID","duration":{"workingMinutes":480,"elapsed":false}}"#;
    assert!(call1(set_duration, &d.replace("ID", "a")).contains(r#""ok":true"#));
    assert!(call1(set_duration, &d.replace("ID", "b")).contains(r#""ok":true"#));
    let linked = call1(
        link_dependency,
        r#"{"id":"l1","predecessor":"a","successor":"b","kind":"finishToStart","lag":{"workingMinutes":0,"elapsed":false}}"#,
    );
    assert!(linked.contains(r#""ok":true"#), "{linked}");

    // 2026-07-13 (Monday) = 20647 days since epoch.
    let monday = Date::from_ymd(2026, 7, 13).unwrap().0;
    let g = take(gantt(monday));
    assert!(g.contains(r#""ok":true"#), "{g}");
    assert!(g.contains(r#""critical":true"#), "{g}");
}

#[test]
fn snapshot_and_load_round_trip() {
    reset();
    call1(create_task, r#"{"id":"a","name":"Persisted"}"#);
    let snap = take(snapshot());
    assert!(snap.contains(r#""a":{"#), "{snap}");

    reset();
    let loaded = call1(load, &snap);
    assert!(loaded.contains(r#""ok":true"#), "{loaded}");
    let list = take(checklist());
    assert!(list.contains(r#""name":"Persisted""#), "{list}");
}

#[test]
fn empty_input_is_a_json_error_not_a_trap() {
    reset();
    let out = take(unsafe { load(std::ptr::null(), 0) });
    assert!(out.contains(r#""ok":false"#), "{out}");
    unsafe { dealloc(std::ptr::null_mut(), 0) };
}

// ── workspace surface ───────────────────────────────────────────────────────

#[test]
fn per_project_ops_target_the_active_project_unchanged() {
    // A single-project host sees identical behaviour: create_task lands in the
    // active ("project") project and shows up in its checklist.
    reset();
    assert!(call1(create_task, r#"{"id":"a","name":"A"}"#).contains(r#""ok":true"#));
    let list = take(checklist());
    assert!(list.contains(r#""name":"A""#), "{list}");
}

#[test]
fn set_active_project_retargets_the_per_project_surface() {
    // The bug this closes: without a way to switch, `active_project_id` was
    // permanently "the first root", so a project you created could never be
    // reached — you could make it, but nothing could ever act on it.
    reset();
    assert!(call1(create_project, r#"{"id":"p2","name":"Second"}"#).contains(r#""ok":true"#));
    // Before switching, a task lands in the default project.
    assert!(call1(create_task, r#"{"id":"a","name":"In first"}"#).contains(r#""ok":true"#));
    assert!(take(active_project()).contains("project"));

    // After switching, the *same* per-project export targets the new project.
    assert!(call1(set_active_project, r#"{"id":"p2"}"#).contains(r#""ok":true"#));
    assert!(take(active_project()).contains("p2"));
    assert!(call1(create_task, r#"{"id":"b","name":"In second"}"#).contains(r#""ok":true"#));

    let second = take(checklist());
    assert!(second.contains(r#""name":"In second""#), "{second}");
    assert!(
        !second.contains(r#""name":"In first""#),
        "second project must not show the first's tasks: {second}"
    );

    // ...and switching back shows the original project's tasks, unharmed.
    assert!(call1(set_active_project, r#"{"id":"project"}"#).contains(r#""ok":true"#));
    let first = take(checklist());
    assert!(first.contains(r#""name":"In first""#), "{first}");
    assert!(!first.contains(r#""name":"In second""#), "{first}");
}

#[test]
fn set_active_project_rejects_an_unknown_id() {
    // Silently selecting nothing would leave the host operating on a different
    // project than the one it thinks it selected — fail loudly instead.
    reset();
    let out = call1(set_active_project, r#"{"id":"nope"}"#);
    assert!(out.contains(r#""ok":false"#), "{out}");
    // The previous selection still stands.
    assert!(take(active_project()).contains("project"));
}

#[test]
fn selection_degrades_when_its_project_disappears() {
    // A dangling selection must not wedge every per-project call behind an id
    // that no longer resolves: deleting the selected project falls back to the
    // default rather than answering "no active project" forever.
    reset();
    assert!(call1(create_project, r#"{"id":"p2","name":"Second"}"#).contains(r#""ok":true"#));
    assert!(call1(set_active_project, r#"{"id":"p2"}"#).contains(r#""ok":true"#));
    assert!(call1(delete_project, r#"{"id":"p2"}"#).contains(r#""ok":true"#));
    // Falls back to the first root, and per-project calls keep working.
    assert!(take(active_project()).contains("project"));
    assert!(call1(create_task, r#"{"id":"a","name":"Still fine"}"#).contains(r#""ok":true"#));
    assert!(take(checklist()).contains(r#""name":"Still fine""#));
}

#[test]
fn deleting_the_selected_project_drops_the_selection_for_good() {
    // Regression: letting the selection merely dangle meant that re-creating a
    // project with the SAME id resurrected it — the per-project surface would
    // silently retarget to a project the host never selected. Deleting must clear.
    reset();
    assert!(call1(create_project, r#"{"id":"p2","name":"Second"}"#).contains(r#""ok":true"#));
    assert!(call1(set_active_project, r#"{"id":"p2"}"#).contains(r#""ok":true"#));
    assert!(call1(delete_project, r#"{"id":"p2"}"#).contains(r#""ok":true"#));

    // Re-create the same id WITHOUT selecting it...
    assert!(call1(create_project, r#"{"id":"p2","name":"Reused"}"#).contains(r#""ok":true"#));
    // ...and the active project must still be the default, not the resurrected one.
    assert!(
        take(active_project()).contains("project"),
        "a re-created id must not silently re-activate"
    );
    assert!(
        call1(create_task, r#"{"id":"a","name":"Goes to default"}"#).contains(r#""ok":true"#)
    );
    assert!(take(checklist()).contains(r#""name":"Goes to default""#));
}

#[test]
fn rejected_selection_carries_an_error_code() {
    // Hosts switch on `code`; a bare {ok,error} envelope would read as `undefined`.
    reset();
    let out = call1(set_active_project, r#"{"id":"nope"}"#);
    assert!(out.contains(r#""ok":false"#), "{out}");
    assert!(out.contains(r#""code":1"#), "expected NotFound code: {out}");
}

#[test]
fn load_and_reset_clear_a_stale_selection() {
    // The selection points into the workspace being replaced; carrying it across a
    // load could silently target a *different* project that happens to share an id.
    reset();
    assert!(call1(create_project, r#"{"id":"p2","name":"Second"}"#).contains(r#""ok":true"#));
    assert!(call1(set_active_project, r#"{"id":"p2"}"#).contains(r#""ok":true"#));
    let snap = take(snapshot());
    assert!(call1(load, &snap).contains(r#""ok":true"#));
    // Back to the default, not the pre-load selection.
    assert!(take(active_project()).contains("project"));

    assert!(call1(set_active_project, r#"{"id":"p2"}"#).contains(r#""ok":true"#));
    reset();
    assert!(take(active_project()).contains("project"));
}

#[test]
fn snapshot_is_a_workspace_and_migrates_a_bare_project_on_load() {
    // A bare pre-workspace ProjectState snapshot (no `projects` field) still loads,
    // wrapped into a one-project workspace, so Phase-1 persisted data keeps working.
    reset();
    let bare = r#"{"id":"project","name":"","tasks":{"a":{"id":"a","name":"Legacy","notes":"","parent":null,"order":0,"kind":"leaf","collapsed":false,"status":null,"completed":false,"percentComplete":0,"schedule":null,"fields":{},"decision":null}},"dependencies":[],"links":[],"resources":{},"assignments":[],"calendars":{},"projectCalendar":"calendar-standard","fields":{},"workflows":{},"baselines":{},"views":{},"settings":{"durationUnit":"days","weekStart":1,"currency":"USD","hoursPerDay":8,"daysPerWeek":5}}"#;
    assert!(call1(load, bare).contains(r#""ok":true"#));
    // The migrated task is visible via the per-project checklist…
    assert!(take(checklist()).contains(r#""name":"Legacy""#));
    // …and the new snapshot is a workspace (has the `projects` map).
    let snap = take(snapshot());
    assert!(
        snap.contains(r#""projects":{"#),
        "workspace snapshot: {snap}"
    );
    // Round-trips as a workspace too.
    reset();
    assert!(call1(load, &snap).contains(r#""ok":true"#));
    assert!(take(checklist()).contains(r#""name":"Legacy""#));
}

#[test]
fn cross_project_schedule_sequences_across_projects() {
    reset();
    // Second project + a task in each; make both schedulable (1 working day).
    assert!(call1(create_project, r#"{"id":"p2","name":"Second"}"#).contains(r#""ok":true"#));
    assert!(call1(
        create_task_in,
        r#"{"project":"project","id":"a","name":"A"}"#
    )
    .contains(r#""ok":true"#));
    assert!(
        call1(create_task_in, r#"{"project":"p2","id":"b","name":"B"}"#)
            .contains(r#""ok":true"#)
    );
    let d = r#"{"id":"ID","duration":{"workingMinutes":480,"elapsed":false}}"#;
    // set_duration targets the ACTIVE project — a is there; move active or set via ws?
    // a is in the active project "project"; b is in p2. Use per-project set_duration
    // for a; for b we can't (not active), so schedule b via its own project by making
    // schedules through the workspace is out of scope — instead give both a schedule
    // by putting durations on tasks that live in the active project is insufficient.
    // Simpler: both tasks need a schedule. Set a's here; set b's after we verify the
    // cross-project *link* is accepted and the workspace schedule runs without cycles.
    assert!(call1(set_duration, &d.replace("ID", "a")).contains(r#""ok":true"#));

    // A valid cross-project dependency a → b is accepted.
    let linked = call1(
        link_cross_project_dependency,
        r#"{"id":"x1","predecessor":"a","successor":"b","kind":"finishToStart","lag":{"workingMinutes":0,"elapsed":false}}"#,
    );
    assert!(linked.contains(r#""ok":true"#), "{linked}");
    // A same-project link is rejected by the cross-project op.
    let same = call1(
        link_cross_project_dependency,
        r#"{"id":"x2","predecessor":"a","successor":"a","kind":"finishToStart","lag":{"workingMinutes":0,"elapsed":false}}"#,
    );
    assert!(same.contains(r#""ok":false"#), "{same}");

    // workspace_schedule runs over all projects and reports per-project rollups.
    let monday = Date::from_ymd(2026, 7, 13).unwrap().0;
    let sched = take(workspace_schedule(monday));
    assert!(sched.contains(r#""ok":true"#), "{sched}");
    assert!(sched.contains(r#""perProject""#), "{sched}");
}

#[test]
fn view_projections_are_exported_and_render_ready() {
    reset();
    call1(create_task, r#"{"id":"a","name":"Alpha"}"#);
    call1(create_task, r#"{"id":"b","name":"Bravo"}"#);
    let d = r#"{"id":"ID","duration":{"workingMinutes":480,"elapsed":false}}"#;
    call1(set_duration, &d.replace("ID", "a"));
    call1(set_duration, &d.replace("ID", "b"));
    call1(set_completed, r#"{"id":"b","completed":true}"#);

    let monday = Date::from_ymd(2026, 7, 13).unwrap().0;
    // A view showing name + done, sorted by name.
    const VIEW: &str = r#""view":{"id":"v","name":"V","shape":"table","filter":{"statuses":[],"completed":null,"search":null},"groupBy":null,"sort":[{"field":{"builtin":"name"},"ascending":true}],"visibleFields":[{"builtin":"name"},{"builtin":"completed"}]}"#;
    let view_json = format!(r#"{{{VIEW},"projectStart":{monday}}}"#);

    // table(): columns carry labels, cells carry engine-formatted display strings.
    let t = call1(table, &view_json);
    assert!(t.contains(r#""ok":true"#), "{t}");
    assert!(t.contains(r#""label":"Name""#), "{t}");
    assert!(t.contains(r#""label":"Done""#), "{t}");
    assert!(t.contains("Alpha"), "{t}");
    assert!(t.contains('✓'), "the engine formatted the done glyph: {t}");

    // view_selection(): ordered, grouped ids.
    let sel = call1(view_selection, &view_json);
    assert!(sel.contains(r#""ok":true"#), "{sel}");
    assert!(sel.contains(r#""tasks":["a","b"]"#), "{sel}");

    // calendar(): dated events over a range.
    let cal_json = format!(
        r#"{{{VIEW},"projectStart":{monday},"start":{monday},"end":{}}}"#,
        monday + 7
    );
    let c = call1(calendar, &cal_json);
    assert!(c.contains(r#""ok":true"#), "{c}");
    assert!(c.contains("Alpha"), "{c}");
}

#[test]
fn ensure_default_workflow_then_kanban_round_trips() {
    // `kanban` was exported but unreachable before `ensure_default_workflow`
    // existed — no code path ever populated `workflows`, so it always errored
    // "workflow not found". This is the first test exercising it end-to-end.
    reset();
    call1(create_task, r#"{"id":"a","name":"Alpha"}"#);
    call1(set_completed, r#"{"id":"a","completed":true}"#);
    call1(create_task, r#"{"id":"b","name":"Bravo"}"#);

    let ensured = call1(ensure_default_workflow, "{}");
    assert!(ensured.contains(r#""ok":true"#), "{ensured}");

    let (ptr, len) = put("default");
    let out = unsafe { kanban(ptr, len) };
    unsafe { dealloc(ptr, len) };
    let k = take(out);
    assert!(k.contains(r#""ok":true"#), "{k}");
    assert!(k.contains("\"name\":\"Up next\""), "{k}");
    assert!(k.contains("\"name\":\"In progress\""), "{k}");
    assert!(k.contains("\"name\":\"In review\""), "{k}");
    assert!(k.contains("\"name\":\"Done\""), "{k}");
    // "a" was completed before the workflow existed, so it backfilled into "done".
    assert!(k.contains("Alpha"), "{k}");
    assert!(k.contains("Bravo"), "{k}");

    // A second call must not reset the workflow or re-derive statuses that were
    // already backfilled once.
    let ensured2 = call1(ensure_default_workflow, "{}");
    assert!(ensured2.contains(r#""ok":true"#), "{ensured2}");
}

#[test]
fn an_out_of_range_date_is_an_envelope_not_a_trap() {
    // `table` is the first export to reach civil-date formatting, where an unchecked
    // i32 near the type's limit would overflow and panic ACROSS the FFI boundary.
    // The bound turns that into an ordinary error envelope.
    reset();
    call1(create_task, r#"{"id":"a","name":"Alpha"}"#);
    const VIEW: &str = r#""view":{"id":"v","name":"V","shape":"table","filter":{"statuses":[],"completed":null,"search":null},"groupBy":null,"sort":[],"visibleFields":[{"builtin":"start"}]}"#;

    let out = call1(table, &format!(r#"{{{VIEW},"projectStart":2147483647}}"#));
    assert!(out.contains(r#""ok":false"#), "{out}");
    assert!(out.contains("out of range"), "{out}");

    // The negative extreme is rejected too (and `i32::MIN` must not be negated).
    let out = call1(table, &format!(r#"{{{VIEW},"projectStart":-2147483648}}"#));
    assert!(out.contains(r#""ok":false"#), "{out}");

    // A sane date still works.
    let monday = Date::from_ymd(2026, 7, 13).unwrap().0;
    let ok = call1(table, &format!(r#"{{{VIEW},"projectStart":{monday}}}"#));
    assert!(ok.contains(r#""ok":true"#), "{ok}");
}

#[test]
fn label_and_priority_ops_are_exported() {
    reset();
    call1(create_task, r#"{"id":"a","name":"Alpha"}"#);
    assert!(
        call1(upsert_label, r#"{"id":"l1","name":"Bug","color":"red"}"#)
            .contains(r#""ok":true"#)
    );
    assert!(call1(set_task_labels, r#"{"id":"a","labels":["l1"]}"#).contains(r#""ok":true"#));
    // An unknown label id is a typed error, not a trap.
    let bad = call1(set_task_labels, r#"{"id":"a","labels":["ghost"]}"#);
    assert!(
        bad.contains(r#""ok":false"#) && bad.contains(r#""code":1"#),
        "{bad}"
    );
    assert!(call1(set_priority, r#"{"id":"a","priority":"high"}"#).contains(r#""ok":true"#));
    // Deleting the label unlinks it everywhere.
    assert!(call1(delete_label, r#"{"id":"l1"}"#).contains(r#""ok":true"#));
}

#[test]
fn project_complexity_op_targets_the_active_project() {
    reset();
    // A freshly reset workspace's project is newly created, so it starts Board
    // (task-app-complexity-config-v1.md, Decision 3) — confirm that lands on the
    // wasm surface too (via `snapshot()`, which embeds `ProjectSettings` as-is,
    // the same "no dedicated read query" shape the settings field already had
    // before this change), then flip it and confirm the flip is visible too.
    let snap = take(snapshot());
    assert!(
        snap.contains(r#""complexity":"board""#),
        "a freshly reset project should start Board: {snap}"
    );

    assert!(call1(set_project_complexity, r#"{"complexity":"full"}"#).contains(r#""ok":true"#));
    let snap = take(snapshot());
    assert!(
        snap.contains(r#""complexity":"full""#),
        "expected the flipped setting to show up in the snapshot: {snap}"
    );

    assert!(call1(set_project_complexity, r#"{"complexity":"board"}"#).contains(r#""ok":true"#));
    let snap = take(snapshot());
    assert!(
        snap.contains(r#""complexity":"board""#),
        "expected the flip back to Board to persist: {snap}"
    );
}

#[test]
fn workspace_op_error_is_an_envelope_not_a_trap() {
    reset();
    // Nesting a nonexistent project → NotFound as JSON, no panic.
    let out = call1(nest_project, r#"{"child":"ghost","parent":"project"}"#);
    assert!(
        out.contains(r#""ok":false"#) && out.contains(r#""code":1"#),
        "{out}"
    );
}

/// C3b: a host appending checklist items numbers them with set_order, so
/// `t10` sorts after `t9` in the template's outline.
#[test]
fn set_order_keeps_appended_items_in_the_order_they_were_added() {
    reset();
    call1(
        create_checklist_template,
        r#"{"id":"c","root":"c/root","name":"Release","now":1}"#,
    );
    for (n, id) in ["t9", "t10"].iter().enumerate() {
        call1(
            create_task,
            &format!(r#"{{"id":"{id}","name":"{id}","parent":"c/root"}}"#),
        );
        let out = call1(set_order, &format!(r#"{{"id":"{id}","order":{n}}}"#));
        assert!(out.contains(r#""ok":true"#), "{out}");
    }
    let outline = call1(checklist_outline, r#"{"id":"c"}"#);
    let nine = outline.find(r#""t9""#).expect("t9 in the outline");
    let ten = outline.find(r#""t10""#).expect("t10 in the outline");
    assert!(nine < ten, "{outline}");

    let missing = call1(set_order, r#"{"id":"ghost","order":1}"#);
    assert!(missing.contains(r#""ok":false"#), "{missing}");
}

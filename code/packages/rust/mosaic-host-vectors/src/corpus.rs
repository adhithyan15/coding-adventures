//! # The corpus
//!
//! The vectors themselves, embedded at compile time. Embedding means that no
//! code here opens a file, so there is no path for a hostile vector to steer
//! (CWE-22 and CWE-59 cannot arise: there are no paths).

/// The three vectors for the conformance counter app
/// (`mosaic-app-conformance`), as `(name, source)` pairs.
pub const COUNTER: [(&str, &str); 3] = [
    (
        "counter_starts_at_zero",
        include_str!("../vectors/counter_starts_at_zero.json"),
    ),
    (
        "counter_increments",
        include_str!("../vectors/counter_increments.json"),
    ),
    (
        "counter_requests_two_effects",
        include_str!("../vectors/counter_requests_two_effects.json"),
    ),
];

/// The `HostButton` vectors of UI96 brick 7: the first user-interface
/// vectors, as `(name, source)` pairs. Each asks for input **and** an agent.
/// Since brick 8 the two that press state the authority an agent needs for it
/// (`grant`), and the disabled one says how the press ends (`outcome`).
pub const HOST_BUTTON: [(&str, &str); 3] = [
    (
        "host_button_press_dispatches_once",
        include_str!("../vectors/host_button_press_dispatches_once.json"),
    ),
    (
        "host_button_disabled_dispatches_nothing",
        include_str!("../vectors/host_button_disabled_dispatches_nothing.json"),
    ),
    (
        "host_button_reader_transcript",
        include_str!("../vectors/host_button_reader_transcript.json"),
    ),
];

/// The vectors of UI96 brick 8, about what an agent may see and ask.
pub const AGENT: [(&str, &str); 9] = [
    (
        "agent_default_snapshot_withholds_remote_name",
        include_str!("../vectors/agent_default_snapshot_withholds_remote_name.json"),
    ),
    (
        "agent_remote_grant_reads_the_name",
        include_str!("../vectors/agent_remote_grant_reads_the_name.json"),
    ),
    (
        "agent_disabled_is_refused_by_either_path",
        include_str!("../vectors/agent_disabled_is_refused_by_either_path.json"),
    ),
    (
        "agent_stale_after_remove",
        include_str!("../vectors/agent_stale_after_remove.json"),
    ),
    (
        "agent_flood_is_refused_by_budget",
        include_str!("../vectors/agent_flood_is_refused_by_budget.json"),
    ),
    (
        "agent_action_outside_the_grant",
        include_str!("../vectors/agent_action_outside_the_grant.json"),
    ),
    (
        "agent_irreversible_needs_confirmation",
        include_str!("../vectors/agent_irreversible_needs_confirmation.json"),
    ),
    (
        "agent_focus_cannot_aim_a_press",
        include_str!("../vectors/agent_focus_cannot_aim_a_press.json"),
    ),
    ("agent_focus", include_str!("../vectors/agent_focus.json")),
];

/// Committed vectors allowed a `drive` other than `both`, each with why.
///
/// Every UI vector is meant to be driven by input **and** by an agent, from
/// the beginning (UI96 rules F15 and F16). Narrowing that is an exception, and
/// an exception is written down here, as `(vector name, reason)`, where a
/// reviewer sees it. `tests/corpus.rs` refuses any other, and any stale row.
///
/// Each row is a refusal that only an agent can meet, so there is no input run
/// that could agree with it.
pub const DRIVE_EXCEPTIONS: &[(&str, &str)] = &[
    (
        "agent_flood_is_refused_by_budget",
        "a person's presses are not budgeted",
    ),
    ("agent_focus_cannot_aim_a_press", "a person holds no grant"),
    ("agent_action_outside_the_grant", "a person holds no grant"),
    (
        "agent_irreversible_needs_confirmation",
        "a person pressing is the confirmation an agent lacks",
    ),
];

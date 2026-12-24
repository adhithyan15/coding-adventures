//! What `smart_home.command` tells a model on a path with no integration
//! (#22156).
//!
//! The bridge owns no device transport. Nothing behind it turns a command
//! into a network call, so the honest answer is "not sent", and the state a
//! later `get_state` returns must be whatever the device last reported --
//! never the value the model asked for.
//!
//! ```text
//! model --command--> bridge --> runtime --X--> (no integration) --> device
//!                                  |
//!                                  +-- result: not_dispatched, accepted=false
//!                                  +-- state cache: untouched
//! ```

use super::*;

/// A bridge over the Hue-style fixture with the whole surface granted, so
/// that what is observed is dispatch honesty and not a missing grant.
fn fixture() -> (
    SmartHomeToolBridge<InMemoryStorageBackend>,
    TestSmartHomeController,
) {
    let controller = test_controller(hue_lighting_runtime());
    controller
        .borrow_mut()
        .registry_mut()
        .upsert_capability_grant(CapabilityGrant::for_all_smart_home(
            CapabilityGrantId::trusted("grant-smart-home"),
            AgentId::trusted(AGENT_ID),
            PrivilegeTier::HumanApproval,
            "user:test",
            1_000,
        ));
    let bridge = SmartHomeToolBridge::new(controller.clone(), AgentId::trusted(AGENT_ID));
    (bridge, controller)
}

/// Run one call through the model-facing entry point and return its output.
fn call(
    bridge: &SmartHomeToolBridge<InMemoryStorageBackend>,
    call_id: &str,
    tool_id: &str,
    arguments: JsonValue,
    at: u64,
) -> JsonValue {
    let result = bridge
        .invoke_for_agent(&request(call_id, tool_id, arguments, at))
        .expect("tool registers");
    assert!(result.ok, "{tool_id} failed: {:?}", result.error);
    result.output.expect("output")
}

fn light_state(bridge: &SmartHomeToolBridge<InMemoryStorageBackend>, at: u64) -> JsonValue {
    call(
        bridge,
        &format!("call-state-{at}"),
        SMART_HOME_GET_STATE_TOOL_ID,
        object([("entity_id", string("entity-light-1"))]),
        at,
    )
}

#[test]
fn an_undispatched_command_is_not_reported_as_done_or_as_device_state() {
    let (bridge, controller) = fixture();
    let before = light_state(&bridge, 1_000);

    let output = call(
        &bridge,
        "call-turn-on",
        SMART_HOME_COMMAND_TOOL_ID,
        object([
            ("entity_id", string("entity-light-1")),
            ("command_type", string("turn_on")),
        ]),
        1_001,
    );
    assert_eq!(field(&output, "status"), Some(&string("not_dispatched")));
    assert_eq!(field(&output, "accepted"), Some(&JsonValue::Bool(false)));
    let Some(JsonValue::String(message)) = field(&output, "message") else {
        panic!("a command that was not sent must say so");
    };
    assert!(message.contains("not sent to the device"), "{message}");

    // The commanded value must not become the device's state.
    let after = light_state(&bridge, 1_002);
    assert_eq!(field(&after, "has_state"), field(&before, "has_state"));
    assert_eq!(field(&after, "state"), field(&before, "state"));
    assert_eq!(controller.borrow().optimistic_state_count(), 0);

    // Audit readers count it as its own outcome, and as a failure.
    let summary = call(
        &bridge,
        "call-summary",
        SMART_HOME_GET_COMMAND_RESULT_SUMMARY_TOOL_ID,
        object([("status", string("not_dispatched"))]),
        1_003,
    );
    let summary = field(&summary, "summary").expect("summary");
    assert_eq!(field(summary, "not_dispatched_results"), Some(&integer(1)));
    assert_eq!(field(summary, "accepted_results"), Some(&integer(0)));
    assert_eq!(field(summary, "failure_results"), Some(&integer(1)));
}

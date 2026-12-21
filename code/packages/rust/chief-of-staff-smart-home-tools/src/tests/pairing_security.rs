//! Security tests for the two model-facing pairing tools (#22154, #22155).
//!
//! A model reaches `pair_bridge` and `complete_pairing` only through
//! `SmartHomeToolBridge::invoke_for_agent`. These tests drive that entry
//! point, with fakes for every collaborator and no patching of anything.

use super::*;
use smart_home_runtime::{PairingSessionStatus, RuntimePairingSession};

const OTHER_PRINCIPAL: &str = "agent:other-principal";
const BOUND_REF: &str = "vault://smart-home/hue/bridge-1/session-credential";
const SESSION_ID: &str = "pairing-session-security";
const BRIDGE_ID: &str = "bridge-1";

/// A bridge whose `bridge-1` is awaiting pairing, with both principals
/// granted the whole surface so that what is observed is the pairing rules
/// and not a missing grant.
fn pairing_fixture() -> (
    SmartHomeToolBridge<InMemoryStorageBackend>,
    TestSmartHomeController,
) {
    let controller = test_controller(hue_lighting_runtime());
    {
        let mut runtime = controller.borrow_mut();
        for (grant_id, principal) in [
            ("grant-agent", AGENT_ID),
            ("grant-other", OTHER_PRINCIPAL),
        ] {
            runtime.registry_mut().upsert_capability_grant(
                CapabilityGrant::for_all_smart_home(
                    CapabilityGrantId::trusted(grant_id),
                    AgentId::trusted(principal),
                    PrivilegeTier::HumanApproval,
                    "user:test",
                    1_000,
                ),
            );
        }
        let mut bridge = runtime
            .registry()
            .bridge(&BridgeId::trusted(BRIDGE_ID))
            .cloned()
            .expect("fixture bridge");
        bridge.health = Health::Unpaired;
        bridge.last_seen_at_ms = None;
        bridge.auth_ref = None;
        runtime.registry_mut().upsert_bridge(bridge).unwrap();
    }
    let bridge = SmartHomeToolBridge::new(controller.clone(), AgentId::trusted(AGENT_ID));
    (bridge, controller)
}

/// Start a pending session as trusted code would: `requested_by` is the
/// starter, and `bound_ref` is the credential reference bound by trusted code.
fn start_session(
    controller: &TestSmartHomeController,
    session_id: &str,
    starter: &str,
    bound_ref: Option<&str>,
) {
    let mut runtime = controller.borrow_mut();
    let bridge = runtime
        .registry()
        .bridge(&BridgeId::trusted(BRIDGE_ID))
        .cloned()
        .unwrap();
    let mut session = RuntimePairingSession::pending(
        RuntimePairingSessionId::trusted(session_id),
        &bridge,
        AgentId::trusted(starter),
        1_000,
        2_000,
        Vec::new(),
    );
    session.vault_ref = bound_ref.map(VaultRef::trusted);
    runtime.start_pairing_session(session).unwrap();
}

fn complete_call(call_id: &str, principal: &str, arguments: JsonValue, at: u64) -> ToolInvocationRequest {
    let mut call = request(call_id, SMART_HOME_COMPLETE_PAIRING_TOOL_ID, arguments, at);
    call.agent_id = Some(principal.to_string());
    call
}

fn session_status(controller: &TestSmartHomeController) -> PairingSessionStatus {
    controller
        .borrow()
        .pairing_session(&RuntimePairingSessionId::trusted(SESSION_ID))
        .expect("session")
        .status
}

fn bridge_state(controller: &TestSmartHomeController) -> (Health, Option<u64>, Option<VaultRef>) {
    let runtime = controller.borrow();
    let bridge = runtime
        .registry()
        .bridge(&BridgeId::trusted(BRIDGE_ID))
        .unwrap();
    (
        bridge.health,
        bridge.last_seen_at_ms,
        bridge.auth_ref.clone(),
    )
}

fn call_error(result: &ToolResult) -> &ToolCallError {
    result.error.as_ref().expect("the call should have failed")
}

#[test]
fn another_principal_cannot_complete_a_session_it_did_not_start() {
    let (bridge, controller) = pairing_fixture();
    start_session(&controller, SESSION_ID, OTHER_PRINCIPAL, Some(BOUND_REF));

    let denied = bridge
        .invoke_for_agent(&complete_call(
            "call-not-owner",
            AGENT_ID,
            object([("session_id", string(SESSION_ID))]),
            1_500,
        ))
        .unwrap();
    assert!(!denied.ok, "a non-owner completed the session");

    // Indistinguishable from a session that does not exist.
    let missing = bridge
        .invoke_for_agent(&complete_call(
            "call-missing",
            AGENT_ID,
            object([("session_id", string("pairing-session-nope"))]),
            1_500,
        ))
        .unwrap();
    assert!(!missing.ok);
    assert_eq!(call_error(&denied).kind, call_error(&missing).kind);
    assert_eq!(
        call_error(&denied).message.replace(SESSION_ID, "ID"),
        call_error(&missing)
            .message
            .replace("pairing-session-nope", "ID"),
        "the error reveals whether the session exists"
    );

    assert_eq!(session_status(&controller), PairingSessionStatus::PendingUserPresence);
    assert_eq!(bridge_state(&controller), (Health::Unpaired, None, None));
}

#[test]
fn the_session_owner_completes_with_the_bound_ref_and_stays_unobserved() {
    let (bridge, controller) = pairing_fixture();
    start_session(&controller, SESSION_ID, AGENT_ID, Some(BOUND_REF));

    let done = bridge
        .invoke_for_agent(&complete_call(
            "call-owner",
            AGENT_ID,
            object([("session_id", string(SESSION_ID))]),
            1_500,
        ))
        .unwrap();
    assert!(done.ok, "owner completion failed: {:?}", done.error);

    assert_eq!(session_status(&controller), PairingSessionStatus::Completed);
    let (health, last_seen, auth_ref) = bridge_state(&controller);
    assert_eq!(auth_ref, Some(VaultRef::trusted(BOUND_REF)));
    // The model's word is not an observation of the bridge.
    assert_eq!(health, Health::Unpaired, "bridge marked online on the model's word");
    assert_eq!(last_seen, None, "last_seen set on the model's word");
}

#[test]
fn a_supplied_completed_at_ms_is_rejected_and_expiry_uses_the_trusted_clock() {
    let (bridge, controller) = pairing_fixture();
    start_session(&controller, SESSION_ID, AGENT_ID, Some(BOUND_REF));

    // Replay: the trusted clock is past expiry (2_000); the model claims 0.
    let replay = bridge
        .invoke_for_agent(&complete_call(
            "call-replay",
            AGENT_ID,
            object([
                ("session_id", string(SESSION_ID)),
                ("completed_at_ms", integer(0)),
            ]),
            2_500,
        ))
        .unwrap();
    assert!(!replay.ok, "an expired session completed on a supplied time");
    assert_eq!(call_error(&replay).kind, ToolErrorKind::ToolValidationError);
    assert_eq!(session_status(&controller), PairingSessionStatus::PendingUserPresence);

    // Without the field the trusted clock decides, and it says expired.
    let expired = bridge
        .invoke_for_agent(&complete_call(
            "call-expired",
            AGENT_ID,
            object([("session_id", string(SESSION_ID))]),
            2_500,
        ))
        .unwrap();
    assert!(!expired.ok);
    assert_eq!(call_error(&expired).kind, ToolErrorKind::ToolConflict);
    assert_eq!(bridge_state(&controller), (Health::Unpaired, None, None));
}

#[test]
fn a_model_chosen_vault_ref_is_refused() {
    let (bridge, controller) = pairing_fixture();
    start_session(&controller, SESSION_ID, AGENT_ID, Some(BOUND_REF));

    let chosen = bridge
        .invoke_for_agent(&complete_call(
            "call-chosen-ref",
            AGENT_ID,
            object([
                ("session_id", string(SESSION_ID)),
                ("vault_ref", string("vault://other-integration/secret")),
            ]),
            1_500,
        ))
        .unwrap();
    assert!(!chosen.ok, "a model-chosen vault_ref was accepted");
    assert_eq!(call_error(&chosen).kind, ToolErrorKind::ToolValidationError);
    assert_eq!(session_status(&controller), PairingSessionStatus::PendingUserPresence);
    assert_eq!(bridge_state(&controller), (Health::Unpaired, None, None));
}

#[test]
fn completion_refuses_when_trusted_code_bound_no_credential() {
    let (bridge, controller) = pairing_fixture();
    start_session(&controller, SESSION_ID, AGENT_ID, None);

    let unbound = bridge
        .invoke_for_agent(&complete_call(
            "call-unbound",
            AGENT_ID,
            object([("session_id", string(SESSION_ID))]),
            1_500,
        ))
        .unwrap();
    assert!(!unbound.ok, "completed with no credential bound to the session");
    assert_eq!(session_status(&controller), PairingSessionStatus::PendingUserPresence);
    assert_eq!(bridge_state(&controller), (Health::Unpaired, None, None));
}

#[test]
fn a_blank_bound_ref_is_refused() {
    let (bridge, controller) = pairing_fixture();
    start_session(&controller, SESSION_ID, AGENT_ID, Some("   "));

    let blank = bridge
        .invoke_for_agent(&complete_call(
            "call-blank",
            AGENT_ID,
            object([("session_id", string(SESSION_ID))]),
            1_500,
        ))
        .unwrap();
    assert!(!blank.ok);
    assert_eq!(bridge_state(&controller), (Health::Unpaired, None, None));
}

fn pair_call() -> ToolInvocationRequest {
    request(
        "call-pair-bridge",
        SMART_HOME_PAIR_BRIDGE_TOOL_ID,
        object([
            ("session_id", string("pairing-session-new")),
            ("bridge_id", string(BRIDGE_ID)),
            ("expires_at_ms", integer(5_000)),
        ]),
        1_100,
    )
}

fn session_exists(controller: &TestSmartHomeController, id: &str) -> bool {
    controller
        .borrow()
        .pairing_session(&RuntimePairingSessionId::trusted(id))
        .is_some()
}

#[test]
fn a_tier2_tool_on_the_agent_surface_needs_an_approval_it_never_gets_by_default() {
    let (bridge, controller) = pairing_fixture();

    let held = bridge.invoke_for_agent(&pair_call()).unwrap();
    assert!(!held.ok, "pair_bridge ran with no approval");
    assert_eq!(call_error(&held).kind, ToolErrorKind::ToolApprovalRequired);
    assert!(!session_exists(&controller, "pairing-session-new"));
}

//! Security tests for the two model-facing pairing tools (#22154, #22155).
//!
//! A model reaches `pair_bridge` and `complete_pairing` only through
//! `SmartHomeToolBridge::invoke_for_agent`. These tests drive that entry
//! point, with fakes for every collaborator and no patching of anything.

use super::*;
use chief_of_staff_tool_api::ApprovalAssurance;
use smart_home_runtime::{PairingSessionStatus, RuntimePairingSession};
use std::sync::Mutex;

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
        for (grant_id, principal) in [("grant-agent", AGENT_ID), ("grant-other", OTHER_PRINCIPAL)] {
            runtime
                .registry_mut()
                .upsert_capability_grant(CapabilityGrant::for_all_smart_home(
                    CapabilityGrantId::trusted(grant_id),
                    AgentId::trusted(principal),
                    PrivilegeTier::HumanApproval,
                    "user:test",
                    1_000,
                ));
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
    let bridge = SmartHomeToolBridge::new(controller.clone(), AgentId::trusted(AGENT_ID))
        .with_approval_provider(FakeApprovals::new(true));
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
    let session = RuntimePairingSession::pending(
        RuntimePairingSessionId::trusted(session_id),
        &bridge,
        AgentId::trusted(starter),
        1_000,
        2_000,
        Vec::new(),
    );
    runtime.start_pairing_session(session).unwrap();
    if let Some(bound_ref) = bound_ref {
        runtime
            .bind_pairing_credential(
                &RuntimePairingSessionId::trusted(session_id),
                &BridgeId::trusted(BRIDGE_ID),
                &AgentId::trusted(starter),
                bound_ref,
                1_000,
            )
            .unwrap();
    }
}

fn complete_call(
    call_id: &str,
    principal: &str,
    arguments: JsonValue,
    at: u64,
) -> ToolInvocationRequest {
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

/// A fake approval surface. `approve` decides whether the (simulated) human
/// approves; `asked` records every challenge it was shown, so a test can also
/// prove it was NOT consulted.
struct FakeApprovals {
    approve: bool,
    asked: Mutex<Vec<String>>,
}

impl FakeApprovals {
    fn new(approve: bool) -> Arc<Self> {
        Arc::new(Self {
            approve,
            asked: Mutex::new(Vec::new()),
        })
    }

    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }
}

impl ToolApprovalProvider for FakeApprovals {
    fn approve(&self, challenge: &ToolApprovalChallenge) -> Option<ToolApprovalGrant> {
        self.asked.lock().unwrap().push(challenge.tool_id.clone());
        self.approve.then(|| {
            challenge.grant(
                "user:approver",
                challenge.requested_at,
                challenge.required_assurance,
            )
        })
    }
}

/// Grants for a different call than the one challenged: a confused or hostile
/// approval surface. The runtime must still refuse.
struct MisboundApprovals;

impl ToolApprovalProvider for MisboundApprovals {
    fn approve(&self, challenge: &ToolApprovalChallenge) -> Option<ToolApprovalGrant> {
        Some(
            ToolApprovalGrant::new(
                "some-other-call",
                challenge.tool_id.clone(),
                "user:approver",
                challenge.requested_at,
            )
            .with_challenge_id("approval:some-other-call")
            .with_assurance(ApprovalAssurance::required_for(challenge.required_tier)),
        )
    }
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

    assert_eq!(
        session_status(&controller),
        PairingSessionStatus::PendingUserPresence
    );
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
    assert_eq!(
        health,
        Health::Unpaired,
        "bridge marked online on the model's word"
    );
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
    assert!(
        !replay.ok,
        "an expired session completed on a supplied time"
    );
    assert_eq!(call_error(&replay).kind, ToolErrorKind::ToolValidationError);
    assert_eq!(
        session_status(&controller),
        PairingSessionStatus::PendingUserPresence
    );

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
    assert_eq!(
        session_status(&controller),
        PairingSessionStatus::PendingUserPresence
    );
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
    assert!(
        !unbound.ok,
        "completed with no credential bound to the session"
    );
    assert_eq!(
        session_status(&controller),
        PairingSessionStatus::PendingUserPresence
    );
    assert_eq!(bridge_state(&controller), (Health::Unpaired, None, None));
}

#[test]
fn trusted_code_cannot_bind_a_blank_reference() {
    let (_bridge, controller) = pairing_fixture();
    start_session(&controller, SESSION_ID, AGENT_ID, None);

    let blank = controller.borrow_mut().bind_pairing_credential(
        &RuntimePairingSessionId::trusted(SESSION_ID),
        &BridgeId::trusted(BRIDGE_ID),
        &AgentId::trusted(AGENT_ID),
        "   ",
        1_000,
    );
    assert!(blank.is_err(), "a blank credential reference was bound");
}

fn pair_call() -> ToolInvocationRequest {
    request(
        "call-pair-bridge",
        SMART_HOME_PAIR_BRIDGE_TOOL_ID,
        object([
            ("session_id", string("pairing-session-new")),
            ("bridge_id", string(BRIDGE_ID)),
            ("ttl_ms", integer(5_000)),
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

fn bridge_with(
    controller: &TestSmartHomeController,
    provider: Option<Arc<dyn ToolApprovalProvider>>,
) -> SmartHomeToolBridge<InMemoryStorageBackend> {
    let bridge = SmartHomeToolBridge::new(controller.clone(), AgentId::trusted(AGENT_ID));
    match provider {
        Some(provider) => bridge.with_approval_provider(provider),
        None => bridge,
    }
}

#[test]
fn a_tier2_tool_on_the_agent_surface_needs_an_approval_it_never_gets_by_default() {
    let (_, controller) = pairing_fixture();
    // No provider injected: the default denies everything.
    let bridge = bridge_with(&controller, None);

    let held = bridge.invoke_for_agent(&pair_call()).unwrap();
    assert!(!held.ok, "pair_bridge ran with no approval");
    assert_eq!(call_error(&held).kind, ToolErrorKind::ToolApprovalRequired);
    assert!(!session_exists(&controller, "pairing-session-new"));

    start_session(&controller, SESSION_ID, AGENT_ID, Some(BOUND_REF));
    let held = bridge
        .invoke_for_agent(&complete_call(
            "call-complete-held",
            AGENT_ID,
            object([("session_id", string(SESSION_ID))]),
            1_500,
        ))
        .unwrap();
    assert_eq!(call_error(&held).kind, ToolErrorKind::ToolApprovalRequired);
    assert_eq!(
        session_status(&controller),
        PairingSessionStatus::PendingUserPresence
    );
}

#[test]
fn an_approving_provider_lets_the_tier2_tool_run() {
    let (_, controller) = pairing_fixture();
    let approvals = FakeApprovals::new(true);
    let bridge = bridge_with(&controller, Some(approvals.clone()));

    let allowed = bridge.invoke_for_agent(&pair_call()).unwrap();
    assert!(
        allowed.ok,
        "approved pair_bridge failed: {:?}",
        allowed.error
    );
    assert!(session_exists(&controller, "pairing-session-new"));
    assert_eq!(
        approvals.asked(),
        vec![SMART_HOME_PAIR_BRIDGE_TOOL_ID.to_string()]
    );
}

#[test]
fn a_declining_provider_holds_the_tier2_tool() {
    let (_, controller) = pairing_fixture();
    let approvals = FakeApprovals::new(false);
    let bridge = bridge_with(&controller, Some(approvals.clone()));

    let held = bridge.invoke_for_agent(&pair_call()).unwrap();
    assert_eq!(call_error(&held).kind, ToolErrorKind::ToolApprovalRequired);
    assert!(!session_exists(&controller, "pairing-session-new"));
    assert_eq!(approvals.asked().len(), 1);
}

#[test]
fn a_grant_bound_to_another_call_does_not_approve_this_one() {
    let (_, controller) = pairing_fixture();
    let bridge = bridge_with(&controller, Some(Arc::new(MisboundApprovals)));

    let refused = bridge.invoke_for_agent(&pair_call()).unwrap();
    assert!(!refused.ok, "a grant for another call approved this call");
    assert!(!session_exists(&controller, "pairing-session-new"));
}

#[test]
fn tier0_and_tier1_tools_need_no_approval_and_never_consult_the_provider() {
    let (_, controller) = pairing_fixture();
    let approvals = FakeApprovals::new(false);
    let bridge = bridge_with(&controller, Some(approvals.clone()));

    for tool_id in [
        SMART_HOME_LIST_BRIDGES_TOOL_ID,
        SMART_HOME_LIST_DEVICES_TOOL_ID,
        SMART_HOME_GET_HEALTH_TOOL_ID,
    ] {
        let definition = smart_home_tool_definition(tool_id).unwrap();
        assert!(definition.required_tier < ToolPrivilegeTier::Tier2);
        let result = bridge
            .invoke_for_agent(&request(
                &format!("call-{tool_id}"),
                tool_id,
                object([]),
                1_200,
            ))
            .unwrap();
        assert!(result.ok, "{tool_id} failed: {:?}", result.error);
    }
    assert!(approvals.asked().is_empty());
}

#[test]
fn only_the_pairing_tools_are_tier2_or_above_in_the_catalog() {
    let mut gated: Vec<String> = smart_home_tool_definitions()
        .into_iter()
        .filter(|definition| definition.required_tier >= ToolPrivilegeTier::Tier2)
        .map(|definition| definition.tool_id)
        .collect();
    gated.sort();
    assert_eq!(
        gated,
        vec![
            SMART_HOME_COMPLETE_PAIRING_TOOL_ID.to_string(),
            SMART_HOME_PAIR_BRIDGE_TOOL_ID.to_string(),
        ],
        "a tool gained or lost approval gating on the agent surface"
    );
}

/// An approved `pair_bridge` call at trusted time 1_100 with the given extra
/// lifetime arguments.
fn approved_pair(
    controller: &TestSmartHomeController,
    session_id: &str,
    lifetime: (&str, i64),
) -> ToolResult {
    let bridge = bridge_with(controller, Some(FakeApprovals::new(true)));
    bridge
        .invoke_for_agent(&request(
            &format!("call-{session_id}"),
            SMART_HOME_PAIR_BRIDGE_TOOL_ID,
            object([
                ("session_id", string(session_id)),
                ("bridge_id", string(BRIDGE_ID)),
                (lifetime.0, integer(lifetime.1)),
            ]),
            1_100,
        ))
        .unwrap()
}

#[test]
fn pair_bridge_refuses_a_lifetime_of_zero_or_above_the_bound() {
    let (_, controller) = pairing_fixture();
    // Ten minutes, spelled out so the test pins the bound D23 promises.
    let bound = 600_000;

    let longest = approved_pair(&controller, "pairing-longest", ("ttl_ms", bound));
    assert!(
        longest.ok,
        "the bound itself was refused: {:?}",
        longest.error
    );

    for (id, ttl) in [
        ("pairing-zero", 0),
        ("pairing-over", bound + 1),
        ("pairing-huge", i64::MAX),
        ("pairing-negative", -1),
    ] {
        let refused = approved_pair(&controller, id, ("ttl_ms", ttl));
        assert!(!refused.ok, "ttl_ms {ttl} was accepted");
        assert_eq!(
            call_error(&refused).kind,
            ToolErrorKind::ToolValidationError
        );
        assert!(!session_exists(&controller, id));
    }
}

#[test]
fn pair_bridge_computes_the_expiry_from_the_trusted_clock() {
    let (_, controller) = pairing_fixture();

    let started = approved_pair(&controller, "pairing-clock", ("ttl_ms", 30_000));
    assert!(started.ok, "pair_bridge failed: {:?}", started.error);

    let runtime = controller.borrow();
    let session = runtime
        .pairing_session(&RuntimePairingSessionId::trusted("pairing-clock"))
        .expect("session");
    assert_eq!(session.started_at_ms, 1_100);
    assert_eq!(session.expires_at_ms, 1_100 + 30_000);
}

#[test]
fn pair_bridge_rejects_a_supplied_expires_at_ms_as_an_unknown_field() {
    let (_, controller) = pairing_fixture();

    let refused = approved_pair(&controller, "pairing-forever", ("expires_at_ms", i64::MAX));
    assert!(!refused.ok, "a model-chosen expiry was accepted");
    assert_eq!(
        call_error(&refused).kind,
        ToolErrorKind::ToolValidationError
    );
    assert!(!session_exists(&controller, "pairing-forever"));
}

#[test]
fn completion_reports_that_a_credential_is_bound_without_naming_it() {
    let (bridge, controller) = pairing_fixture();
    start_session(&controller, SESSION_ID, AGENT_ID, Some(BOUND_REF));
    // The trusted surface, because it is the one that returns events too;
    // output and events come from the same handler on both surfaces.
    let mut tool_runtime = InMemoryToolRuntime::new();
    bridge.register_all(&mut tool_runtime).unwrap();

    let trace = tool_runtime.invoke_with_events(&complete_call(
        "call-no-echo",
        AGENT_ID,
        object([("session_id", string(SESSION_ID))]),
        1_500,
    ));
    assert!(trace.result.ok, "failed: {:?}", trace.result.error);
    let output = trace.result.output.as_ref().unwrap();
    assert_eq!(
        field(output, "credential_bound"),
        Some(&JsonValue::Bool(true))
    );
    assert_eq!(field(output, "vault_ref"), None);
    assert!(
        !format!("{output:?}{:?}", trace.events).contains(BOUND_REF),
        "the credential reference reached the model"
    );
}

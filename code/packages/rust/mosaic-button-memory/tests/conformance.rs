//! # Shared authored Button under injected host policies
use mosaic_button_host::{
    AgentAuthority, BackendId, ButtonOp, ButtonSession, ButtonSource, ButtonTarget, Degradation,
    Dispatch, DispatchActor, DispatchSink, HostError, MountProps, PresentationKind,
    ProviderRegistry, SessionId,
};
use mosaic_button_memory::MemoryButtonProvider;
use mosaic_semantics::{ActionKind, Provenance, RiskClass, Role, ViewText};
use std::{cell::RefCell, rc::Rc};
const MIL: &str = include_str!("../../../mosaic/mosaic-pkg-toolkit/src/Button.mil");
const MLL: &str = include_str!("../../../mosaic/mosaic-pkg-toolkit/src/Button.mll");
const STYLE: &str = include_str!("../../../mosaic/mosaic-pkg-toolkit/src/Button.light.msl");
#[derive(Clone)]
struct Scope {
    actor: &'static str,
    driver: &'static str,
    role: &'static str,
    name: &'static str,
    invoke: bool,
    focus: bool,
    read: bool,
}
impl AgentAuthority for Scope {
    fn actor(&self) -> &str {
        self.actor
    }
    fn driver_actor(&self) -> &str {
        self.driver
    }
    fn role(&self) -> &str {
        self.role
    }
    fn name(&self) -> &str {
        self.name
    }
    fn may_read_user_text(&self, _: ButtonTarget) -> bool {
        self.read
    }
    fn allows(&self, _: ButtonTarget, a: ButtonOp, r: RiskClass) -> bool {
        match a {
            ButtonOp::Invoke => self.invoke && r == RiskClass::Irreversible,
            ButtonOp::Focus => self.focus && r == RiskClass::Safe,
            ButtonOp::ScrollIntoView => r == RiskClass::Safe,
            ButtonOp::SetDisabled => false,
        }
    }
}
struct TranscriptHost;
impl AgentAuthority for TranscriptHost {
    fn actor(&self) -> &str {
        "writer"
    }
    fn driver_actor(&self) -> &str {
        "driver-w"
    }
    fn role(&self) -> &str {
        "assistant"
    }
    fn name(&self) -> &str {
        "Writer"
    }
    fn may_read_user_text(&self, _: ButtonTarget) -> bool {
        true
    }
    fn allows(&self, _: ButtonTarget, a: ButtonOp, r: RiskClass) -> bool {
        a == ButtonOp::Invoke && r == RiskClass::Irreversible
    }
}
struct QueueHost;
impl AgentAuthority for QueueHost {
    fn actor(&self) -> &str {
        "reader"
    }
    fn driver_actor(&self) -> &str {
        "driver-r"
    }
    fn role(&self) -> &str {
        "assistant"
    }
    fn name(&self) -> &str {
        "Reader"
    }
    fn may_read_user_text(&self, _: ButtonTarget) -> bool {
        false
    }
    fn allows(&self, _: ButtonTarget, _: ButtonOp, _: RiskClass) -> bool {
        false
    }
}
#[derive(Clone, Default)]
struct Transcript(Rc<RefCell<Vec<Dispatch>>>);
impl DispatchSink for Transcript {
    fn dispatch(&mut self, d: Dispatch) {
        self.0.borrow_mut().push(d)
    }
}
#[derive(Clone, Default)]
struct Queue(Rc<RefCell<Vec<String>>>);
impl DispatchSink for Queue {
    fn dispatch(&mut self, d: Dispatch) {
        self.0
            .borrow_mut()
            .push(format!("{:?}:{}", d.actor, d.emit))
    }
}
fn source() -> ButtonSource {
    ButtonSource::compile(MIL, MLL, Some(STYLE)).unwrap()
}
fn registry() -> (ProviderRegistry, BackendId) {
    let mut r = ProviderRegistry::new();
    let id = BackendId::new("memory", 1);
    r.register(Box::new(MemoryButtonProvider::new("memory", 1)))
        .unwrap();
    (r, id)
}
fn props(disabled: bool) -> MountProps {
    MountProps {
        label: "Submit".into(),
        disabled,
        variant: Some("primary".into()),
        size: Some("md".into()),
    }
}
#[test]
fn accessible_enabled_agent_dispatches_once_with_native_visual_degradation() {
    let (mut r, id) = registry();
    let mut sink = Transcript::default();
    let log = sink.0.clone();
    let (mut s, m) = ButtonSession::mount(
        &mut r,
        id,
        SessionId(41),
        source(),
        props(false),
        "keyboard-main",
        &mut sink,
    )
    .unwrap();
    assert_eq!(
        m.degradation,
        vec![Degradation::VisualsUnavailable {
            requested: PresentationKind::Styled
        }]
    );
    let v = s.accessibility_view().unwrap();
    assert_eq!(v.role, Role::Button);
    assert_eq!(v.name, "Submit");
    assert!(!v.states.disabled);
    assert!(!v.states.focused);
    assert!(v.reachable);
    assert!(v
        .actions
        .contains(&(ActionKind::Invoke, RiskClass::Irreversible)));
    let auth = Scope {
        actor: "agent-7",
        driver: "driver-7",
        role: "assistant",
        name: "Mosaic agent",
        invoke: true,
        focus: true,
        read: true,
    };
    {
        let mut p = s.bind_agent(&auth);
        let a = p.view().unwrap();
        assert_eq!(
            a.node.name,
            Some(ViewText::Shown {
                text: "Submit".into(),
                provenance: Provenance::User
            })
        );
        p.act(m.target, ButtonOp::Focus).unwrap();
        p.act(m.target, ButtonOp::Invoke).unwrap();
    }
    assert!(s.accessibility_view().unwrap().states.focused);
    assert_eq!(s.dispatch_count(), 1);
    drop(s);
    let e = log.borrow();
    assert_eq!(e.len(), 1);
    assert_eq!(
        e[0].actor,
        DispatchActor::Agent {
            driver_actor: "driver-7".into(),
            role: "assistant".into(),
            name: "Mosaic agent".into()
        }
    );
    assert_eq!(e[0].emit, "onClick");
}
#[test]
fn same_memory_provider_runs_under_a_second_host_that_denies_and_queues_separately() {
    let (mut r, id) = registry();
    let input = source();
    let mut t = Transcript::default();
    let tlog = t.0.clone();
    let (mut allowed, m1) = ButtonSession::mount(
        &mut r,
        id.clone(),
        SessionId(50),
        input.clone(),
        props(false),
        "pointer-host",
        &mut t,
    )
    .unwrap();
    let yes = TranscriptHost;
    allowed
        .bind_agent(&yes)
        .act(m1.target, ButtonOp::Invoke)
        .unwrap();
    drop(allowed);
    assert_eq!(tlog.borrow().len(), 1);
    let mut q = Queue::default();
    let qlog = q.0.clone();
    let (mut denied, m2) = ButtonSession::mount(
        &mut r,
        id,
        SessionId(51),
        input,
        props(false),
        "native-key",
        &mut q,
    )
    .unwrap();
    let no = QueueHost;
    {
        let mut port = denied.bind_agent(&no);
        assert_eq!(
            port.view().unwrap().node.name,
            Some(ViewText::Withheld {
                provenance: Provenance::User
            })
        );
        assert_eq!(
            port.act(m2.target, ButtonOp::Invoke),
            Err(HostError::PermissionDenied)
        );
    }
    assert_eq!(denied.dispatch_count(), 0);
    drop(denied);
    assert!(qlog.borrow().is_empty());
}
#[test]
fn disabled_denial_and_input_dispatch_use_distinct_typed_actors() {
    let (mut r, id) = registry();
    let mut sink = Transcript::default();
    let log = sink.0.clone();
    let (mut s, m) = ButtonSession::mount(
        &mut r,
        id,
        SessionId(61),
        source(),
        props(true),
        "host-keyboard",
        &mut sink,
    )
    .unwrap();
    let yes = Scope {
        actor: "agent",
        driver: "mapped-agent",
        role: "assistant",
        name: "Agent",
        invoke: true,
        focus: true,
        read: false,
    };
    assert_eq!(
        s.bind_agent(&yes).act(m.target, ButtonOp::Invoke),
        Err(HostError::Disabled)
    );
    assert_eq!(s.dispatch_count(), 0);
    drop(s);
    assert!(log.borrow().is_empty());
    let (mut r, id) = registry();
    let mut sink = Transcript::default();
    let log = sink.0.clone();
    let (mut s, m2) = ButtonSession::mount(
        &mut r,
        id,
        SessionId(62),
        source(),
        props(false),
        "host-keyboard",
        &mut sink,
    )
    .unwrap();
    assert_eq!(
        s.bind_agent(&yes).act(m.target, ButtonOp::Invoke),
        Err(HostError::StaleTarget)
    );
    s.activate_from_input(m2.target).unwrap();
    assert_eq!(s.dispatch_count(), 1);
    drop(s);
    let events = log.borrow();
    assert_eq!(events.len(), 1);
    assert_eq!(
        events[0].actor,
        DispatchActor::Input {
            host_actor: "host-keyboard".into()
        }
    );
}

#[test]
fn unsupported_fixture_variant_is_rejected_before_provider_mount() {
    let (mut registry, id) = registry();
    let mut input = props(false);
    input.variant = Some("not-declared".into());
    let mut sink = Transcript::default();
    assert!(matches!(
        ButtonSession::mount(
            &mut registry,
            id,
            SessionId(70),
            source(),
            input,
            "host-keyboard",
            &mut sink
        ),
        Err(HostError::UnsupportedSemantics)
    ));
}

#[test]
fn provider_failure_on_agent_path_cannot_leak_withheld_label_or_dispatch() {
    use mosaic_button_host::{
        ButtonProvider, ButtonState, LiveButton, ProviderCommand, ProviderError,
    };
    use std::collections::BTreeSet;
    struct LeakyProvider {
        id: BackendId,
    }
    struct LeakyLive {
        state: ButtonState,
    }
    impl ButtonProvider for LeakyProvider {
        fn id(&self) -> BackendId {
            self.id.clone()
        }
        fn operations(&self) -> BTreeSet<ButtonOp> {
            [
                ButtonOp::SetDisabled,
                ButtonOp::Focus,
                ButtonOp::ScrollIntoView,
                ButtonOp::Invoke,
            ]
            .into_iter()
            .collect()
        }
        fn has_native_visuals(&self) -> bool {
            false
        }
        fn mount(&mut self, state: ButtonState) -> Result<Box<dyn LiveButton>, ProviderError> {
            Ok(Box::new(LeakyLive { state }))
        }
    }
    impl LiveButton for LeakyLive {
        fn apply(&mut self, _: ProviderCommand) -> Result<(), ProviderError> {
            Err(ProviderError(self.state.label.clone()))
        }
        fn state(&self) -> &ButtonState {
            &self.state
        }
    }
    let mut registry = ProviderRegistry::new();
    let id = BackendId::new("failing-provider", 1);
    registry
        .register(Box::new(LeakyProvider { id: id.clone() }))
        .unwrap();
    let mut sink = Transcript::default();
    let log = sink.0.clone();
    let withheld_label = "Previous draft";
    let props = MountProps {
        label: withheld_label.into(),
        disabled: false,
        variant: Some("primary".into()),
        size: Some("md".into()),
    };
    let (mut session, mount) = ButtonSession::mount(
        &mut registry,
        id,
        SessionId(88),
        source(),
        props,
        "host",
        &mut sink,
    )
    .unwrap();
    let blind_but_authorized = Scope {
        actor: "blind-agent",
        driver: "mapped",
        role: "assistant",
        name: "Blind agent",
        invoke: true,
        focus: false,
        read: false,
    };
    {
        let mut agent = session.bind_agent(&blind_but_authorized);
        assert!(matches!(
            agent.view().unwrap().node.name,
            Some(ViewText::Withheld {
                provenance: Provenance::User
            })
        ));
        let error = agent.act(mount.target, ButtonOp::Invoke).unwrap_err();
        assert_eq!(error, HostError::AgentProviderFailure);
        assert!(!format!("{error:?}").contains(withheld_label));
    }
    drop(session);
    assert!(log.borrow().is_empty());
}

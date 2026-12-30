//! # Provider negotiation fails closed
use mosaic_button_host::*;
use std::{cell::RefCell, collections::BTreeSet, rc::Rc};
struct NoopProvider {
    id: BackendId,
    ops: BTreeSet<ButtonOp>,
}
struct NoopLive {
    state: ButtonState,
}
impl ButtonProvider for NoopProvider {
    fn id(&self) -> BackendId {
        self.id.clone()
    }
    fn operations(&self) -> BTreeSet<ButtonOp> {
        self.ops.clone()
    }
    fn has_native_visuals(&self) -> bool {
        false
    }
    fn mount(&mut self, state: ButtonState) -> Result<Box<dyn LiveButton>, ProviderError> {
        Ok(Box::new(NoopLive { state }))
    }
}
impl LiveButton for NoopLive {
    fn apply(&mut self, command: ProviderCommand) -> Result<(), ProviderError> {
        match command {
            ProviderCommand::SetDisabled(v) => self.state.disabled = v,
            ProviderCommand::Focus(v) => self.state.focused = v,
            ProviderCommand::ScrollIntoView => self.state.reachable = true,
            ProviderCommand::Invoke => {}
        }
        Ok(())
    }
    fn state(&self) -> &ButtonState {
        &self.state
    }
}
fn full_ops() -> BTreeSet<ButtonOp> {
    [
        ButtonOp::SetDisabled,
        ButtonOp::Focus,
        ButtonOp::ScrollIntoView,
        ButtonOp::Invoke,
    ]
    .into_iter()
    .collect()
}
#[test]
fn rejects_incompatible_duplicate_unknown_and_missing_capability() {
    let mut r = ProviderRegistry::new();
    assert_eq!(
        r.register(Box::new(NoopProvider {
            id: BackendId::new("v2", 2),
            ops: full_ops()
        })),
        Err(HostError::IncompatibleVersion {
            found: 2,
            expected: CONTRACT_VERSION
        })
    );
    r.register(Box::new(NoopProvider {
        id: BackendId::new("stable", 1),
        ops: full_ops(),
    }))
    .unwrap();
    assert_eq!(
        r.register(Box::new(NoopProvider {
            id: BackendId::new("stable", 1),
            ops: full_ops()
        })),
        Err(HostError::DuplicateProvider("stable".into()))
    );
    assert_eq!(
        r.register(Box::new(NoopProvider {
            id: BackendId::new("short", 1),
            ops: [ButtonOp::Invoke].into_iter().collect()
        })),
        Err(HostError::UnsupportedOperation)
    );

    const M: &str = include_str!("../../../mosaic/mosaic-pkg-toolkit/src/Button.mil");
    const L: &str = include_str!("../../../mosaic/mosaic-pkg-toolkit/src/Button.mll");
    struct Sink;
    impl DispatchSink for Sink {
        fn dispatch(&mut self, _: Dispatch) {}
    }
    let source = ButtonSource::compile(M, L, None).unwrap();
    let mut sink = Sink;
    assert!(matches!(
        ButtonSession::mount(
            &mut r,
            BackendId::new("missing", 1),
            SessionId(9),
            source,
            MountProps::new("Save"),
            "keyboard",
            &mut sink
        ),
        Err(HostError::UnknownProvider(_))
    ));
}

#[test]
fn second_injected_provider_id_executes_the_same_authored_source() {
    const M: &str = include_str!("../../../mosaic/mosaic-pkg-toolkit/src/Button.mil");
    const L: &str = include_str!("../../../mosaic/mosaic-pkg-toolkit/src/Button.mll");
    #[derive(Clone)]
    struct Sink(Rc<RefCell<Vec<Dispatch>>>);
    impl DispatchSink for Sink {
        fn dispatch(&mut self, d: Dispatch) {
            self.0.borrow_mut().push(d)
        }
    }
    let mut r = ProviderRegistry::new();
    let id = BackendId::new("other-provider", 1);
    r.register(Box::new(NoopProvider {
        id: id.clone(),
        ops: full_ops(),
    }))
    .unwrap();
    let source = ButtonSource::compile(M, L, None).unwrap();
    let mut sink = Sink(Rc::new(RefCell::new(vec![])));
    let log = sink.0.clone();
    let (mut session, report) = ButtonSession::mount(
        &mut r,
        id,
        SessionId(99),
        source,
        MountProps::new("Save"),
        "host",
        &mut sink,
    )
    .unwrap();
    session.activate_from_input(report.target).unwrap();
    assert_eq!(session.dispatch_count(), 1);
    drop(session);
    assert_eq!(log.borrow().len(), 1);
    assert_eq!(log.borrow()[0].emit, "onClick");
}

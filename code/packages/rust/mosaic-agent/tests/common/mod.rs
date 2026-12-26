//! Fakes for the surface's three collaborators. Faults are fields on the
//! fakes, so nothing is patched.

#![allow(dead_code)] // each test binary uses a different part

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

use mosaic_agent::*;
use mosaic_kit::{authored_name, Actor, EventName};
use mosaic_semantics::{ContainerRole, Limits, Node, NodeId, SemanticTree, States, TextClasses};

/// Who a dispatch said caused it: `None` for a person, else the grant.
pub type Who = Option<u32>;

/// A host over any tree a test builds.
pub struct Host {
    pub tree: SemanticTree,
    pub events: BTreeMap<NodeId, EventName>,
    pub sent: Vec<(NodeId, String, Who)>,
    pub focused: Vec<NodeId>,
    pub refuse: bool,
}

impl Host {
    pub fn new(tag: u32, limits: Limits) -> Host {
        let mut tree = SemanticTree::new(tag, limits);
        tree.insert(None, Node::container(ContainerRole::Group))
            .unwrap();
        Host {
            tree,
            events: BTreeMap::new(),
            sent: Vec::new(),
            focused: Vec::new(),
            refuse: false,
        }
    }

    pub fn root(&self) -> NodeId {
        self.tree.root().unwrap()
    }

    pub fn add(&mut self, parent: NodeId, node: Node) -> NodeId {
        self.tree.insert(Some(parent), node).unwrap()
    }

    pub fn group(&mut self, parent: NodeId) -> NodeId {
        self.tree
            .insert(Some(parent), Node::container(ContainerRole::Group))
            .unwrap()
    }

    /// A button under `parent` that dispatches `event`.
    pub fn button(&mut self, parent: NodeId, node: Node, event: &str) -> NodeId {
        let id = self.add(parent, node);
        self.events.insert(id, EventName::new(event).unwrap());
        id
    }

    pub fn set(&mut self, id: NodeId, change: impl FnOnce(&mut States)) {
        let mut states = self.tree.get(id).unwrap().states();
        change(&mut states);
        self.tree.set_states(id, states).unwrap();
    }
}

impl AgentHost for Host {
    fn tree(&self) -> &SemanticTree {
        &self.tree
    }

    fn binding(&self, id: NodeId) -> Option<EventName> {
        self.events.get(&id).cloned()
    }

    fn focus(&mut self, id: NodeId, actor: &Actor<AgentStamp>) -> Result<(), HostFault> {
        assert!(matches!(actor, Actor::Agent(_)));
        if self.refuse {
            return Err(HostFault);
        }
        self.focused.push(id);
        Ok(())
    }

    fn dispatch(
        &mut self,
        id: NodeId,
        event: &EventName,
        actor: &Actor<AgentStamp>,
    ) -> Result<(), HostFault> {
        if self.refuse {
            return Err(HostFault);
        }
        let who = match actor {
            Actor::Person | Actor::PersonAtAgentFocus => None,
            Actor::Agent(stamp) => Some(stamp.grant().0),
        };
        self.sent.push((id, event.as_str().to_owned(), who));
        Ok(())
    }
}

/// A clock the test moves by hand. Clones share it.
#[derive(Clone, Default)]
pub struct Clock {
    pub now: Rc<Cell<u64>>,
    pub broken: Rc<Cell<bool>>,
}

impl Clock {
    pub fn at(millis: u64) -> Clock {
        let clock = Clock::default();
        clock.now.set(millis);
        clock
    }
}

impl AgentClock for Clock {
    fn now_millis(&mut self) -> Result<u64, ClockFault> {
        if self.broken.get() {
            return Err(ClockFault);
        }
        Ok(self.now.get())
    }
}

/// An audit sink that can fail. Clones share the records.
#[derive(Clone, Default)]
pub struct Audit {
    pub records: Rc<RefCell<Vec<AuditRecord>>>,
    pub fail_write: Rc<Cell<bool>>,
    pub fail_finish: Rc<Cell<bool>>,
}

impl Audit {
    pub fn outcomes(&self) -> Vec<Recorded> {
        self.records.borrow().iter().map(|r| r.outcome).collect()
    }
}

impl AuditSink for Audit {
    fn write(&mut self, record: &AuditRecord) -> Result<(), AuditFault> {
        if self.fail_write.get() {
            return Err(AuditFault);
        }
        self.records.borrow_mut().push(*record);
        Ok(())
    }

    fn finish(&mut self, seq: u64, outcome: Recorded) -> Result<(), AuditFault> {
        if self.fail_finish.get() {
            return Err(AuditFault);
        }
        let mut records = self.records.borrow_mut();
        let record = records.iter_mut().rev().find(|r| r.seq == seq);
        record.ok_or(AuditFault)?.outcome = outcome;
        Ok(())
    }
}

pub type Surface = AgentSurface<Host, Clock, Audit>;

pub fn budget() -> Budget {
    Budget {
        acts: MAX_BUDGET,
        snapshots: MAX_BUDGET,
        window_millis: 1_000,
        max_snapshot_nodes: 10_000,
        max_snapshot_text_bytes: 1 << 20,
    }
}

/// Everything this surface can grant, on window 1.
pub fn full() -> GrantSpec {
    let mut spec = GrantSpec::read_only(GrantId(7), 1, u64::MAX, budget());
    spec.text = TextClasses::default().with_user().with_remote();
    spec.actions = vec![
        mosaic_semantics::ActionKind::Invoke,
        mosaic_semantics::ActionKind::Focus,
    ];
    spec.max_risk = mosaic_semantics::RiskClass::Irreversible;
    spec
}

pub fn grant(spec: GrantSpec) -> Grant {
    Grant::issue(spec).unwrap()
}

/// A screen with one button, "Save".
pub fn one_button() -> (Host, NodeId) {
    let mut host = Host::new(1, Limits::default());
    let root = host.root();
    let save = host.button(root, Node::button(authored_name!("Save")), "onSave");
    (host, save)
}

pub fn surface(host: Host) -> (Surface, Clock, Audit) {
    let (clock, audit) = (Clock::at(1), Audit::default());
    (
        AgentSurface::new(host, clock.clone(), audit.clone()),
        clock,
        audit,
    )
}

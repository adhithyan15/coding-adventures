//! # A caller injected Button host
//!
//! This crate is the neutral side of the provider boundary. It compiles the
//! existing three authored source forms, owns semantic and agent policy, and
//! calls only an explicitly registered provider. The in-memory provider is a
//! separate crate and is never imported here.

use mosaic_semantics::{
    ActionKind, Limits, NameSlot, Node, NodeId, Origin, RiskClass, Role, SemanticTree, States,
    TextClasses,
};
use moslayout_compiler::{LayoutDef, LayoutPropValue};
use mosmodel_compiler::{MosmodelComponent, SlotType};
use std::collections::{BTreeMap, BTreeSet};

pub const CONTRACT_VERSION: u16 = 1;

/// A backend identity selected by the caller. The version is the provider
/// contract version, not an OS or compiler version.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct BackendId {
    pub name: String,
    pub version: u16,
}
impl BackendId {
    pub fn new(name: impl Into<String>, version: u16) -> Self {
        Self {
            name: name.into(),
            version,
        }
    }
}

/// Supported operations a provider must implement for this Button contract.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ButtonOp {
    SetDisabled,
    Focus,
    ScrollIntoView,
    Invoke,
}

/// Live state sent to a provider at mount and after each accepted operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ButtonState {
    pub label: String,
    pub disabled: bool,
    pub focused: bool,
    pub reachable: bool,
    pub presentation: PresentationKind,
    pub variant: Option<String>,
    pub size: Option<String>,
}

/// State changes accepted by the host after authorization.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProviderCommand {
    SetDisabled(bool),
    Focus(bool),
    ScrollIntoView,
    Invoke,
}

/// A provider instance exposes its advertised contract and mounts live state.
pub trait ButtonProvider {
    fn id(&self) -> BackendId;
    fn operations(&self) -> BTreeSet<ButtonOp>;
    fn has_native_visuals(&self) -> bool;
    fn mount(&mut self, initial: ButtonState) -> Result<Box<dyn LiveButton>, ProviderError>;
}

/// A live object owned by the provider. Commands return acknowledgement only;
/// the authored emit name and dispatch transport remain host-owned.
pub trait LiveButton {
    fn apply(&mut self, command: ProviderCommand) -> Result<(), ProviderError>;
    fn state(&self) -> &ButtonState;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderError(pub String);

/// Caller-owned registry. Registration never constructs or loads code.
pub struct ProviderRegistry {
    providers: BTreeMap<BackendId, Box<dyn ButtonProvider>>,
}
impl Default for ProviderRegistry {
    fn default() -> Self {
        Self::new()
    }
}
impl ProviderRegistry {
    pub fn new() -> Self {
        Self {
            providers: BTreeMap::new(),
        }
    }
    pub fn register(&mut self, provider: Box<dyn ButtonProvider>) -> Result<(), HostError> {
        let id = provider.id();
        if id.version != CONTRACT_VERSION {
            return Err(HostError::IncompatibleVersion {
                found: id.version,
                expected: CONTRACT_VERSION,
            });
        }
        if self.providers.contains_key(&id) || self.providers.keys().any(|key| key.name == id.name)
        {
            return Err(HostError::DuplicateProvider(id.name));
        }
        let required = [
            ButtonOp::SetDisabled,
            ButtonOp::Focus,
            ButtonOp::ScrollIntoView,
            ButtonOp::Invoke,
        ];
        if required
            .iter()
            .any(|op| !provider.operations().contains(op))
        {
            return Err(HostError::UnsupportedOperation);
        }
        self.providers.insert(id, provider);
        Ok(())
    }
    fn provider_mut(&mut self, id: &BackendId) -> Result<&mut Box<dyn ButtonProvider>, HostError> {
        self.providers
            .get_mut(id)
            .ok_or_else(|| HostError::UnknownProvider(id.name.clone()))
    }
}

/// Compiled authored Button source. It is produced through the existing
/// `.mil`/`.mll`/optional `.msl` compilers, not a compiler backend case.
#[derive(Clone, Debug)]
pub struct ButtonSource {
    component: String,
    emit: String,
    variant_values: Vec<String>,
    size_values: Vec<String>,
    presentation: PresentationKind,
}
impl ButtonSource {
    pub fn compile(mil: &str, mll: &str, msl: Option<&str>) -> Result<Self, HostError> {
        let model_out = mosmodel_compiler::compile(mil)
            .map_err(|e| HostError::InvalidSource(format!("model: {e:?}")))?;
        let model = model_out.component;
        let layout_out = moslayout_compiler::compile(mll, Some(&model_out.descriptor_json))
            .map_err(|e| HostError::InvalidSource(format!("layout: {e:?}")))?;
        let layout = layout_out.def;
        validate_button_shape(&model, &layout)?;
        if let Some(style) = msl {
            let part_map = layout_out.part_map_json.clone();
            let axes = style_axes(&model);
            mosstyle_compiler::compile_with_slot_states(style, Some(&part_map), &axes)
                .map_err(|e| HostError::InvalidSource(format!("style: {e:?}")))?;
        }
        let variant_values = one_of(&model, "variant");
        let size_values = one_of(&model, "size");
        let emit = model.emits[0].name.clone();
        let component = model.component.clone();
        Ok(Self {
            component,
            emit,
            variant_values,
            size_values,
            presentation: if msl.is_some() {
                PresentationKind::Styled
            } else {
                PresentationKind::NativeDefault
            },
        })
    }
}

fn one_of(model: &MosmodelComponent, name: &str) -> Vec<String> {
    model
        .slots
        .iter()
        .find(|s| s.name == name)
        .and_then(|s| {
            if let SlotType::OneOf(v) = &s.r#type {
                Some(v.clone())
            } else {
                None
            }
        })
        .unwrap_or_default()
}
fn style_axes(model: &MosmodelComponent) -> Vec<mosstyle_compiler::SlotStateAxis> {
    model
        .slots
        .iter()
        .filter_map(|slot| match &slot.r#type {
            SlotType::OneOf(values) => Some(mosstyle_compiler::SlotStateAxis {
                slot: slot.name.clone(),
                values: values.clone(),
                kind: mosstyle_compiler::SlotStateAxisKind::Enum,
            }),
            SlotType::Bool => Some(mosstyle_compiler::SlotStateAxis {
                slot: slot.name.clone(),
                values: vec![],
                kind: mosstyle_compiler::SlotStateAxisKind::Bool,
            }),
            _ => None,
        })
        .collect()
}
fn validate_button_shape(model: &MosmodelComponent, layout: &LayoutDef) -> Result<(), HostError> {
    if model.component != layout.component_name
        || model.emits.len() != 1
        || !model.emits[0].params.is_empty()
    {
        return Err(HostError::UnsupportedSemantics);
    }
    for slot in &model.slots {
        let supported = match slot.name.as_str() {
            "label" => matches!(&slot.r#type, SlotType::Text),
            "disabled" => matches!(&slot.r#type, SlotType::Bool),
            "variant" | "size" => {
                matches!(&slot.r#type, SlotType::OneOf(values) if !values.is_empty())
            }
            _ => false,
        };
        if !supported {
            return Err(HostError::UnsupportedSemantics);
        }
    }
    let root = &layout.root;
    if !(root.tag == "HostButton") || !root.children.is_empty() {
        return Err(HostError::UnsupportedSemantics);
    }
    let mut seen = BTreeSet::new();
    let mut wired = false;
    for p in &root.props {
        if !seen.insert(p.name.as_str()) {
            return Err(HostError::UnsupportedSemantics);
        }
        match (p.name.as_str(), &p.value) {
            ("label", LayoutPropValue::SlotRef(s)) if s == "label" => {}
            ("disabled", LayoutPropValue::SlotRef(s)) if s == "disabled" => {}
            ("onClick", LayoutPropValue::EmitRef(name)) if name == &model.emits[0].name => {
                wired = true
            }
            _ => return Err(HostError::UnsupportedSemantics),
        }
    }
    if !seen.contains("label") || !seen.contains("disabled") || !wired {
        return Err(HostError::UnsupportedSemantics);
    }
    if !model
        .slots
        .iter()
        .any(|s| s.name == "label" && matches!(s.r#type, SlotType::Text))
        || !model
            .slots
            .iter()
            .any(|s| s.name == "disabled" && matches!(s.r#type, SlotType::Bool))
    {
        return Err(HostError::UnsupportedSemantics);
    }
    if model.emits[0].name.is_empty() {
        return Err(HostError::UnsupportedSemantics);
    }
    Ok(())
}

/// The authored source may request default or styled presentation. A provider
/// reports unavailable pixels instead of claiming native visuals.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresentationKind {
    NativeDefault,
    Styled,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MountProps {
    pub label: String,
    pub disabled: bool,
    pub variant: Option<String>,
    pub size: Option<String>,
}
impl MountProps {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            disabled: false,
            variant: None,
            size: None,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Degradation {
    VisualsUnavailable { requested: PresentationKind },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SessionId(pub u32);
/// Explicit activation id includes its owning host session as well as the
/// generation-tagged semantic node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ButtonTarget {
    session: SessionId,
    node: NodeId,
}
impl ButtonTarget {
    pub fn session(self) -> SessionId {
        self.session
    }
    pub fn node(self) -> NodeId {
        self.node
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MountReport {
    pub target: ButtonTarget,
    pub degradation: Vec<Degradation>,
}

/// Narrow host authorization port. Implementations are constructed by the
/// composition layer and remain outside the provider. Authorization is scoped
/// to the explicit target and semantic risk class.
pub trait AgentAuthority {
    fn actor(&self) -> &str;
    fn driver_actor(&self) -> &str;
    fn role(&self) -> &str;
    fn name(&self) -> &str;
    fn may_read_user_text(&self, target: ButtonTarget) -> bool;
    fn allows(&self, target: ButtonTarget, action: ButtonOp, risk: RiskClass) -> bool;
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DispatchActor {
    Input {
        host_actor: String,
    },
    Agent {
        driver_actor: String,
        role: String,
        name: String,
    },
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dispatch {
    pub actor: DispatchActor,
    pub target: ButtonTarget,
    pub emit: String,
}
pub trait DispatchSink {
    fn dispatch(&mut self, event: Dispatch);
}
/// Trusted, read-only host projection, independent of agent filtering.
#[derive(Clone, Debug, PartialEq, Eq)]
/// Read-only semantics and roster action capabilities. Listing an action here
/// is not an authorization grant; `AgentAuthority` and live state are checked
/// again on every operation.
pub struct AccessibilityView {
    pub target: ButtonTarget,
    pub role: Role,
    pub name: String,
    pub states: States,
    pub actions: Vec<(ActionKind, RiskClass)>,
    pub reachable: bool,
}
#[derive(Clone, Debug, PartialEq)]
pub struct AgentSnapshot {
    pub actor: String,
    pub driver_actor: String,
    pub role: String,
    pub name: String,
    pub node: mosaic_semantics::AgentNode,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HostError {
    IncompatibleVersion {
        found: u16,
        expected: u16,
    },
    UnknownProvider(String),
    DuplicateProvider(String),
    UnsupportedOperation,
    UnsupportedSemantics,
    InvalidSource(String),
    InvalidName,
    AgentDenied,
    PermissionDenied,
    StaleTarget,
    Disabled,
    ProviderFailure(String),
    /// Provider failure on an agent-controlled path. Detail may contain text
    /// hidden from the agent, so this variant intentionally carries no payload.
    AgentProviderFailure,
}

/// Host-neutral session mechanics with host-specific authority and event
/// delivery injected as two small ports.
pub struct ButtonSession<'h> {
    source: ButtonSource,
    provider_id: BackendId,
    live: Box<dyn LiveButton>,
    tree: SemanticTree,
    session: SessionId,
    node: NodeId,
    sink: &'h mut dyn DispatchSink,
    input_actor: String,
    dispatches: usize,
}
impl<'h> ButtonSession<'h> {
    pub fn mount(
        registry: &mut ProviderRegistry,
        provider_id: BackendId,
        session: SessionId,
        source: ButtonSource,
        props: MountProps,
        input_actor: impl Into<String>,
        sink: &'h mut dyn DispatchSink,
    ) -> Result<(Self, MountReport), HostError> {
        let name = NameSlot::declare("label")
            .name(&props.label, Origin::User)
            .map_err(|_| HostError::InvalidName)?;
        if props
            .variant
            .as_ref()
            .is_some_and(|v| !source.variant_values.contains(v))
            || props
                .size
                .as_ref()
                .is_some_and(|v| !source.size_values.contains(v))
        {
            return Err(HostError::UnsupportedSemantics);
        }
        if (props.variant.is_some() && source.variant_values.is_empty())
            || (props.size.is_some() && source.size_values.is_empty())
        {
            return Err(HostError::UnsupportedSemantics);
        }
        let mut tree = SemanticTree::new(session.0, Limits::default());
        let id = tree
            .insert(
                None,
                Node::button(name).with_states(States {
                    disabled: props.disabled,
                    ..States::default()
                }),
            )
            .map_err(|_| HostError::UnsupportedSemantics)?;
        let provider = registry.provider_mut(&provider_id)?;
        let live = provider
            .mount(ButtonState {
                label: props.label,
                disabled: props.disabled,
                focused: false,
                reachable: true,
                presentation: source.presentation,
                variant: props.variant.clone(),
                size: props.size.clone(),
            })
            .map_err(|e| HostError::ProviderFailure(e.0))?;
        let target = ButtonTarget { session, node: id };
        let degradation = if provider.has_native_visuals() {
            vec![]
        } else {
            vec![Degradation::VisualsUnavailable {
                requested: source.presentation,
            }]
        };
        let result = Self {
            source,
            provider_id,
            live,
            tree,
            session,
            node: id,
            sink,
            input_actor: input_actor.into(),
            dispatches: 0,
        };
        Ok((
            result,
            MountReport {
                target,
                degradation,
            },
        ))
    }
    pub fn activation_id(&self) -> ButtonTarget {
        ButtonTarget {
            session: self.session,
            node: self.node,
        }
    }
    pub fn dispatch_count(&self) -> usize {
        self.dispatches
    }
    pub fn accessibility_view(&self) -> Result<AccessibilityView, HostError> {
        let node = self
            .tree
            .get(self.node)
            .map_err(|_| HostError::StaleTarget)?;
        let name = self
            .tree
            .resolve_name(self.node)
            .map_err(|_| HostError::StaleTarget)?
            .ok_or(HostError::InvalidName)?
            .as_str()
            .to_owned();
        Ok(AccessibilityView {
            target: self.activation_id(),
            role: node.role(),
            name,
            states: node.states(),
            actions: node.actions().collect(),
            reachable: self.live.state().reachable,
        })
    }
    /// Bind the current session to a host-created authority object. The agent
    /// port holds that object and exposes no identity or grant replacement.
    pub fn bind_agent<'a>(&'a mut self, authority: &'a dyn AgentAuthority) -> AgentPort<'a, 'h> {
        AgentPort {
            session: self,
            authority,
        }
    }
    /// Host input path, bound to the actor selected during composition. It uses
    /// the same exact-target, live-node, enabled-state and provider checks.
    pub fn activate_from_input(&mut self, target: ButtonTarget) -> Result<(), HostError> {
        if target.session != self.session
            || target.node != self.node
            || self.tree.get(target.node).is_err()
        {
            return Err(HostError::StaleTarget);
        }
        let node = self
            .tree
            .get(self.node)
            .map_err(|_| HostError::StaleTarget)?;
        if node.states().disabled {
            return Err(HostError::Disabled);
        }
        if node.risk(ActionKind::Invoke).is_none() {
            return Err(HostError::UnsupportedOperation);
        }
        self.live
            .apply(ProviderCommand::Invoke)
            .map_err(|e| HostError::ProviderFailure(e.0))?;
        self.sink.dispatch(Dispatch {
            actor: DispatchActor::Input {
                host_actor: self.input_actor.clone(),
            },
            target,
            emit: self.source.emit.clone(),
        });
        self.dispatches += 1;
        Ok(())
    }
    pub fn set_disabled(&mut self, disabled: bool) -> Result<(), HostError> {
        self.live
            .apply(ProviderCommand::SetDisabled(disabled))
            .map_err(|e| HostError::ProviderFailure(e.0))?;
        let mut states = self
            .tree
            .get(self.node)
            .map_err(|_| HostError::StaleTarget)?
            .states();
        states.disabled = disabled;
        if disabled {
            states.focused = false;
        }
        self.tree
            .set_states(self.node, states)
            .map_err(|_| HostError::StaleTarget)
    }
    pub fn provider_id(&self) -> &BackendId {
        &self.provider_id
    }
}

/// Bound principal capability. Calls carry only activation id and operation.
pub struct AgentPort<'a, 'h> {
    session: &'a mut ButtonSession<'h>,
    authority: &'a dyn AgentAuthority,
}
impl AgentPort<'_, '_> {
    pub fn view(&self) -> Result<AgentSnapshot, HostError> {
        let target = self.session.activation_id();
        let classes = if self.authority.may_read_user_text(target) {
            TextClasses::default().with_user()
        } else {
            TextClasses::default()
        };
        let node = self
            .session
            .tree
            .agent_view(self.session.node, classes)
            .map_err(|_| HostError::StaleTarget)?;
        Ok(AgentSnapshot {
            actor: self.authority.actor().into(),
            driver_actor: self.authority.driver_actor().into(),
            role: self.authority.role().into(),
            name: self.authority.name().into(),
            node,
        })
    }
    pub fn act(&mut self, target: ButtonTarget, action: ButtonOp) -> Result<(), HostError> {
        if target.session != self.session.session
            || target.node != self.session.node
            || self.session.tree.get(target.node).is_err()
        {
            return Err(HostError::StaleTarget);
        }
        let states = self
            .session
            .tree
            .get(self.session.node)
            .map_err(|_| HostError::StaleTarget)?
            .states();
        if states.disabled {
            return Err(HostError::Disabled);
        }
        let node = self
            .session
            .tree
            .get(self.session.node)
            .map_err(|_| HostError::StaleTarget)?;
        let risk = node
            .risk(match action {
                ButtonOp::SetDisabled => return Err(HostError::PermissionDenied),
                ButtonOp::Focus => ActionKind::Focus,
                ButtonOp::ScrollIntoView => ActionKind::ScrollIntoView,
                ButtonOp::Invoke => ActionKind::Invoke,
            })
            .ok_or(HostError::UnsupportedOperation)?;
        if !self.authority.allows(target, action, risk) {
            return Err(HostError::PermissionDenied);
        }
        match action {
            ButtonOp::Focus => {
                self.session
                    .live
                    .apply(ProviderCommand::Focus(true))
                    .map_err(|_| HostError::AgentProviderFailure)?;
                let mut next = states;
                next.focused = true;
                self.session
                    .tree
                    .set_states(self.session.node, next)
                    .map_err(|_| HostError::StaleTarget)?;
            }
            ButtonOp::ScrollIntoView => {
                self.session
                    .live
                    .apply(ProviderCommand::ScrollIntoView)
                    .map_err(|_| HostError::AgentProviderFailure)?;
            }
            ButtonOp::Invoke => {
                self.session
                    .live
                    .apply(ProviderCommand::Invoke)
                    .map_err(|_| HostError::AgentProviderFailure)?;
                self.session.sink.dispatch(Dispatch {
                    actor: DispatchActor::Agent {
                        driver_actor: self.authority.driver_actor().into(),
                        role: self.authority.role().into(),
                        name: self.authority.name().into(),
                    },
                    target,
                    emit: self.session.source.emit.clone(),
                });
                self.session.dispatches += 1;
            }
            ButtonOp::SetDisabled => return Err(HostError::PermissionDenied),
        }
        Ok(())
    }
}

impl ButtonSource {
    pub fn component(&self) -> &str {
        &self.component
    }
    pub fn emit_name(&self) -> &str {
        &self.emit
    }
    pub fn variant_values(&self) -> &[String] {
        &self.variant_values
    }
    pub fn size_values(&self) -> &[String] {
        &self.size_values
    }
    pub fn presentation(&self) -> PresentationKind {
        self.presentation
    }
}

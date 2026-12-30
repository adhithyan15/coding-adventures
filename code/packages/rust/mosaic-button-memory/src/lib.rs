//! # In-memory Mosaic Button provider
//!
//! Callers construct this provider and register it through the neutral host.
//! A mounted object is live: accepted commands mutate its state and an invoke
//! returns only an acknowledgement. The host supplies the authored event name
//! to the sink after authorization; the provider cannot choose an event.
use mosaic_button_host::{
    BackendId, ButtonOp, ButtonProvider, ButtonState, LiveButton, ProviderCommand, ProviderError,
};
use std::collections::BTreeSet;

/// The in-memory implementation, constructed at the application boundary.
pub struct MemoryButtonProvider {
    id: BackendId,
}
impl MemoryButtonProvider {
    pub fn new(name: impl Into<String>, version: u16) -> Self {
        Self {
            id: BackendId::new(name, version),
        }
    }
}
impl ButtonProvider for MemoryButtonProvider {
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
    fn mount(&mut self, initial: ButtonState) -> Result<Box<dyn LiveButton>, ProviderError> {
        Ok(Box::new(MemoryButton {
            state: initial,
            invocations: 0,
        }))
    }
}

/// A live Button object held by the provider registry.
pub struct MemoryButton {
    state: ButtonState,
    invocations: usize,
}
impl LiveButton for MemoryButton {
    fn apply(&mut self, command: ProviderCommand) -> Result<(), ProviderError> {
        match command {
            ProviderCommand::SetDisabled(disabled) => {
                self.state.disabled = disabled;
                if disabled {
                    self.state.focused = false;
                }
                Ok(())
            }
            ProviderCommand::Focus(focused) => {
                if self.state.disabled {
                    return Err(ProviderError("disabled Button cannot focus".into()));
                }
                self.state.focused = focused;
                Ok(())
            }
            ProviderCommand::ScrollIntoView => {
                self.state.reachable = true;
                Ok(())
            }
            ProviderCommand::Invoke => {
                if self.state.disabled {
                    return Err(ProviderError("disabled Button cannot invoke".into()));
                }
                self.invocations += 1;
                Ok(())
            }
        }
    }
    fn state(&self) -> &ButtonState {
        &self.state
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mosaic_button_host::PresentationKind;

    fn initial() -> ButtonState {
        ButtonState {
            label: "Save".into(),
            disabled: false,
            focused: false,
            reachable: false,
            presentation: PresentationKind::NativeDefault,
            variant: None,
            size: None,
        }
    }

    #[test]
    fn live_object_applies_focus_visibility_disabled_and_reenable_in_order() {
        let mut button = MemoryButton {
            state: initial(),
            invocations: 0,
        };
        button.apply(ProviderCommand::Focus(true)).unwrap();
        button.apply(ProviderCommand::ScrollIntoView).unwrap();
        assert!(button.state.focused && button.state.reachable);
        button.apply(ProviderCommand::SetDisabled(true)).unwrap();
        assert!(button.state.disabled && !button.state.focused);
        let before = button.state.clone();
        assert!(button.apply(ProviderCommand::Invoke).is_err());
        assert_eq!(button.invocations, 0);
        assert_eq!(button.state, before);
        button.apply(ProviderCommand::SetDisabled(false)).unwrap();
        button.apply(ProviderCommand::Focus(true)).unwrap();
        button.apply(ProviderCommand::Invoke).unwrap();
        assert_eq!(button.invocations, 1);
        assert!(!button.state.disabled && button.state.focused);
    }

    #[test]
    fn caller_constructed_provider_advertises_the_complete_contract_without_visuals() {
        let mut provider = MemoryButtonProvider::new("second-id", 1);
        assert_eq!(provider.id(), BackendId::new("second-id", 1));
        assert!(!provider.has_native_visuals());
        assert_eq!(provider.operations().len(), 4);
        let live = provider.mount(initial()).unwrap();
        assert_eq!(live.state().label, "Save");
        assert_eq!(live.state().presentation, PresentationKind::NativeDefault);
    }
}

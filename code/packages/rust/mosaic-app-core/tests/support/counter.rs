//! The smallest real app core: a counter with two events.
//!
//! `onAdd` carries `{"value": "<digits>"}`, the shape a text field sends;
//! `onReset` carries nothing.

use mosaic_app_core::{AppCore, Event, SeamError, Slots};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Counter {
    pub count: i64,
}

impl Counter {
    fn slots(&self) -> Result<Slots, SeamError> {
        let mut slots = Slots::new();
        slots.set("count", self.count)?;
        Ok(slots)
    }
}

impl AppCore for Counter {
    fn start(&mut self) -> Result<Slots, SeamError> {
        self.slots()
    }

    fn dispatch(&mut self, event: &Event) -> Result<Slots, SeamError> {
        match event.name() {
            "onAdd" => {
                let amount: i64 = event
                    .text_field("value", 8)?
                    .parse()
                    .map_err(|_| SeamError::Rejected("amount is not a whole number"))?;
                self.count = self.count.saturating_add(amount);
            }
            "onReset" => {
                event.expect_no_payload()?;
                self.count = 0;
            }
            _ => return Err(SeamError::UnknownEvent),
        }
        self.slots()
    }
}

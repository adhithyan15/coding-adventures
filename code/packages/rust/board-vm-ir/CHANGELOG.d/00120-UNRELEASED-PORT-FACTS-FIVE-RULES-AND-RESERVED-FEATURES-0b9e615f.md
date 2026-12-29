## Unreleased — port facts, five rules and reserved features

- `FeatureSet::first_broken_rule` takes `PortFacts` in place of a `bool`, and
  adds BVM27's two rules: boot autorun with stored programs needs
  `background_runs`, and `watchdog` needs a timer the image does not own.
- `FeatureSet::RESERVED` (`pin_interrupts`, `held_resources`,
  `link_loss_release`) and `FeatureRule::ReservedFeature`, so the device's
  build assertion can catch a hand-built set. BVM22's P11 row says so.

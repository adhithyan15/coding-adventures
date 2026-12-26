- Fields of an owned `dom_core::Element` are now moved out with
  `std::mem::take`, because `Element` implements `Drop` for iterative teardown
  of deep trees (BR04, #22451). No behaviour change.

- The web interaction test types with `input` events on both web backends. The
  Web Component's text fields used to dispatch `onChange` on `change` (blur);
  they now dispatch per keystroke, as HTML's always did, and keep focus.

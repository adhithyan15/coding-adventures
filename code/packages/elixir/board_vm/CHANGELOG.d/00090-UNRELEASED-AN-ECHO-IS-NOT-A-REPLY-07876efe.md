## Unreleased: an echo is not a reply

### Security

- A test pins that a looped-back line is refused: an echoed request is
  `:response_not_marked`. `Transport.Fake` has an `:echo` fault for it.

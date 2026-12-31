## FACTOR THE EXPLICIT-STATE GRU FORWARD STEP

### Added

- Compute just the next hidden state from caller-supplied samples, prior
  state and all three gates using the same forward calculation as the
  one-step GRU adjoint graph.

# Changelog

All notable changes to this package will be documented in this file.

## 2026-12-25 (Security: jsdom no longer runs markup scripts in tests)

- vitest defaults jsdom to `runScripts: "dangerously"`, which runs `on*`
  handlers and created `<script>` elements found in the test page. jsdom is not
  a sandbox. The vitest config now sets `"outside-only"`. Test-only; no
  dependency or lockfile change.

## Unreleased

### Security

- **Security:** the lockfile resolves `vite` 8.3.8 (was 8.3.4), clearing
  GHSA-p4f5-76q4-ffq7 (critical: remote code execution through a dev server
  exposed to the network). `rolldown` moves 1.2.14 to 1.2.18 with it.
  Development dependency only; `package.json` is unchanged.
- `jsdom` `^31.1.0` (was `^25.0.0`) so the test tree resolves
  `parse5` 8.1.1 or later, clearing GHSA-wp8c-jm64-5g84 (high: denial of
  service). Test dependency only. jsdom 31 needs Node `^22.22.2`,
  `^24.15.0` or `>=26`; CI uses 22.23.5.

### Fixed

- The hidden-layer example buttons and message-passing node buttons now put a
  space between their inline parts, so their accessible names read
  "XNOR Gate Logic" rather than "XNOR GateLogic" without relying on CSS.
  jsdom 31 computes `display: inline` for these elements, which exposed it.

### Added

- Add the NN30 backward/optimizer lowering workbench with production forward
  saved values, executable reverse and SGD streams, matrix gradient reduction,
  persistent-buffer carry, provenance, one/two-row parity, and finite-difference
  audits of current batch contributions.
- Add the NN29 forward-lowering workbench with graph topology, exact NeuralIR
  instructions, MatrixIR fusion provenance, scalar reads and writes, batch
  columns, and three-path execution parity.
- Add the NN28 gradient-buffer workbench with selectable backward, optimizer,
  and zeroing events, persistent buffer state, micro-batch mean scaling,
  stale-gradient failure, and per-event central finite differences.
- Add the NN27 dynamic-autograd workbench with executed graph topology,
  branch-dependent nodes, immutable saved snapshots, selectable reverse steps,
  mutation isolation, and central finite differences.

- Add the NN05 spatial workbench with editable 1D valid cross-correlation and
  complete multiply-accumulate traces.
- Extend the spatial workbench with NN06 shared-kernel gradient accumulation,
  finite-difference verification, and an apply-one-step interaction.
- Add the NN07 tiny-image CNN workbench with channel-specific correlation,
  spatial normalization, ReLU, max pooling, and synchronized path selection.
- Add the NN08 residual-path and receptive-field workbench with an identity
  toggle, exact dependency expansion, and boundary-field exploration.
- Add the NN09 three-step recurrent-state unroller with shared parameters,
  selectable cell arithmetic, and a no-memory ablation.
- Extend the recurrent workbench with the NN10 BPTT microscope, including
  selectable reverse steps, shared-gradient accumulation, finite-difference
  verification, and one update preview.
- Extend the recurrent workbench with the NN11 aligned GRU/LSTM gate comparator
  and zero/canonical/one interventions for every gate family.
- Add the NN12 query-key score microscope with aligned token projections, all
  nine selectable dot products, square-root scaling, and an explicit boundary
  before softmax and value mixing.
- Extend the attention workbench with the NN13 causal-softmax mixer, including
  stable row normalization, future-key masking, and weighted value traces.
- Extend the attention workbench with the NN14 two-head comparator and the full
  concatenate, output-project, residual-add, and layer-normalize path.
- Extend the attention workbench with the NN15 two-position decoder training
  trace, including causal next-token shift, cross-entropy gradients, shared-head
  SGD, and a before/after loss comparison.
- Add the NN16 representation workbench with a `2 -> 1 -> 2` autoencoder,
  selectable decoder branches, bottleneck-gradient accumulation, seven central
  finite differences, and one full-model SGD update.
- Extend the representation workbench with the NN17 scalar variational
  autoencoder, saved-noise reparameterization, interactive beta/KL tradeoff,
  six central finite differences, and one complete stochastic-path update.

### Changed

- Routed linear and hidden-layer visualizer predictions through the shared
  neural-network graph and neural-graph-vm matrix plan path.
- Added Paint VM SVG neural graph panels that show weights, bias edges,
  activations, and gradient updates while training runs advance.
- Expanded the neural graph panels into a full learning-flow trace covering
  forward prediction, error/loss calculation, gradients, and parameter updates.
- Corrected the learning-flow arrows so forward edges point into each node and
  loss feedback folds into a lower update loop instead of crossing the graph.
- Fixed hidden-layer example switching so each selected example resets the
  model state before the neural graph VM sees the new input shape.
- Added a hidden-layer depth slider for the neural examples so the same
  dataset can be retrained with deeper feed-forward networks.

## [0.1.0] - 2026-03-25

### Added

- Initial scaffold generated by web-app-scaffold-generator
- Celsius-to-Fahrenheit linear regression visualizer with adjustable learning rate,
  starting parameters, loss function, step controls, SVG fit chart, and loss history.

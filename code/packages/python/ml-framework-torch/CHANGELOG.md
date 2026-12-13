# Changelog

All notable changes to this project will be documented in this file.

## [Unreleased]

- **Bootstrap header admission** — Admit only the canonical dependency-step name and pinned plain run command, ignoring comments/blanks. Reject quoted/encoded conditions, aliases/merges, duplicate and unexpected header fields through the independent registered observer.

- **Composable model guards** — Dispatch failure controls by the four required named payloads, permit independent additional model steps, and enforce exact normalization commands/helper environment. Reject masked dependency bootstrap commands; retain compatibility and suppression RED evidence.

- **Normalization guard dependency** — Pin the required metadata guard's CI-only PyYAML dependency and qualify its actual catalogue entry in an isolated declared-dependency environment.

- **Normalization model CI** — Run the bounded normalization model, CLI admission tests and direct helper tests after the existing embedding check in the selected pinned-Node job. Register the CI wiring/failure-propagation guard in required metadata checks, with an independently registered guard that detects missing registration. These checks do not establish Python source equivalence or universal CWE absence.

- **Normalization numeric boundary** — Reject epsilon conversion overflow and positive rational underflow-to-zero with bounded `ValueError`; store finite binary64 options, validate original momentum bounds before rounding, and retain representable Fraction support.

- **Normalization runner admission** — Pin ten example and two claim identities/kinds, fixed sampling options and named arithmetic mutant failures. Keep host access in the CLI adapter, add actual-CLI weakening regressions, and reconcile the merged embedding host boundary without replacing its stronger model. CI adoption remains tracked separately in #21302.

- **Warrant model (NN54)** — Add bounded one-coordinate lookup and scatter-add models, ground cases, seeded PROPERTY claims, and an explicit local TypeScript evaluator validator with last-write-wins and wrong-row controls. This is abstract integer evidence; it does not bind Python source or run from BUILD/CI.
- **nn.Embedding** — Connect lookup outputs to the learnable weight table with dense scatter-add gradients. Repeated rows sum contributions; invalid fractional/non-finite indices and invalid dimensions are rejected.
- **nn.BatchNorm1d and nn.LayerNorm** — Attach normalization outputs to autograd, with input/weight/bias gradients, BatchNorm training reductions and fixed-stat evaluation gradients, positive option checks, and non-empty batch validation. LayerNorm applies the affine weight before its feature-axis input-gradient reductions.
- **Normalization qualification** — Add evaluation finite differences, running-buffer graph/parameter checks, LayerNorm train/eval gradient parity, singleton reductions, and five in-memory Python source negative controls. Add a portable normalization-only model runner with two named model negative controls and explicit assurance limits; retain embedding in its separate hosted validator.
- **Normalization Warrant model** — Add exact-integer rationalized examples for the bounded two-feature LayerNorm gradient, BatchNorm training/evaluation relations, and faulty reduction controls. The model is not bound to Python source or binary64 execution.
- Port test suite from `pytest` / `pytest-cov` to zero-dependency `coding_adventures_test_bootstrap` TAP v14 runner (`tests/run_tests.py`).

## [0.1.0] - 2026-03-20

### Added

- **nn.Module** — Base class for all neural network layers with automatic parameter registration via `__setattr__`, train/eval mode switching, state dict serialization, and recursive parameter iteration.
- **nn.Linear** — Fully connected layer (`y = x @ W.T + b`) with Xavier initialization and autograd-tracked bias broadcasting via matmul.
- **nn.Sequential** — Container that chains layers in order.
- **nn.ReLU, nn.GELU, nn.Sigmoid, nn.Tanh** — Activation layers wrapping ml-framework-core Functions.
- **nn.Softmax, nn.LogSoftmax** — Probability distribution layers with numerical stability via log-sum-exp trick.
- **nn.Dropout** — Regularization with inverted dropout scaling.
- **nn.BatchNorm1d** — Batch normalization with running statistics.
- **nn.LayerNorm** — Layer normalization (per-sample, no running stats).
- **nn.Embedding** — Token embedding lookup table.
- **nn.Flatten** — Reshape multi-dimensional input to 2-D.
- **nn.MSELoss, nn.L1Loss** — Regression losses.
- **nn.CrossEntropyLoss** — Multi-class classification loss (LogSoftmax + NLL).
- **nn.BCELoss, nn.BCEWithLogitsLoss** — Binary classification losses.
- **nn.NLLLoss** — Negative log-likelihood loss.
- **nn.functional** — Stateless functional API (F.relu, F.linear, F.cross_entropy, etc.).
- **optim.SGD** — Stochastic Gradient Descent with momentum and weight decay.
- **optim.Adam** — Adaptive Moment Estimation with bias correction.
- **optim.AdamW** — Adam with decoupled weight decay.
- **optim.RMSprop** — Root Mean Square Propagation with optional momentum.
- **utils.data.Dataset** — Abstract dataset base class.
- **utils.data.TensorDataset** — Dataset wrapping pre-loaded tensors.
- **utils.data.DataLoader** — Batch iterator with shuffle and drop_last support.
- **Top-level API** — `torch.tensor()`, `torch.zeros()`, `torch.ones()`, `torch.randn()`, `torch.eye()`, `torch.arange()`, `torch.full()`.
- **192 tests** covering all modules with 97% code coverage.

- Repair NN62 hosted metadata by keeping its bounded model observer on the approved standard-library profile and restoring the jsonschema-only CI bootstrap. Preserve supported quoted scalar/key forms, semantic compiler/cwd/command checks and closed duplicate/alias/merge/flow refusals; central pins and trusted tool policies remain unchanged.

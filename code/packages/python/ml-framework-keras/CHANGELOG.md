# Changelog

All notable changes to `ml-framework-keras` will be documented in this file.

## [Unreleased]

- Align the exact shared model-job bootstrap with merged Python 3.13.17; reject
  the former 3.12.16 bootstrap through named-profile regression controls.

- Compose the two exact NN58 model compiler environments with the reviewed
  shared TF/Norm/NN59 pipeline; reject wrong commands, paths, extra environment
  entries and suppression without admitting generic environment authority.

- Admit the exact normalization Node helper's single current-job compiler environment shape; reject generic/encoded environments and retain independent model-preflight composition controls.

- Restrict shared-job action declarations to the known plain named checkout/Node/Python profiles; reject encoded/flow/alias/merge overrides while allowing additional plain Node model steps.

- Pin the named Python CI bootstrap profile, uniqueness and ordering before the independent guard; reject skipped/suppressed/overridden setups through both live checker routes.

- Adopt the bounded Keras model and full CLI/helper admission suite in the existing required Node job, preserving one compiler build, Torch validation and fail-closed metadata portfolio/roll-up binding.

- Reject arbitrarily large signed embedding IDs with a bounded `IndexError` without decimal conversion; retain the integer digit guard and add public regressions plus formatter/message negative controls.
- Add a reproducible development-only embedding Warrant runner with an explicit compiler path, exact seven-result identity/kind admission and deterministic seed20261213/128-sample policy.
- Route independent BigInt row contributions and require four named semantic failures from a real zero-operation host control; reject malformed/weakened transcripts without printing a report.
- Add actual CLI/evaluator admission regressions, direct finite identity/kind controls and scoped helper coverage; document manual development-tool capability gaps.

- Fix `Embedding` so public `Sequential.fit()` training propagates gradients to the embedding table, including repeated-index scatter-add and empty-input handling.
- Validate embedding dimensions and index values while preserving arbitrary input rank and appending `output_dim` to the output shape.
- Port test suite from `pytest` / `pytest-cov` to zero-dependency `coding_adventures_test_bootstrap` TAP v14 runner (`tests/run_tests.py`).
- Pin the classification integration test's initial weights so it verifies learning without random ReLU shutdowns.

## [0.1.0] - 2026-03-20

### Added
- **Layers**: Dense, Dropout, BatchNormalization, LayerNormalization, Flatten, Embedding, Input, ReLU, Softmax with lazy weight initialization (Keras-style `build()` on first call)
- **Models**: Sequential API and Functional API (Model) with shared compile/fit/evaluate/predict/summary interface
- **Training loop**: `model.fit()` with mini-batch SGD, epoch-level metrics, validation data/split support, and verbose output
- **Optimizers**: SGD (with momentum), Adam, RMSprop, AdamW (decoupled weight decay) with Keras-style `apply_gradients()` API
- **Losses**: MeanSquaredError, MeanAbsoluteError, BinaryCrossentropy, CategoricalCrossentropy, SparseCategoricalCrossentropy with `from_logits` support
- **Metrics**: Accuracy, BinaryAccuracy, CategoricalAccuracy, MeanSquaredError, MeanAbsoluteError with stateful update/result/reset protocol
- **Callbacks**: History, EarlyStopping (with restore_best_weights), ModelCheckpoint, LearningRateScheduler
- **Activations**: relu, sigmoid, tanh, softmax, gelu, linear with string-based lookup via `get_activation()`
- **Backend**: `get_backend()` / `set_backend()` for multi-backend API compatibility
- **String registries**: All optimizers, losses, and metrics can be specified as strings (e.g., `"adam"`, `"mse"`, `"accuracy"`)
- **Literate programming**: All source files include extensive inline documentation explaining ML concepts for newcomers
- 240 tests with 98% code coverage

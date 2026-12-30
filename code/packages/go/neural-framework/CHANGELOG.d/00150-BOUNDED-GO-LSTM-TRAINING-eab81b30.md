### Bounded Go LSTM training

- Train scalar-input vector-state LSTMs through full terminal-hidden BPTT.
- Expose independent raw-cell and hidden traces through immutable Go models and SGD results.
- Validate the two backward paths with a closed-gate retention witness and all-parameter F64 differences.
- Demonstrate history-dependent fitting and holdout prefix ablation in the Go suite.

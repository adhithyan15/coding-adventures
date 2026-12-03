The real-strace dying-thread test recognizes a column-aligned bare `openat`
unknown-result refusal only when the same PID generation later exits. Spawn
checks accept validated aligned full or resumed results; the production readers
still refuse the incomplete trace.

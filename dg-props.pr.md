## Summary

directed-graph implements its Warrant contract: every example and claim passes. It adds property, fuzz and SAT-backed tests, a machine-checked CWE matrix (35 classes), and fixes for every finding from a red-team pass and four review rounds (all-or-nothing mutation under JIT stack exhaustion, bounded render escaping, read-once caller input). It adds the directed-graph-test-kit shattering shim, which varies all unpromised behaviour, and runs cli-builder's flag-graph tests under it. markov-chain, state-machine and cli-builder stop building graphs they never read.

Tests: directed-graph-test-cli 536/536, state-machine-test-cli 321/321, cli-builder-test-cli 708/708, test kit 66/66; every file at 95% or above.


🤖 Generated with [Claude Code](https://claude.com/claude-code)

https://claude.ai/code/session_01AFQKxb1oUEULoQcWY6Ee4b

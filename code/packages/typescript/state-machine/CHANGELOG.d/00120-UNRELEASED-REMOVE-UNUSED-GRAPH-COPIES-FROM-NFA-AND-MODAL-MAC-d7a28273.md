## Unreleased — Remove unused graph copies from NFA and modal machines

Use the existing transition tables for nondeterministic and modal machines.
Remove redundant labeled graph construction and leave DFA reachability
on the graph representation it uses.

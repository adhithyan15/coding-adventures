### Close the low findings of the security review

- `##[` in a TAP message is escaped, as in ids. New `reportLine` keeps a diagnostic (a panic stack) on one prefixed line; the CLI uses it.
- A counterexample that cannot be serialised is reported as `unserializable`; the serialiser's error text is dropped.
- The self-corpus run exits 2 for any sabotage mode but `always-pass`.
- The host scan allows only listed imports and also bans `fetch`, `Date.now`, `Math.random`, `eval`, `Function(`, `import(` and `require`.

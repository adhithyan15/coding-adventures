### Fixed — name-mismatch refusals are bounded and escaped (#23592)

A `ComponentNameMismatch` refusal now echoes each name so that it cannot flood or
forge a log, and so that two different names never read alike: non-ASCII,
control and quote characters are escaped, a name is cut after 80 characters with
`…(+N chars)`, and two equal cuts also say where the names differ
(`moslayout_compiler::echo_mismatched_names`). Before, a 100,000-character name
made a 100,000-character diagnostic and control characters passed through
(#23592).

The name check also runs first now, before expression strings are escaped.


# Books action identities (#12754)

Pin every external `uses` in the Books workflow to a full reviewed commit SHA,
including first-party build/setup/cache/artifact actions. Preserve the currently
selected major versions, runtime requirements, action inputs, permissions and
credential separation. Resolve each existing tag through GitHub's ref API;
peel annotated tags to their commit, rather than pinning the tag object's SHA.
Retain a version comment and offline provenance for each reviewed action path.

Add a zero-dependency offline guard with the reviewed action-path/SHA inventory
and expected occurrences. It must check actual workflow `uses` entries, reject
mutable tags, abbreviated/changed SHAs, unknown local/Docker/reusable actions,
and fail on missing or empty inventories. An extra unreviewed action must not
be hidden by a broad owner allowlist. Comments and shell block-scalar content
are not action invocations.

The guard is deliberately bounded to this workflow's conventional block YAML
form. Reject aliases, merge/complex/quoted keys, flow-form action entries,
multiline/dynamic action references and other unsupported action syntax rather
than pretending a regex has parsed all YAML. A guard failure is a request to
review the workflow/pin contract, not a reason to bypass it.

Test the live workflow and mutation fixtures: tags, short/full mismatched SHA,
unknown or extra action, removed action/all actions, quoted/flow/multiline uses,
aliases, comments and shell text. Wire the guard into the existing early Books
checks and path filters. No live GitHub lookup is required by CI or unit tests;
online ref/runtime verification belongs to deliberate pin updates. Keep all
publishing writes gated on the existing trusted main/source/artifact checks.

Scalar bodies are indented relative to their actual mapping key, including a
key written after a sequence dash (`- name: |`). A subsequent sibling `uses`
at that key's column must be checked. Cover multiline step names as well as
shell bodies, ordinary and folded/chomped/explicit-indent scalar headers,
extra spaces after a dash, and indentless sequences. Preserve literal `uses:`
text inside the scalar while counting its real sibling action. Reject malformed
scalar headers rather than guessing where their bodies end.

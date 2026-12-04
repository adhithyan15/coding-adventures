### Pinned: Books action identities (#12754)

All 15 external action invocations now use nine exact recorded identities.
First-party checkout/setup/cache/artifact tags were resolved through GitHub's
ref API; cache subactions and publisher annotated tags were checked against
their actual commit and action metadata. Every selected action retains its
existing Node 24 runtime. The two publisher SHAs and all action inputs/token
permissions remain unchanged.

An offline zero-dependency guard checks exact paths, full SHAs, version comments
and occurrence counts. It ignores comments/shell block data and rejects unknown
actions, mutable/short/changed references and unsupported YAML action forms.
The existing early Books checks invoke the guard and its mutation tests; no
GitHub lookup or new CI job is needed. The checked provenance is retained in
`code/scripts/config/books-action-pins.json` for deliberate future updates.

Validation: 11 live-workflow/mutation/CLI tests, 90% statement/branch coverage
combined, Ruff, and an independent local YAML parse comparing all job/token
permissions and action inputs/environments before and after the pin update.

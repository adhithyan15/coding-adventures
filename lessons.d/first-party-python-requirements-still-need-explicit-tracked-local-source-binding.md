---
category: BUILD files & dependency management
---

# First-party Python requirements still need explicit tracked local source bindings

NN59 declared three existing repository distribution names but omitted explicit
`tool.uv.sources` paths. The pin generator excluded first-party names while
the runtime inventory, correctly requiring a tracked local binding, refused
the new graph-VM edge. A matching provider name elsewhere in the repository
was insufficient; adding the name to the allowlist would hide the actual
checkout relationship.

Keep bare publishable dependency names and bind their exact tracked projects
through uv local sources. Check provider names and paths independently, then
run the actual runtime policy with its complete tracked manifest collector.
Retain missing-binding, wrong-target and outside-source controls; do not grow
allowlists or globally exempt a prefix. The first local probe omitted the
policy CLI's required `check` subcommand and returned usage exit2; that is a
setup diagnostic, distinct from the corrected production refusal exit1.
Existing pin/tool failures from an older dependency foundation remain separate
until that foundation is composed and qualified.

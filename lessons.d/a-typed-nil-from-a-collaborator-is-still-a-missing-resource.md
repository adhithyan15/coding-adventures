---
category: Security boundaries
---

# A typed nil from a collaborator is still a missing resource

A collaborator can return an interface containing a nil pointer with no error.
The interface itself compares nonnil, so checking only `value == nil` before a
method call can panic. This applies to returned handles and metadata such as
`fs.FileInfo`.

At each injected interface boundary, reject both a nil interface and a typed
nil before calling methods. Keep the refusal's cleanup and receipt behavior
explicit, and test the typed-nil case separately from a plain nil.

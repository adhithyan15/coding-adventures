---
category: Workspace & package metadata
---

# Go type aliases retain external type identity for unkeyed literal checks

Extracting Kiln's value types into a standalone module preserved ordinary
assignability through Go type aliases. It also made old positional literals
external-type literals for `go vet`, even inside the compatibility package.
The first focused vet check therefore rejected six `EntryDigest` literals
and one `NamedFile` literal that had been valid for locally defined types.

Use named fields at those consumer sites, retaining the same values and
assertions. Do not replace aliases with new wrapper types or disable vet to
silence the warning. Check both the standalone library and its old consumers:
the public library's white-box tests alone do not exercise this boundary.

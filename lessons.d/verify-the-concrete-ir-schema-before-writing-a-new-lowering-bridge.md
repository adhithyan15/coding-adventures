---
category: Compiler / VM / language pipeline
---

# Verify the concrete IR schema before writing a new lowering bridge

The first Pomsky choice lowering build failed because the new bridge and its
separate IR test used a guessed `NodeKind::Alt` name. The actual public schema
uses `NodeKind::Choice`. Read the concrete IR definition before naming new
variants, and compile the bridge early after its red API tests. A familiar
conceptual name is not an API contract. Correcting the representation name
does not change independently authored source/model expectations or fixtures.


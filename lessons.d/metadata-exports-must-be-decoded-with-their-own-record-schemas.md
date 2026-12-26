---
category: Testing & coverage
---

# Metadata exports must be decoded with their own record schemas

A local evidence summary projected every exported package record through a
`name` field. Plan and graph records use `name`, but step records use `package`,
so the summary failed with `KeyError` after the actual exports had succeeded.
The three files and their successful command logs remained intact.

Read each observed schema and its record fields before joining the inventories.
Record the plan catalog, graph catalog, affected selection, and step catalog
separately. Their cardinalities can legitimately differ; measure their exact
identity differences rather than equating counts or claiming all records carry
graph-only repository inputs. A failed summary is not a failed export, and a
successful export is not proof that the downstream summary ran successfully.

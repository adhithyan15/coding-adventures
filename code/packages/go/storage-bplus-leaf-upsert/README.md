# B+ tree leaf upsert

`Upsert` fully decodes one leaf, replaces an exact key or inserts it at its unsigned byte-order position, then re-encodes at the original width. `PlanUpsert` shares that ordered edit, returns one page when the edit fits, and uses the admitted deterministic split planner only after a page-full refusal. The existing next-leaf link and key order are preserved.

Accepted output is detached from the original page, key, and value inputs. Any decode or capacity refusal returns nil output from `Upsert`; `PlanUpsert` returns a zero plan on refusal. Its right-page argument is ignored when one output page suffices.

Run `sh BUILD` from this directory.

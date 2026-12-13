### VER35bi bounded resolver module data

- Add a pure bounded same-snapshot module receiver with complete local-module coverage and explicit missing-table flags.
- Independently check target namespaces, restricted visibility, reexport references and both sides of ambiguities; preserve unknowns and refuse duplicate encodings or global resource overflows.
- Add frozen unqualified counts, separate inherited use unknowns, no-host controls, docs and CI registration. Native production, hygiene, complete source/effects/origin and qualification remain separate.

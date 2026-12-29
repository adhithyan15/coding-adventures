## 0.33.0 - 2026-07-30 - ALGOL captured-array globals

Module globals now preserve their concrete JVM field descriptor. Existing
scalar globals remain `J`; array globals are emitted as `[J`, `[D`, or
`[Ljava/lang/String;` and use reference `getstatic`/`putstatic` paths. This
allows a procedure to retain an enclosing ALGOL array across its fresh frame.


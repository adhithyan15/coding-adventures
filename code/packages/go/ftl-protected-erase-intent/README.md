# ftl-protected-erase-intent (Go)

This small pure layer binds one caller-selected protected erase-intent record
observation to the terminal observation of its target block. It preserves the
metadata slot's physical coordinates and erase generation separately from the
target block's generation, while recording the expected replay sequence.

`Bind` first requires a committed erase-intent slot with a zero mapping field.
It then delegates sequence, target, generation, incomplete-state, budget,
marker and stale-mask validation to `ftleraseroleevidence.Qualify`. The returned
page roles are detached. Selecting among the durable record stream and applying
roles to a device are separate operations.

`CheckCapturedIntent` independently compares one installed record with a
previously successful pre-erase capture. It checks record eligibility and
scalar identity before mask length and each ordered stale bit. It does not
change either input.

Run `sh BUILD` with Go 1.26. The module uses local first-party dependencies only.

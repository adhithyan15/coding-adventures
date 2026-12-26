## [Unreleased] — edit List tasks atomically (#13688)

The native adapter now owns a transient one-row edit session and commits valid
name and optional due-date changes through `task-core`'s `rename_task` and
`set_deadline` operations. Blank names and impossible dates leave engine state
unchanged; save and cancel clear the draft and restore composer focus.


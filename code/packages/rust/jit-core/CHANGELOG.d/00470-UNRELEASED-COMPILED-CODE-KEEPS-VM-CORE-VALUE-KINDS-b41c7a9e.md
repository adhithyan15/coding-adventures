## Unreleased — compiled code keeps vm-core's value kinds

Fixed: two ways compiled code could hand on a different kind of value from the interpreter, with no error. A `bool`-typed `global_load` turned `Int(5)` (or a never-written global's `Int(0)`) into a `Bool`, and an `and` typed `bool` became a `Bool` where vm-core yields an `Int`.

Register kinds now follow the writing instruction as vm-core runs it (`and_bool`, `add_bool`, an integer `const` or `mov` under a `bool` hint are all `Int`), and `ret` hands back that kind. A `bool`-typed load is compiled only when nothing observes its kind; otherwise, and for any other kind the compiler cannot know, the function stays on the interpreter tier. A `bool`-typed builtin result must be a `Bool` (new `CALL_BUILTIN_BOOL`). The "cannot carry" refusals are now `VMError::CompiledKindMismatch`.

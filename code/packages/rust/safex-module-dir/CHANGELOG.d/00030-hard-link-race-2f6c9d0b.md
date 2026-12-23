## The hard-link check cannot be raced

- A writer in the directory could link an outside file in under a module's
  name and rename another file over it once it was open; the handle then
  showed one name. The loader now also asks the name, after the handle, and
  requires the same file with exactly one name. A module replaced while it is
  being opened is refused.

- Resolving ids through `builtin_tool_definition` would have covered 34
  built-ins and silently skipped everything else, including the ten
  `smart_home.*` tools this repo already pins as naming a peer through
  `principal_id`. A registration sees the real definition whatever catalog it
  came from, so the resolver and its gap disappear.

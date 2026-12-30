## Unreleased — Preserve list defaults in CLI Builder

Use the declared list for absent repeatable flags and keep variadic list
defaults flat. Validate list members during loading and copy each applied
list so parses do not share it.

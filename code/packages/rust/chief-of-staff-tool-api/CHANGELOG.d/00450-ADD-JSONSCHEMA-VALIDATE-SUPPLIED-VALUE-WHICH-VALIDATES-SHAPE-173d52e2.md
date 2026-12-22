- Add `JsonSchema::validate_supplied_value`, which validates shape and
  additionally refuses an agent identity smuggled through a position no schema
  describes. Tool invocation now validates arguments with it.

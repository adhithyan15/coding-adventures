- Only the named-identity half of S-I7 is enforced. Eleven built-ins declare a
  `JsonSchema::Any` position that `tools_with_unverifiable_schema` reports as
  unverifiable, and refusing those would reject `job.install`,
  `context.append_entry` and nine others. Closing those schemas is tracked
  separately; until then "the agent cannot supply one" holds only for tools
  absent from that list.

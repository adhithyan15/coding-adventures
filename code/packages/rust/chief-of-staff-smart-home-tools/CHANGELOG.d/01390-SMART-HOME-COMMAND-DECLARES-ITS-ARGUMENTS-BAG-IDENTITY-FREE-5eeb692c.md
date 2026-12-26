- `smart_home.command` declares its `arguments` bag identity-free
  (`JsonSchema::AnyWithoutIdentity`). The bag is a device command VALUE --
  a brightness percentage, a colour, a setpoint -- whose meaning
  `json_to_smart_value_for_command` defines. It is not a document authored
  elsewhere, so the names that mean "the blob's own annotation" in a foreign
  document can only be a peer reference here.

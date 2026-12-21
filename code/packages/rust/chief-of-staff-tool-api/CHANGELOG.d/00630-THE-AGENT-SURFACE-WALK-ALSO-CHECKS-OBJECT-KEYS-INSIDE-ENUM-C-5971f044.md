- The agent-surface walk also checks object keys inside `Enum` constants. An
  enum value is projected into the schema the model reads, so an object
  constant with a peer-naming key would carry one into the agent's view. No
  shipped enum has an object value.


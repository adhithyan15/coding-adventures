- Arguments are re-validated inside each handler. A `ToolHandler` is a trait
  object that anything can invoke directly, so "the layer above validated it"
  stops being true as soon as someone wires the handler up differently.

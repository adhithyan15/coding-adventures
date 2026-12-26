- **Invalid values are refused.** Absent `selected` emits nothing. A string or
  number literal, or an empty expression, returns the new
  `PipelineEmitError::InvalidPropValue`, and an unsafe binding name returns
  `UnsafeSlotName`.

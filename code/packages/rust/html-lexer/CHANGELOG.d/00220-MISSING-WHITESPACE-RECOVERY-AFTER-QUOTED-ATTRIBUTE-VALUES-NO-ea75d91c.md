- Missing-whitespace recovery after quoted attribute values now reconsumes in
  `before_attribute_name`, preserving jammed attributes while still reporting
  secondary `=` or NULL attribute-name diagnostics.

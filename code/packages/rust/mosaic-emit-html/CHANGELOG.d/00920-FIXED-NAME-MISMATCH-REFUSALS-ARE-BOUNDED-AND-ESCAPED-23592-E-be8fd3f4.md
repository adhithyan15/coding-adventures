- **Fixed: name-mismatch refusals are bounded and escaped (#23592).** Each name
  is escaped and cut after 80 characters before it reaches
  `ComponentNameMismatch`.


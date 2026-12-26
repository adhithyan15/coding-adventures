- **Fixed: name-mismatch refusals are bounded and escaped (#23592).** Each name
  is escaped to ASCII and cut after 80 characters, and two different names never
  read alike, before they reach `ComponentNameMismatch`.


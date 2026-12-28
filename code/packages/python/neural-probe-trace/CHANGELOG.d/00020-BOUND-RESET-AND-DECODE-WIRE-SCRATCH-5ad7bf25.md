## Bound reset and decode wire scratch

Clear reset slots using fixed-size zero chunks and copy decode input directly
into the reserved owned buffer. The v1 wire format and capacity calculation
stay the same.

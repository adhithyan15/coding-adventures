Inspect probe-ring slot padding in place

Read only the final byte for occupied padding and scan the exact unoccupied bitmap range without copying it. Both decoding paths retain their canonical wire and validation behavior.

- A duplicate name reports `Internal`, not `InvalidRequest`. It is a host
  composition fault, and calling it a client fault both mislabels it and hands
  an authorized child an oracle for probing cross-source name collisions.


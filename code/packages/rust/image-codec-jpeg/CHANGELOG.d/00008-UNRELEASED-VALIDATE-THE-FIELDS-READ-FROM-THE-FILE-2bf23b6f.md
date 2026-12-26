## [Unreleased] - validate the fields read from the file

### Security

- Malformed table ids, Huffman tables and coefficients are now errors instead
  of panics (#23125):
  - a SOF0 quantization table id above 3 indexed past a 4-slot array (CWE-129);
  - a DC category of 12 or more, or an AC size above 10, from a DHT table
    overflowed a shift or a subtraction (CWE-1335, CWE-190);
  - the DC predictor overflowed after enough large differences (CWE-190);
  - over-subscribed Huffman code lengths were accepted silently.
- The amplitude conversion is now total, returning nothing outside category
  0 to 15, and is checked on every `(category, raw)` pair.


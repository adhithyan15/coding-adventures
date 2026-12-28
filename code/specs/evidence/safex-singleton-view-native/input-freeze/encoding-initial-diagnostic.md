# Initial encoder-test assertion error

The first ten-test model/encoding run had nine passes and one failed assertion.
The generated data contained exactly 72 `Spec` and 432 `TextSpec` constructors,
but the assertion counted the substring `Spec { id:` and therefore counted both
types: 504 rather than 72. This was a test-selector mistake, not a producer,
fixture or VM failure. The corrected assertion anchors the full `Spec`
constructor at the start of its generated line. The separate final run passes
all ten tests. No frozen model/fixture bytes changed, and no native build,
execution or timing occurred during this diagnostic.

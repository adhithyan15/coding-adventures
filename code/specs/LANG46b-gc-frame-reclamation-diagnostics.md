# LANG46b: retained native GC frame diagnostics

The existing Linux helper-string regression expects 13 live bytes after `mk`
returns its concatenation: the two literal buffers occupy 10 and 11 bytes and the
concatenation occupies 13. Under an explicitly unoptimized runtime profile the
helper case retains all 34 bytes (#23858). This specification adds observations;
it does not change that assertion or the collector's root-selection behavior.

`twig-aot` provides a `gc_frame_diagnostic` example for Linux x86-64. It takes one
new output-directory path, refuses an existing path, and emits fixed IIR fixtures
through the genuine native executable API. It never executes the emitted images.
The caller must retain and identify each whole executable before execution.

The finite fixture set contains:

- A constant-42 observer control.
- Helper/no-collection live bytes (34).
- Helper/precise live bytes (the original 13-versus-34 observation).
- Helper/precise freed-object count, separating an observed zero from two frees.
- Main-frame live bytes and freed count (34 and zero under the existing R1 rule).
- Helper/precise live bytes after nonallocating zero-writing calls with 32, 128,
  and 512 integer definitions; a 512-definition freed-count companion.

All payloads, instruction sequences and output names are fixed. The integer
functions introduce stack reuse without allocating managed objects. Their actual
emitted stores/frame sizes must be checked from the produced code before claiming
they overwrote a particular stack range. The diagnostic return values fit an
ordinary process exit status; launch errors and signals remain distinct outcomes.

An unchanged 34 with zero frees does not distinguish a skipped collection from
conservative retention. A difference after stack reuse is a bounded intervention,
not independent identification of the retaining slot or region. Source/assembly
and further root observations are needed before changing the collector. This tool
is not a coverage denominator, source-admission proof, safety certificate, Miri
result, or package qualification. No debug output or observer hook is inserted into
the collector itself.

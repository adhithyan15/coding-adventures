# Optional clause-local inference with replayable transformation evidence

The million-note CPU run remains frozen and uses the original single-pass
training/evaluation method. A development-only pilot on the first 128 new dev
notes with the fixed 2,000-step checkpoint improved raw F1 from 72.49% to 79.04%
and grounded F1 from 75.34% to 81.17% by rereading each predicted clause with the
same model. This is post-hoc development evidence, not clinical or test accuracy.
Freeze this optional algorithm before inspecting its final test results.

Add a pure adapter that accepts original source bytes, the first completion and
an injected local inference callback. For each first-pass frame, infer on its
exact source slice, without added text. Replace attributes only when the new
completion contains exactly one valid frame covering that entire slice.
Otherwise retain the original frame. Preserve original quotes/occurrences,
frame count/order and byte intervals. No reference labels enter the algorithm.

Retain the complete first pass and all candidate completions with input spans.
On CPU, replay structural selection and exact attribute assembly from those
recorded candidates, then perform normal alias grounding/ADJ compilation.
This verifies the transformation, not the neural prediction or medical truth.
Malformed traces, changed bytes, unbounded output or inconsistent counts fail.

Expose optional `--reader-mode clause_refine` for new MYCIN sessions. Default
single-pass behavior stays the baseline. Install/load one exact CAS reader;
record actual forward-pass counts, method/source identity and intermediate
assets. Children inherit the method; typed answers/statuses still use zero
model passes. Normal reasoning/rulebook revision/replay never load the model.
Previous frozen runtime archives remain valid for their recorded epochs.

Test exact Unicode byte round trips, same-span attribute refinement, fallback
for partial/multiple candidates, no added/dropped frames, trace tampering and
actual CAS/native/socket-denied replay. Preserve the 128-note pilot and evaluate
the final optional method separately from the unchanged primary test report.
No claim is made that clause slicing handles real-document coreference or
global context safely; independent real-text evaluation remains necessary.

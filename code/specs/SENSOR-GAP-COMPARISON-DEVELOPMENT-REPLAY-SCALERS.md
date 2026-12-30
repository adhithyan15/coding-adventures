# Reuse scaler preparation during development replay

A verified development replay projects 18 windows and restores each admitted
step-256 checkpoint in roster order. Each arm has one frozen scaler. Prepare
its ordered prediction rows and paired error context once during a replay,
after the first model for that arm has been restored and checked. The admitted
roster makes the records for each arm contiguous. Retain only the current
arm's preparation, including a scaler refusal, across its seeds.
Release its prediction rows and error context before restoring the first
checkpoint of a different arm. Release the final preparation before
building shared-rule errors or paired diagnostics.

Restore and check every checkpoint, including when its arm has already had
a scaler refusal. Skip prediction for that arm's refused or empty preparation.
Keep prediction and error-bound failures local to the affected checkpoint
and preserve all summary, diagnostic and input-admission behavior. Prepared
rows preserve abstentions and original position keys. Native prediction copies
its input rows, so the preparation can be reused within the replay. Prepare
again on every separate replay invocation.

Exercise the public replay with owned synthetic rows and checkpoints. A call
observer checks transform frequency and native restore order. Keep scalar
prediction and error summaries, empty and unavailable projected inputs, and
refusal controls in the focused test set.

## Stream learned-seed error summaries

A replay summarizes each learned checkpoint's training and validation absolute
errors in their original error order. Compute each role's mean with
`math.fsum` over a streaming iterator and retain an exact integer count; do not
materialize a role-specific absolute-error collection. Preserve the existing
binary64 mean, `None` for empty roles and failed summaries, and all downstream
error records. The public replay regression uses owned synthetic inputs to
check exact count and independent numerical parity, along with a bounded
allocation observation showing that summary scratch does not grow with the
number of errors. Empty and prediction/scaler failure behavior remain covered
by the existing controls.

## Release the per-checkpoint error tuple after transfer

Each learned checkpoint transfers its error records to the selected candidate
or simple stream after summarization. Release the temporary per-checkpoint
tuple immediately after that transfer and before restoring the next checkpoint
or starting the paired diagnostic. The stream continues to own the same
ordered records. Preserve failure stages, standalone summaries, ordering and
seed exclusion. Exercise this lifetime boundary through public owned synthetic
replay and compare the replay output to the independent scalar oracle.

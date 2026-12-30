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

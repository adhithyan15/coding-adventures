# MX05 — Checked completion for generated Metal specialisations

A nonempty kernel installed with `install_specialised_from_emitted`
records one encoder in a retained command buffer. After submission and
wait, only Metal's `Completed` status allows `DispatchDone`. This rule
applies to the generated no-input fill and one-input folded signatures.
Command creation, encoding and unsuccessful completion return the
existing specialised `RUNTIME_ERROR` with the job ID.

The existing zero-element path succeeds without creating a command.
The guarantee concerns the reply. A failed submission can leave partial
writes in output storage. The caller publishes its candidate only
after success and remains responsible for staging and retry.
Caller-installed closures retain their existing completion contract.

Verify the terminal status classification using synthetic values and
inject a failed completion at the generated dispatch boundary. With
the same admitted buffers, a normal Metal submission must produce the
expected output for each signature. An empty dispatch must skip
completion entirely.

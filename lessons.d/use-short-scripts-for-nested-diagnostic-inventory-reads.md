---
category: Python
---

# Use short scripts for nested diagnostic inventory reads

A private progress reader combined print, len, list and glob in a shell-quoted
one-line Python command and included one extra closing parenthesis. It failed
before reading the diagnostic log; the native run itself continued unchanged.

Use a short heredoc with a named base directory and separate log/count outputs.
This keeps nested calls visible and avoids shell-quoting distractions. Correct
the observer without restarting the independent owned build or interpreting
the failed progress command as a failed native frame.

A later checkpoint copied a planned test-session number instead of the ID
returned by the command tool. The test itself kept running correctly. Persist
live IDs from the actual tool result, and reconcile observer metadata with the
active-session inventory before waiting; an invented or stale ID is not proof
that the intended check completed.

Apply the same rule to issue and PR numbers: concurrent sessions can allocate
another number between calls. Persist the returned issue_number/number rather
than predicting the next integer, and correct local checkpoints from that
actual response before using them in a spec or subsequent API request.

A copied delivery's preparation/focused-check command yielded a live session,
but full discovery was started before collecting that process's completion.
The suite happened to include all new cases and pass, yet it could have raced
file creation or missed a new module. Collect the mutation process's successful
exit and verify the copied blob premise before starting dependent discovery.
Retain the early result and rerun the small suite after stable preparation;
a returned session ID is not a completed file-copy transaction.

A source-navigation observer printed Object.keys on a stored source string,
expanding every character index and hiding the useful result in truncation.
Check the stored value's type before inspecting its shape. For text, split
lines and emit only the selected bounded source window; for records, select
known small fields. A truncated diagnostic dump is not evidence that its
unseen dependent result succeeded.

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

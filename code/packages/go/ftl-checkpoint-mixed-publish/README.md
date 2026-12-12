# ftl-checkpoint-mixed-publish (Go)

Validates a canonical mixed-version checkpoint frame before calling the framed
bank publisher with the exact bytes and final mixed sequence returned by the
codec. The lower publisher owns whole-bank preflight, program order, and the
attempted/acknowledged receipt. The caller supplies exclusive media access for
one target bank.

Run `sh BUILD` with Go 1.26.

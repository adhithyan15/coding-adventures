# ftl-checkpoint-mixed-bank-reader (Go)

This package reads the selected bank through the version-aware physical frame
reader, decodes with the mixed checkpoint codec, and confirms the terminal
mixed sequence against the selected authority. It returns authority and
predecessor evidence alongside the typed checkpoint. Lower packages own
physical page order, wire validation, and exact refusal errors.

Run `sh BUILD` with Go 1.26.

# ftl-metadata-mixed-checkpoint (Go)

This package selects between the admitted version-one and version-two FTLC
checkpoint codecs using byte 4. It forwards the selected codec's exact length
or decode result, retains the typed record, and reports the last mixed-record
sequence. Legacy replay order remains delegated to the existing replay-order
package; the lead-intent sequence comes from its decoded terminal record.

Encoding and bank authority checks remain with their respective packages.
Run `sh BUILD` with Go 1.26.

# ftl-checkpoint-authority-page (Go)

This package stores version-one and version-two portable FTCA checkpoint-bank
authority frames in one NAND page. It appends the terminal commit marker only
after the complete authority payload, delegates each cut to the NAND program
model, and classifies erased, spent, or committed envelopes before decoding
committed FTCA bytes. `InspectVersioned` returns the current authority and, for
version two, its checked predecessor generation and leading-block erase count.

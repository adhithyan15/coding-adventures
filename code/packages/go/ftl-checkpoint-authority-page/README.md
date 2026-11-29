# ftl-checkpoint-authority-page (Go)

This package stores a portable FTCA checkpoint-bank authority frame in one NAND
page. It appends the terminal commit marker only after the complete authority
payload, delegates each cut to the NAND program model, and classifies erased,
spent, or committed envelopes before decoding committed FTCA bytes.

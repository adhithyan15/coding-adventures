# FTL checkpoint suffix scan

Reads the selected checkpoint bank's reserved suffix once in physical order,
continuing mixed-record replay from the supplied checkpoint cursor. It returns
new records, the exact first erased coordinate, and no partial result on error.

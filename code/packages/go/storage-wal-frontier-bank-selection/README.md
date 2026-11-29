# WAL frontier bank selection

`Select` decodes four fixed frontier frames in physical order and groups them into banks `(0, 1)` and `(2, 3)`. A bank votes only when both pages contain the same valid record. Vacant and malformed pages do not vote, while a valid page from a different epoch refuses the selection.

If one bank agrees, its record is selected. If both agree, the later generation wins; identical records choose bank zero. Every other valid frame must be exactly one generation adjacent with a strictly ordered commit rank. The result includes the selected bank and a mask of every slot matching the selected record. The function is pure and does not alter the supplied frames or perform device I/O.

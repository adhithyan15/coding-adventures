---
category: Cryptography & security review
---

# A combinational-cone check that stops at flop outputs misses the flop's asynchronous reset and set pins

`check_cbus4_slave` stopped its backward walk at every flop output, so
`rdata = AND(.., Q)` with `Q = DFF_R(d=1, clk, rst=wdata)` passed although the
read answer changed in the same clock as `wdata` (#23301, found in security
review).  Only `D` is delayed by a clock; `R` and `S` act at once.  A structural
"within one clock" check must follow them, and its planted-fault tests need one
plant per pin kind (`DFF_R`, `DFF_S`, `DFF_RS`), not only gate-level paths.

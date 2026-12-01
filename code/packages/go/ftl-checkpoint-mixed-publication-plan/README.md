# FTL mixed checkpoint publication plan

Validates a checkpoint frame through the mixed FTLC codec, then delegates its
successor placement to the bank publication planner using the decoded mixed
sequence. The returned plan contains detached fragment bytes, guarded authority
and suffix coordinates. Separate write application and bank selection stages
own NAND effects and recovery.

Run `sh BUILD` with Go 1.26.

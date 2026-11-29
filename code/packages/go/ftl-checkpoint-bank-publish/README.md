# FTL checkpoint bank publish

Preflights the complete target checkpoint bank, then programs the planned
checkpoint fragments and final guarded authority in order. A refusal before the
first program has a zero receipt; after programming starts the receipt records
the attempted and acknowledged prefix for media recovery. `PublishSuccessor`
uses the same preflight and program order with the version-two authority from
the publication plan, preserving its predecessor generation and leading-block
erase count.

The local source-binding observer now preserves the first query or selector
error while still attempting to stop and reap its owned Git child and close
both output pipes. The check remains local consistency evidence, not source
provenance or a hard process-preemption guarantee.

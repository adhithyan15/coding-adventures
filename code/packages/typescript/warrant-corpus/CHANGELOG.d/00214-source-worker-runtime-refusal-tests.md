# Verify source worker refusal on unqualified hosts

The source-map tests continue to exercise the actual worker on qualified Linux
x64. On other hosts they verify that the worker refuses the runtime and removes
its bootstrap, and use the in-process CRC test double for session and manifest
assertions. The runtime qualification and coverage requirements are unchanged.

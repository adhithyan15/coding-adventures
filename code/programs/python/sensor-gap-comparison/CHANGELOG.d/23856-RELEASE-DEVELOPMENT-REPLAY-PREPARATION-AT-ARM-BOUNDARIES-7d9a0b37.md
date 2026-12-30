Release development replay preparation at arm boundaries.

Drop the previous arm's scaled prediction rows and error context before
restoring the next arm. Free the final preparation before shared-rule
scoring and paired diagnostics.

The validation snapshot now narrows exact integer and float metric values before
conversion, preserving rejection of booleans, non-finite values, and integers
that overflow binary64. The family eligibility helper accepts a read-only,
precisely typed attempt mapping, matching both its snapshot and runner callers.

### Changed - omit unreturned execution-report bookkeeping

Specialized the private scan and scalar-literal runner by whether the query can
return an execution report. Result-only and usage-only queries omit backend and
scalar-test metadata writes. Reported, iteration and trace routes keep them.

All dynamic workspace comparisons, input/result admission, logical charges,
live-thread checks and typed error ordering remain enabled. New owned controls
compare both choices across resource boundaries and detect either lost required
receipts or retained unrequested metadata. No executor, default, dependency or
capability change is included. Performance qualification remains separate.

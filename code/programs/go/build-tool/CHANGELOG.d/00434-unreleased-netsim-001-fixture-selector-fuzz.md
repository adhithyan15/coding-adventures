# Fuzz the NETSIM-001 external fixture selector

Added a native Go fuzz target for the exact deterministic network simulation
fixture relation. It checks that arbitrary paths select only the Python
network-stack reader for applicable language plans, missing readers fail
closed, and the registered cache inputs stay pinned to the same three files.

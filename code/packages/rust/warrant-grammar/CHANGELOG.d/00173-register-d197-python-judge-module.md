# Register the D197 Python judge module before loading it

The D197 Rust test uses the same loader for its exact-ID judge calls and
missing-script control. Register the judge module before execution so Python
can resolve its dataclass annotations.

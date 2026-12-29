# Bind installed pre-probe metadata to runner revision

The installed controller now validates the fixed observer's canonical current
HEAD/tree pair against the runner and profile revision before reading selected
inputs or probing the installed interpreter. The existing source-binding path
shares the pair validator without changing its fixed selection or later byte
binding. An injected observer is threaded through the installed branch for
inert tests; production continues to use ROOT and the fixed Git observer.

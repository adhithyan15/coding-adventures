---
category: Python
---

# Standalone artifact applications need an explicit runtime import path

A portable artifact helper lived beside a training ZIP rather than inside its
runtime package. Launching it by absolute filename from the package directory
did not add that working directory to Python's module search path, so the child
failed before cache preparation. Pass the frozen runtime through PYTHONPATH at
the application launch boundary. Do not repair this by mutating sys.path inside
the helper. Capture child stderr when a smoke-test subprocess fails.

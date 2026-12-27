## Windows build front

Added a Windows-specific build recipe for Python 3.12. It creates its own venv,
installs pytest, coverage and Ruff, then runs the same pytest suite with the
95% branch coverage threshold and Ruff checks as the Linux BUILD. Windows
execution was not available in this authoring environment; the Windows recipe
was checked with repository metadata tooling only.

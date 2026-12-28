## Windows build front

Added a Windows-specific Python 3.12 build recipe that creates its own venv,
installs pytest, pytest-cov and Ruff, and runs the existing suite with the
95% branch coverage threshold and Ruff checks. The recipe explicitly includes
relative source roots for sensor-gap-baseline, sensor-gap-task, csv-parser,
rank-statistics and test-bootstrap. Hosted Windows execution is pending; this
change does not claim a local Windows run.

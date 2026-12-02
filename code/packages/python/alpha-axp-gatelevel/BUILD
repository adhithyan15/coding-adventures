# build-tool: deps=python/test-bootstrap,python/logic-gates,python/arithmetic,python/simulator-protocol
PYTHONPATH=src:../test-bootstrap/src:../logic-gates/src:../arithmetic/src:../simulator-protocol/src:../alpha-axp-simulator/src uv run --no-project --with coverage python -m coverage run --source=src/alpha_axp_gatelevel tests/run_tests.py
PYTHONPATH=src:../test-bootstrap/src:../logic-gates/src:../arithmetic/src:../simulator-protocol/src:../alpha-axp-simulator/src uv run --no-project --with coverage python -m coverage report --fail-under=80 --show-missing

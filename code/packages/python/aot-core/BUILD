# build-tool: deps=python/test-bootstrap,python/compiler-ir,python/interpreter-ir,python/ir-optimizer,python/codegen-core
PYTHONPATH=src:../test-bootstrap/src:../compiler-ir/src:../interpreter-ir/src:../ir-optimizer/src:../codegen-core/src:tests uv run --no-project --with coverage python -m coverage run --source=src/aot_core tests/run_tests.py
PYTHONPATH=src:../test-bootstrap/src:../compiler-ir/src:../interpreter-ir/src:../ir-optimizer/src:../codegen-core/src:tests uv run --no-project --with coverage python -m coverage report --fail-under=95 --show-missing

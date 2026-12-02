# build-tool: deps=python/test-bootstrap,python/ca-capability-analyzer
PYTHONPATH="src:../ca-capability-analyzer/src" python3 -m coding_adventures_ca_capability_analyzer.cli --strict src --manifest required_capabilities.json
PYTHONPATH="src:../test-bootstrap/src" python3 tests/run_tests.py

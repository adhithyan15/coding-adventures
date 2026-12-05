# build-tool: deps=python/multi-directed-graph,python/test-bootstrap
cd ../multi-directed-graph && PYTHONPATH="src:../test-bootstrap/src" python3 -m pytest tests
PYTHONPATH="src:../test-bootstrap/src:../multi-directed-graph/src" python3 tests/test_neural_network.py

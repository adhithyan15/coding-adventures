# build-tool: deps=python/multi-directed-graph,python/neural-network,python/test-bootstrap
cd ../multi-directed-graph && PYTHONPATH="src:../test-bootstrap/src" python3 tests/test_multi_directed_graph.py
cd ../neural-network && PYTHONPATH="src:../test-bootstrap/src:../multi-directed-graph/src" python3 tests/test_neural_network.py
PYTHONPATH="src:../test-bootstrap/src:../multi-directed-graph/src:../neural-network/src" python3 tests/test_neural_graph_vm.py

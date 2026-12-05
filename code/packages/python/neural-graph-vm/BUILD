# build-tool: deps=python/test-bootstrap
cd ../multi-directed-graph && PYTHONPATH="src:../test-bootstrap/src" python3 -m pytest tests
cd ../neural-network && PYTHONPATH=src:../multi-directed-graph/src python3 -m pytest tests
PYTHONPATH=src:../neural-network/src:../multi-directed-graph/src python3 -m pytest tests

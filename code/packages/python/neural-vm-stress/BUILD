# build-tool: deps=python/multi-directed-graph,python/neural-graph-vm,python/neural-network,python/test-bootstrap
python3 -c "import sys; sys.exit(0 if sys.version_info >= (3, 12) else 'neural-vm-stress BUILD requires Python 3.12 or newer')"
PYTHONPATH="src:../test-bootstrap/src:../multi-directed-graph/src:../neural-network/src:../neural-graph-vm/src" python3 tests/test_stress.py

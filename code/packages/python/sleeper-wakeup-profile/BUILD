# build-tool: deps=python/process-table,python/virtual-deadline-queue,python/os-architecture-simulator,python/test-bootstrap
PYTHONPATH="src:../test-bootstrap/src:../process-table/src:../virtual-deadline-queue/src" python3 tests/test_profile.py
PYTHONPATH="src:../process-table/src:../virtual-deadline-queue/src" python3 ../../../specs/fixtures/sleeper-wakeup-v1/test-adapters/python/replay.py
PYTHONPATH="src:../process-table/src:../virtual-deadline-queue/src:../os-architecture-simulator/src" python3 ../../../specs/fixtures/sleeper-wakeup-v1/test-adapters/python/verify_machine.py

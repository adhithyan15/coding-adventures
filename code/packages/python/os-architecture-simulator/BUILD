set -euo pipefail
PYTHON="${PYTHON:-python3}"
PYTHONPATH=src "$PYTHON" -m unittest discover -s tests -v
PYTHONPATH=src "$PYTHON" ../../../specs/fixtures/os-architecture-v1/test-adapters/python/verify_profiles.py

set -euo pipefail
PYTHONPATH=src "${PYTHON:-python3}" -m unittest discover -s tests -v
PYTHONPATH=src "${PYTHON:-python3}" ../../../specs/fixtures/os-architecture-v1/test-adapters/python/verify_profiles.py

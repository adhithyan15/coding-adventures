# build-tool: deps=python/test-bootstrap,python/sha1
PYTHONPATH="src:../test-bootstrap/src:../sha1/src" python3 tests/test_content_addressable_storage.py
PYTHONPATH="src:../sha1/src" python3 -m unittest discover -s tests -p test_verified_cas.py

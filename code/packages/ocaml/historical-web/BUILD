# build-tool: deps = ocaml/test-bootstrap
opam pin add --no-action --working-dir --no-checksums -y coding-adventures-test-bootstrap ../test-bootstrap
opam install . --deps-only --with-test --with-dev-setup -y
opam exec -- dune build @fmt
python3 verification/clean_coverage.py
opam exec -- dune clean
python3 verification/check_fixture_mirror.py
python3 verification/test_fixture_mirror.py
BISECT_FILE="$PWD/bisect-unit" opam exec -- dune runtest --force --instrument-with bisect_ppx
BISECT_FILE="$PWD/bisect-fuzz" opam exec -- dune exec --instrument-with bisect_ppx verification/fuzz_coverage.exe
opam exec -- python3 verification/test_coverage_gate.py
opam exec -- python3 verification/check_coverage.py

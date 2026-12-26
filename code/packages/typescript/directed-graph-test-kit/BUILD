# needs-toolchain: python
# Installed leaf-to-root: the test library (built, since the kit imports its
# compiled prng module), then the package the kit wraps, then the kit.
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
npm ci --prefix ../directed-graph --silent
npm ci --silent
# The source list in tsconfig.json must match src/ exactly.
python3 ../../../scripts/check_source_list.py .
npm run build
npm run typecheck
# The kit's self-check: conformance, shatter coverage, negative controls,
# and every source file at 95% of lines and branches.
npm test

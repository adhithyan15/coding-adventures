# build-tool: deps=typescript/test-bootstrap
# Chain-install every transitive `file:` dependency leaf-to-root, then self.
# (CLAUDE.md: "BUILD files must install ALL transitive dependencies in
#  leaf-to-root order".) The closure below was derived by walking the
# dependencies of each dep; order matters so that npm ci in a dependent finds
# its already-installed dependencies.
#
# cas-factor is a leaf dependency of symbolic-vm. Now that symbolic-vm has its
# own BUILD file, the build graph knows about it, and the BUILD-file validator
# requires every transitive local package to be named here, so cas-factor is
# chain-installed explicitly before symbolic-vm.
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../directed-graph && npm ci --quiet
cd ../state-machine && npm ci --quiet
cd ../cli-builder && npm ci --quiet
cd ../grammar-tools && npm ci --quiet
cd ../lexer && npm ci --quiet
cd ../excel-lexer && npm ci --quiet && npm run build --silent
cd ../parser && npm ci --quiet
cd ../symbolic-ir && npm ci --quiet && npm run build --silent
cd ../cas-pattern-matching && npm ci --quiet && npm run build --silent
cd ../cas-simplify && npm ci --quiet && npm run build --silent
cd ../cas-factor && npm ci --quiet && npm run build --silent
cd ../symbolic-vm && npm ci --quiet && npm run build --silent
cd ../excel-parser && npm ci --quiet
npm ci --quiet
npm run build
npm test

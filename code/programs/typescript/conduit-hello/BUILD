set -e

# BUILD — conduit-hello (TypeScript demo program)
#
# Depends on the conduit package being built first.  The build tool reads
# `file:` deps from package.json to construct its build graph, and the
# BUILD validator requires that prerequisite packages are referenced via
# relative-path commands in this BUILD file (so standalone builds can
# install the dep before running tests).
#
# Tools (npm, npx, node) are expected on PATH (mise shims locally; CI installs
# directly via actions/setup-node).
#
# Each line runs in its own shell starting from the package directory, so
# `cd ../../../packages/typescript/conduit` is a transient cd that doesn't
# persist into the next line.

# conduit-hello loads conduit's native addon (.node), which nothing else here
# produces: build and copy it with the same commands as conduit's own BUILD,
# so a clean checkout does not depend on conduit's BUILD having run first.
# needs-toolchain: rust
cd ../../../packages/typescript/conduit/ext/conduit_native_node && cargo build --release
cd ../../../packages/typescript/conduit && node -e "const {execSync}=require('child_process'),p='ext/conduit_native_node/target/release/',os=process.platform,src=os==='darwin'?p+'libconduit_native_node.dylib':os==='win32'?p+'conduit_native_node.dll':p+'libconduit_native_node.so',fs=require('fs');if(!fs.existsSync(src))throw new Error('Built .node not found at '+src);fs.copyFileSync(src,'conduit_native_node.node');console.log('Copied',src,'→ conduit_native_node.node');"
npm ci --prefix ../../../packages/typescript/test-bootstrap --silent
npm run build --prefix ../../../packages/typescript/test-bootstrap
cd ../../../packages/typescript/conduit && npm ci --quiet
npm ci --quiet
npm test

cd ../../../packages/typescript/directed-graph && npm ci --silent
cd ../../../packages/typescript/state-machine && npm ci --silent
cd ../../../packages/typescript/cli-builder && npm ci --silent
npm ci --silent
# Positional operands must reach the tool: each one is run as a program.
node node_modules/vitest/vitest.mjs run tests/operands.test.ts
# A shell glob over many files must keep parsing (src/unix-parser.ts).
node node_modules/vitest/vitest.mjs run tests/unix-parser.test.ts
# Archives are untrusted input: extraction must stay in its output directory.
node node_modules/vitest/vitest.mjs run tests/tar.test.ts tests/tar-security.test.ts
npx tsx src/pwd.ts

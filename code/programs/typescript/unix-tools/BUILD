cd ../../../packages/typescript/directed-graph && npm ci --silent
cd ../../../packages/typescript/state-machine && npm ci --silent
cd ../../../packages/typescript/cli-builder && npm ci --silent
npm ci --silent
# A shell glob over many files must keep parsing (src/unix-parser.ts).
npx vitest run tests/unix-parser.test.ts
# Archives are untrusted input: extraction must stay in its output directory.
npx vitest run tests/tar.test.ts tests/tar-security.test.ts
npx tsx src/pwd.ts

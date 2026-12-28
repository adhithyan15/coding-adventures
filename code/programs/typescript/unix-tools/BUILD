cd ../../../packages/typescript/directed-graph && npm ci --silent && npm run build --silent
cd ../../../packages/typescript/state-machine && npm ci --silent
cd ../../../packages/typescript/cli-builder && npm ci --silent
npm ci --silent
# Positional operands must reach the tool: each one is run as a program.
npx vitest run tests/operands.test.ts
# cp, mv, chmod, chown and split: the safety contract (#23066).
npx vitest run tests/file-safety.test.ts tests/run.test.ts tests/cp.test.ts tests/mv.test.ts tests/chmod.test.ts tests/chmod-oracle.test.ts tests/chown.test.ts tests/split.test.ts
# A shell glob over many files must keep parsing (src/unix-parser.ts).
npx vitest run tests/unix-parser.test.ts
# A failed input must leave `sort -o FILE` untouched (#23996).
npx vitest run tests/sort-output.test.ts
# sort: -c, -C, -m, -k, the atomic -o, exit statuses and raw bytes (#23999).
npx vitest run tests/sort-check.test.ts
# Archives are untrusted input: extraction must stay in its output directory.
npx vitest run tests/tar.test.ts tests/tar-security.test.ts
# Long names are read whole or not at all (#24043).
npx vitest run tests/tar-prefix.test.ts
# A header's checksum and numbers must hold, or nothing is believed (#24047).
npx vitest run tests/tar-header.test.ts
# Tests start real programs with a fixed environment, not the caller's (#24045).
npx vitest run tests/real-cli.test.ts
# Every tool, in-process, with a fake host.
npx vitest run tests/tool-run.test.ts
# No option is accepted and then ignored (#23990).
npx vitest run tests/ignored-flags.test.ts
# Checksum lists: comments, and names escaped both ways (#23998, #23067).
npx vitest run tests/checksum-lists.test.ts
# -c: entries named "-", GNU's warnings, and names kept as bytes (#24004).
npx vitest run tests/checksum-check.test.ts
# A tool runs because of its command line, never its environment (CWE-489).
npx vitest run tests/entry.test.ts
# A name Node could not decode is refused, never substituted (#24007).
npx vitest run tests/argv-names.test.ts
# Nor is one read as data: stdin, directories, archives, PATH (#24028).
npx vitest run tests/data-names.test.ts
# `..` after a symbolic link means what the kernel says it means (#24031).
npx vitest run tests/physical-dotdot.test.ts
# `ln -f` renames over the destination, never removes it first (#24034).
npx vitest run tests/ln-atomic.test.ts
# du, realpath and cut answer as GNU does (#24032).
npx vitest run tests/du-realpath.test.ts
# No name reaches a terminal unescaped (#23067).
npx vitest run tests/quote.test.ts tests/escaping.test.ts
# Endless input, failed writes, and what else was left (#23067).
npx vitest run tests/bounded.test.ts
# The sources must type-check.
npx tsc --noEmit
npx tsx src/pwd.ts

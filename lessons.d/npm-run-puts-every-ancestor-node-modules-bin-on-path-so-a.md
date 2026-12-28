---
category: Testing & coverage
---

# npm run puts every ancestor node_modules/.bin on PATH, so a stray node package above a checkout changes the Node version

While checking deploy builds in a checkout under a scratch directory, two
Vitest suites failed with `Cannot read properties of undefined (reading 'bind')`
inside `undici`, identically before and after the change. A `node` package had
been installed in a parent directory, so `npm test` ran
`<parent>/node_modules/.bin/node` (Node 20) although `node -v` said 22.

Ask the script, not the shell: `npm exec -c 'node -v'` inside the project. Do
not install tools into a directory that other checkouts live under.

### Security: jsdom no longer runs markup scripts in tests

- The emitted Electron project no longer runs markup scripts in its jsdom
  tests: it inherits the `vite.config.ts` setting from `mosaic-emit-react`, and
  the project-shell test now asserts it.


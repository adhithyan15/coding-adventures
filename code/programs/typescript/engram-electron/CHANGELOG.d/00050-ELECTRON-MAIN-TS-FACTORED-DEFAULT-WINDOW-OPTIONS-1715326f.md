- **`electron/main.ts`** — factored `DEFAULT_WINDOW_OPTIONS`,
  `rendererIndexPath()`, `createWindow()`, and `registerAppLifecycle()` and
  guarded top-level `app.whenReady()` auto-registration so compiled
  `dist-electron/main.js` can be imported and tested directly under Node.

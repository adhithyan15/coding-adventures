- **`electron/main.ts`** — Electron main process. Dev mode loads Vite dev server
  (`VITE_DEV_SERVER_URL`). Prod mode loads `renderer/index.html` (the engram-app
  Vite build, copied by the BUILD step).


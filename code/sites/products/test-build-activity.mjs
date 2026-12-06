import { execFileSync } from "node:child_process";

// BUILD tests leave products/dist for the Blog quality tests. Deploy tests use
// the ordinary npm test command and the feed generated from main.
execFileSync(process.execPath, [process.env.npm_execpath, "test"], {
  env: { ...process.env, PRODUCTS_BUILD_ACTIVITY_FIXTURE: "1" },
  stdio: "inherit",
});

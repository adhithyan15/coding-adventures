npm ci --prefix ../../../packages/typescript/test-bootstrap --silent
npm run build --prefix ../../../packages/typescript/test-bootstrap
cd ../../../packages/typescript/irc-proto && npm ci --silent
cd ../../../packages/typescript/irc-framing && npm ci --silent
cd ../../../packages/typescript/irc-server && npm ci --silent
cd ../../../packages/typescript/irc-net-stdlib && npm ci --silent
npm ci --silent
npx tsc --noEmit

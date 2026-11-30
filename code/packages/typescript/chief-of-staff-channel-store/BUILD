cd ../sha256 && npm ci --silent
cd ../sha512 && npm ci --silent
cd ../hmac && npm ci --silent
cd ../hkdf && npm ci --silent
cd ../ed25519 && npm ci --silent
cd ../x25519 && npm ci --silent
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
cd ../chacha20-poly1305 && npm ci --silent
cd ../md5 && npm ci --silent
cd ../sha1 && npm ci --silent
cd ../uuid && npm ci --silent
cd ../chief-of-staff-channel-crypto && npm ci --silent
cd ../chief-of-staff-channel-store
npm ci --quiet
npx vitest run --coverage
npx tsc --noEmit

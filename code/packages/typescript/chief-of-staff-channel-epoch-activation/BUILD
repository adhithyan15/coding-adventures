npm --prefix ../sha256 install --silent
npm --prefix ../sha512 install --silent
npm --prefix ../hmac install --silent
npm --prefix ../hkdf install --silent
npm --prefix ../ed25519 install --silent
npm --prefix ../x25519 install --silent
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
npm --prefix ../chacha20-poly1305 install --silent
npm --prefix ../md5 install --silent
npm --prefix ../sha1 install --silent
npm --prefix ../uuid install --silent
npm --prefix ../chief-of-staff-channel-crypto install --silent
npm --prefix ../chief-of-staff-channel-store install --silent
npm ci --quiet
npx vitest run --coverage
npx tsc --noEmit

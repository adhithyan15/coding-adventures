## Unreleased — absolute expiry uses the store clock

### Changed

- AOF rewriting of `EXPIRE` to `EXPIREAT` reads the engine's clock.


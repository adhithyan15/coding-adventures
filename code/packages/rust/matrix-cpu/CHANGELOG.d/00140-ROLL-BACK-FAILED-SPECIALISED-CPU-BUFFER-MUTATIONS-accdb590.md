## Roll back failed specialised CPU buffer mutations

- Isolate specialised CPU kernel buffer changes with a copy-on-write snapshot and publish the resulting store only on success.

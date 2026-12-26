### Changed

- `--dom` hands `dom-env` Node's `FormData`, so a form's data can be sent with
  `fetch` and `Response`.

### Security

- The preload's file read and timer use are declared in
  `required_capabilities.json`.

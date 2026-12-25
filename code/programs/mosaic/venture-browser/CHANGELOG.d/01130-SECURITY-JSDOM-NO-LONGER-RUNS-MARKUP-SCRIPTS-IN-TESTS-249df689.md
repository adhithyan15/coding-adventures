- **Security: jsdom no longer runs markup scripts in tests.**
  The HTML backend's run of `host/web/VentureChromeInteraction.test.js` no
  longer passes `runScripts: "dangerously"` to jsdom, so markup scripts stay
  off. The Web Component backend keeps it, because the emitted custom element
  wires its controls with inline `on*` attributes; that is an open item for the
  web-component emitter.

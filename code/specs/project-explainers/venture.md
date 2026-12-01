# Venture Browser

Venture assembles a browser from URL, network, document, layout, and paint
components. Shared Rust code owns browser state and the page pipeline.
Mosaic describes the chrome. A generated host supplies the toolkit and
mounts the native page surface. [Product contract](../../programs/mosaic/venture-browser/)

## Try the release

The [v0.9.1 prerelease](https://github.com/adhithyan15/coding-adventures/releases/tag/venture-v0.9.1)
contains generated host projects, a Linux Cairo library, a macOS native
library, a Windows native library, and `SHA256SUMS`. All four payloads
matched the checksums when audited. Follow the generated project’s README and
the host-specific instructions to build a launchable desktop shell.

For an application demonstration, use a local page. Enter its address,
follow a link, go back, then open View Source. The address, navigation
history, and retained source come from the shared browser session.

## Follow one page through the stack

| Layer | Responsibility |
|---|---|
| Fetch and parsing | Obtain a response, decode document and style input, and retain metadata and subresource state. |
| Layout and paint | Compute the page geometry and create paint instructions for the viewport. |
| Browser core | Own navigation, retained document state, history, scroll and zoom, and chrome projection. |
| Mosaic | Define the chrome and the host surface in a shared UI model. |
| Native bridge and shell | Translate the shared events and project the native page surface. |

[Browser core](../../packages/rust/venture-browser-core/) · [Mosaic package](../../programs/mosaic/venture-browser/) · [Cairo bridge](../../packages/rust/venture-browser-cairo/)

## Check a specific surface

The repository’s
[build-all instructions](../../programs/mosaic/venture-browser/#build-every-backend)
generate the Mosaic project matrix and build the backends supported on the
current host. The visual fixture crate has a smaller command for producing
PNG evidence from a fixed scene:

```sh
cd code/packages/rust
cargo run --locked -p venture-browser-visual-fixtures --example capture -- target/venture-visuals
```

The fixture guidance describes the shared page, scene probes, and expected
artifacts. [Visual fixtures](../../packages/rust/venture-browser-visual-fixtures/)

## What remains

- The prerelease distributes host source projects and native libraries. A
  hiring reader still needs a built shell to run the controls. Choose one
  supported host first and ship its launch command, checksum, and the exact
  build provenance together.
- For the first downloadable demonstration, require a smoke run that opens a
  local fixture, verifies title and history, and asserts that the rendered
  frame contains expected pixels. Save the receipt with the release.
- The audit confirmed asset integrity and read page titles through the
  released Linux bridge. The ad hoc paint check returned the same gray frame
  for two different pages. Use the supported host acceptance path to establish
  visible rendering before promoting that specific release as a turnkey demo.

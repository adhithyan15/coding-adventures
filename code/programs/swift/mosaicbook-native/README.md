# MosaicBook Native

MosaicBook Native opens the generated toolkit Button as a real SwiftUI control
in a macOS window. It reads the toolkit's existing Button stories and shows the
last action and number of actions dispatched in the current story.

## Build and launch

On macOS 14 or newer with the Swift toolchain, run these commands from this
directory. Supply your local Mosaic compiler and choose a fresh bundle path.

```sh
output="$(mktemp -d)/MosaicBook Native.app"
./scripts/build-app.sh /path/to/mosaic-compile "$output"
open "$output"
```

To open a named story in a fresh process, use
`open -n "$output" --args --story Disabled`. The app includes the toolkit's
light styling and local Button catalogue at build time.

## Verify platform behavior

1. Select **Primary** and inspect the native control. The macOS accessibility
   tree exposes a button named **Primary** with identifier `button`.
2. Activate it once. **Actions** should read **1**, and **Last action** should
   read **onClick**.
3. Select **Disabled**. The accessibility tree should report the button as
   disabled, and clicking it should leave **Actions** at **0**.

Run `swift test` to verify story decoding, fixture types, selection, and action
accounting. The browser version of MosaicBook still serves its catalogue and
static snapshots. An IPC test driver and additional components and platform
runtimes are tracked in [the native host backlog](https://github.com/adhithyan15/coding-adventures/issues/24363).

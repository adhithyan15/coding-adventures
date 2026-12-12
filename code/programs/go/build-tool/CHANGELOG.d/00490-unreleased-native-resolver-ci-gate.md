Add a required, focused native macOS and Windows resolver suite for Go
build-tool and CI-selector changes. The existing Linux build continues to run
the full Go package suite; resolver limits and the one-second regression
assertion are unchanged.
Changes to the resolver's external field-aware fixture also select the native
suite.

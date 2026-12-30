# MosaicBook Native

MosaicBook Native opens generated SwiftUI Button controls in a macOS window.
The **Native Default** and **Native Disabled** stories use an authored Mosaic
component that wraps `HostButton` directly without a style file. **Branded**
and **Branded Disabled** use the toolkit Button with its standard styling.
Both pairs use the label **Save**, so the app makes the appearances easy to
compare while keeping label, disabled state, and `onClick` behavior aligned.
The original Primary and Disabled toolkit stories remain available.

## Build and launch

On macOS 14 or newer with the Swift toolchain, run these commands from this
directory. Supply your local Mosaic compiler and choose a fresh bundle path.

```sh
output="$(mktemp -d)/MosaicBook Native.app"
./scripts/build-app.sh /path/to/mosaic-compile "$output"
open "$output"
```

To open a named story in a fresh process, use
`open -n "$output" --args --story Disabled`. The app includes both generated
controls, toolkit light styling, and the local Button catalogue at build time.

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

## Prepare a GitHub developer preview

The release candidate targets Apple Silicon and macOS 14 or later. It contains
the generated Button app and its story catalogue. The ZIP also includes
`release.json` with the source commit, version, signature status, and per-file
SHA-256 digests. `SHA256SUMS` verifies the ZIP.

Pull requests run build and package verification with read-only permissions.
Once the release workflow and app are merged, dispatch **MosaicBook Native
preview release** from `main` with the reviewed commit and an unused version such
as `0.1.0-preview.1`. The build job records the archive SHA-256 before upload;
a fresh macOS job requires that digest, checks the candidate, and then runs the
fixed-path extracted app executable's bundled catalogue probe. Only the verified
archive can be attached to the new draft GitHub prerelease.

If a run stops after creating the tag or a partial draft, inspect what exists
and choose a new unused preview version for a fresh run. Preserve the existing
tag and any attached assets.

For a local package and verification run on Apple Silicon, choose a fresh
temporary directory and supply a `mosaic-compile` built from the same checkout.

```sh
preview_dir="$(mktemp -d)"
source_commit="$(git rev-parse HEAD)"
preview_version=0.1.0-preview.1
./scripts/build-app.sh /path/to/mosaic-compile "$preview_dir/MosaicBook Native.app"
python3 -I scripts/preview-release.py pack \
  --input "$preview_dir/MosaicBook Native.app" --output "$preview_dir/assets" \
  --version "$preview_version" --commit "$source_commit"
python3 -I scripts/preview-release.py verify \
  --input "$preview_dir/assets" --output "$preview_dir/extracted" \
  --version "$preview_version" --commit "$source_commit"
```

Local `verify` is intentionally data-only: it never launches the extracted app.
For a trusted CI-style check, supply the digest captured from the packaged ZIP,
then run the fixed-path executable explicitly after verification:

```sh
archive="mosaicbook-native-v$preview_version-macos-arm64.zip"
archive_sha256="$(shasum -a 256 "$preview_dir/assets/$archive" | cut -d' ' -f1)"
python3 -I scripts/preview-release.py verify \
  --input "$preview_dir/assets" --output "$preview_dir/ci-extracted" \
  --version "$preview_version" --commit "$source_commit" \
  --archive-sha256 "$archive_sha256" && \
  "$preview_dir/ci-extracted/MosaicBook Native.app/Contents/MacOS/MosaicBookNative" \
    --verify-bundle
```

### Accept the downloaded preview

Download the draft ZIP and `SHA256SUMS` into one directory. Before touching the
files, copy the **Archive SHA-256** from the authenticated GitHub release notes
or the verified CI record. Do not derive the expected digest from the downloaded
ZIP. Use the verifier from the release source to check the ZIP, its internal
hashes and source identity. The verifier does not launch the app; launch the
extracted bundle separately on an Apple Silicon Mac when interactive acceptance
is needed.

```sh
archive="mosaicbook-native-v$preview_version-macos-arm64.zip"
archive_sha256="<trusted-archive-sha256-from-release-notes-or-ci>"
python3 -I scripts/preview-release.py verify \
  --input /path/to/downloads --output "$preview_dir/downloaded" \
  --version "$preview_version" --commit "$source_commit" \
  --archive-sha256 "$archive_sha256" && \
  open "$preview_dir/downloaded/MosaicBook Native.app"
```

Run both Button stories using **Verify platform behavior** above. Record the
macOS accessibility tree and pointer dispatch results, plus any separately
exercised input or agent path. Include the source commit, ZIP SHA-256, macOS
version and architecture on the release issue. The executable's catalogue
probe confirms bundled data. The window run checks the actual control's
accessibility and dispatch.

This workflow creates an ad hoc signed, non-notarized draft for developer
acceptance. Leave it in draft until the acceptance evidence and a suitable
Developer ID-signed, notarized public build are available. Verify the final
download again before publication.

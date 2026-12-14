### Release Engram — Provide Windows Flutter ZIP extraction

On the Windows Flutter release-validation leg, provide the pinned Flutter setup
action with a temporary `unzip` command backed by Windows PowerShell
`Expand-Archive` when the runner does not already have `unzip`. Exercise the
Windows extraction path with a small ZIP smoke check before Flutter setup.

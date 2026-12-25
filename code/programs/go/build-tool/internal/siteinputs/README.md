# siteinputs

`internal/siteinputs` parses one exact `siteInputs` declaration object span into an immutable Stage A value and digest using the two closed rows for `code/sites/blog` and `code/sites/landing-page`.

```go
raw := []byte(`{"version":1,"graphKey":"unknown/blog","packageRoot":"code/sites/blog","sourceProfile":"typescript","authoredTrees":["data"],"authoredFiles":[]}`)
declaration, err := ParseSiteInputsDeclaration(raw, BlogSiteRoot())
if err != nil {
    // Errors return the zero Declaration.
    return err
}
_ = declaration.Digest()
```

`BlogSiteRoot()` and `LandingPageSiteRoot()` select table data only. They do not prove the actual canonical root, provenance, or capability. Any future caller must independently establish and match the actual no-link canonical root and independently compute and join the package graph key before activation.

This package is a pure declaration parser/value. It has no filesystem access, does not parse carriers or sidecars, and has no production caller. It grants no CLI, SDK, cache, plan, Warrant, or activation authority.

Local validation recorded seven top-level tests and 49 named nodes passing with no skips, 95.4% package statement coverage, standalone vet success, and Windows/amd64 and Darwin/arm64 compile-only success. Compile-only checks do not establish native execution or SDK qualification. These results are scoped to that local source image and are not a whole-repository coverage or host-security claim.

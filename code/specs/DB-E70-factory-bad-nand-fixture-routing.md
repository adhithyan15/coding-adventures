# DB-E70 — Route the Go factory-bad NAND fixture

Use the reviewed DB04c2 Go profile at `5d505347628`. Its canonical
`code/specs/fixtures/database-media-v1/nand-factory-bad-blocks.json`
has SHA-256
`a08ecc4cafe6f1d2c9a9badccaacd1907a0acaa4d78232a906b57701455f678d`.
The profile, both Go test dependencies and all existing vectors are
admitted byte for byte.

Add the repository rule
`repository-database-media-nand-factory-bad-blocks-fixture-inputs`.
Use the sole exact root `code/packages/go/nand-factory-bad-blocks`
and the sole exact input above with role `cross_package_exact`.
The reason is “The Go nand-factory-bad-blocks tests read their exact
shared DB04c2 vector from the repository fixtures.” Use the existing
repository boundary owner. Mirror the rule in Go selection, direct
hash collection and Kiln build inputs.

A change or deletion selects the exact factory profile once. Its
direct source hash changes for the factory vector alone. The NAND
and scheduled-read vectors retain their own direct consumers and
do not enter the factory package's direct inputs. Dependency-driven
selection must still follow the declared Go imports for changes to
the base NAND or scheduled-read package. Nearby fixture paths,
changes with a different language filter and unrelated Go readers
retain their prior behavior. Check actual package discovery and
matching Go and projected C#/Swift input decisions.

Regenerate every checked projection and digest pin. On the DB-E63
base `4d48cf90368`, this sole added rule yields 53 rules, 68
inputs, 59 distinct paths, 564 exact roots, 566 scopes and 587
authorizations. The framed digest is
`1f62480e25d0a8e3b7f7151bf73f56db65bc29dcfcc2a4e506471175c92ff74d`.
Run the native factory package, Go build-tool tests and vet, C#
and Swift projection tests, Python conformance and sync checks,
and the shared corpus validator. Recompute the derived census if
another route is merged before this slice reaches its PR base.

The prepared local route stack also includes DB-E66/E67
(`5821b9b6826`). On that stack the same row yields 53 rules,
68 inputs, 59 distinct paths, 566 exact roots, 568 scopes and
589 authorizations. The framed digest is
`c870e88132c9bc6776262faf578660ecab70bd52330d10117ad353363588426f`.

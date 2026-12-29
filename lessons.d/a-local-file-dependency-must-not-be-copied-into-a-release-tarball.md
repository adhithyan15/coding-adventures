---
category: TypeScript / JavaScript
---

# A local file dependency must not be copied into a release tarball

HashSet's source `package.json` needed `@coding-adventures/hash-map: file:../hash-map`
for `npm ci` in this monorepo. Raw `npm pack` copied that runtime link into
the tarball. An empty external consumer's `npm install` returned success but
left HashMap unmet; strict TypeScript compilation failed with `TS2307`, and
runtime import failed with `ERR_MODULE_NOT_FOUND`. Installing both tarballs
explicitly made the code run while `npm ls --all` still marked the dependency
invalid. A paired consumer alone therefore missed the release defect.

Keep the source manifest for the local BUILD. Create a separate whitelisted
release-candidate manifest with a compatible registry semver dependency and
pack only that staging directory. Before a PR or release, install **only** the
candidate tarball into an empty consumer with a pinned dependency artifact
served from an isolated registry, then require clean `npm ls --all`, strict
NodeNext compilation, and runtime checks. Run a missing-dependency negative
control. This local gate does not establish public registry ownership or
publication.

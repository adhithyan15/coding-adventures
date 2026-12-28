# VER31e — Per-package release repositories with isolated trust

| | |
|---|---|
| **Status** | Draft for owner review. This design describes a future publishing route under VER31d Q4. |
| **Answers** | [VER31d](VER31d-typescript-contract-package-releases.md) Q4 (approved: "a separate spec before the first release"). |
| **Amends** | [VER31](VER31-tiered-release-standard.md) §9 (authorization and supply chain): where a package is published from. |
| **Organization** | `coding-adventures-dev` on GitHub, with the domain `coding-adventures.dev` verified (2026-12-26). |

The key words MUST, MUST NOT, SHOULD and MAY are used as in RFC 2119.

## 1. The requirement

The owner, 2026-12-26: "the idea would be to see if we can mirror this code with inlined
dependencies into a new repo and we can make sure that even if one repo is compromised, it cannot be
allowed to take over every repo and every package". And earlier: "compromising one package cannot
compromise everything that depends on it."

Today VER31 publishes every package from one workflow, `publish.yml`, in one repository. Whoever
controls that workflow, or anything that can change it, can publish every package. This spec
splits that authority: **one release repository per published package**, each holding the only
right to publish its package, and none holding any right over another.

## 2. Shape

```text
  adhithyan15/coding-adventures  (the monorepo, public; where work happens)
        │  owner-signed release tag  typescript/<dir>/v<version>  (VER31 §9.1)
        │
        │  pulled BY each release repository; the monorepo pushes nothing
        ▼
  coding-adventures-dev/directed-graph-contracts        ──▶ npm @coding-adventures/directed-graph-contracts
  coding-adventures-dev/directed-graph-adjacency-implementation ──▶ npm @coding-adventures/directed-graph-adjacency-implementation
  coding-adventures-dev/cli-builder-…-implementation    ──▶ npm @coding-adventures/cli-builder-…
  …  one repository per published package, one package per repository
```

A release repository holds:

- a **self-contained copy** of its package at one monorepo commit: the package's sources with every
  first-party dependency **inlined** (VER31d §4.3), its tests and test program, its evidence
  (`assurance_report.json`, `ASSURANCE.md`, benchmark and coverage manifests), `README.md`,
  `CHANGELOG.d/`, `LICENSE`;
- an **export manifest**, `release.json`: the monorepo commit, the signed tag, and the SHA-256 of
  every file copied, with where in the monorepo it came from;
- its own `.github/workflows/`, written once from a reviewed template and changed only by the owner;
- its own pinned copy of the release signers (`allowed_signers`), changed only by an owner-signed
  commit.

## 3. How a release moves

1. The owner tags the monorepo with a hardware-key-signed tag (VER31 §9.1).
2. In the release repository, the owner starts the **import** workflow by hand
   (`workflow_dispatch`, inputs: tag name). It:
   - fetches the public monorepo at that tag (no credential: the monorepo is public);
   - verifies the tag's signature against **the release repository's own** `allowed_signers`, not
     the monorepo's copy;
   - verifies the tagged commit is on the monorepo's `main` (first-parent);
   - runs the reviewed export, which copies the package and inlines its first-party
     dependencies **from the same commit**, and writes `release.json`;
   - uploads the export and its manifest as workflow artifacts from a job with read-only
     repository permissions.
3. The owner opens a pull request in the release repository with a signed import commit.
   A required check uses the reviewed workflow, judge, policy and signer roots pinned
   from the protected base. The pull request supplies the candidate export and has no
   authority over that required check. Its checks run inside the release repository:
   - rebuild from the copied sources and run the copied tests and test program; the per-file
     95/95 coverage guard, property, fuzz, fault and solver tests (VER31d F2, F5) must pass;
   - the runtime capability checker (VER31d §5) on the copied test program, and the
     independent VER35d handoff for the exact candidate and shipped closure;
   - the release gate (VER31, as amended by VER31d) on the copied package using a trusted
     judge outside the candidate build job;
   - independently retrieve the reference verdict and artifact digest from the trusted
     monorepo judge for the pinned signed tag object and source commit. Authenticate its
     provenance. The artifact built here must match those judged bytes. A candidate-supplied
     digest or an artifact identified only by a tag name cannot serve as the reference;
   - the import diff contains no change outside the export (no workflow, signer or settings file).
4. The owner reviews and merges the pull request. Merging requires the owner's approval and a
   signed commit.
5. After the import merges, the owner signs the protected publication tag in the release
   repository for the approved import commit. Only that repository's protected publication
   tags can deploy to its `release` environment. The owner is the required reviewer, with
   administrator bypass disabled. The release workflow and its attestation bind the exact
   import commit, upstream signed tag object and source commit, package name and version,
   trusted judge result, and tarball SHA-256 and length. Build, judge, attest and publish
   are separate jobs under
   [VER31 §7](VER31-tiered-release-standard.md#7-the-gate). The build runs without publishing
   credentials. The judge checks the exact export, evidence, artifact and independent
   qualification in a fresh job. The attestation job binds the judged bytes to their provenance.
   After approval in the `release` environment, the publisher verifies that digest and uploads
   the attested tarball with npm trusted publishing. The publisher registration pins the
   release repository, reviewed publish workflow and `release` environment. Attestation
   verification also checks the protected publication ref and approved import commit.
   The publisher executes only the reviewed publication tooling. The owner verifies and
   publishes the first version by hand under
   [VER31 §9.3](VER31-tiered-release-standard.md#93-trusted-publishing-and-the-first-version).

## 4. Isolation: what each compromise can and cannot reach

Every row is a requirement. A row that cannot be met blocks the first release.

| # | Rule | Why |
|---|---|---|
| I1 | Each npm package names **exactly one** trusted publisher: its own release repository, workflow `publish.yml` and environment `release`. No npm token exists for any package. | Publishing authority lives in one place per package. |
| I2 | No credential is shared between release repositories. A release repository holds no token, deploy key or secret that works on another repository or package. The monorepo is public, so importing needs no credential at all. | A compromised repository has nothing to use elsewhere. |
| I3 | **The monorepo pushes nothing.** No token, GitHub App or workflow in the monorepo can write to any release repository. Release repositories pull. | Otherwise the monorepo's credential is the master key this spec removes. |
| I4 | No GitHub App or person other than the owner has write access to more than one release repository. The owner's credentials stay outside agent hosts and workflows. The owner performs dispatch and approval using their own account. The Claude GitHub App is not installed on release repositories. | One installation must stay scoped to its package. |
| I5 | A package's inlined dependencies are copied **from the monorepo at the signed tag**, never from another release repository. | Compromising `directed-graph`'s release repository cannot change what `cli-builder` ships. |
| I6 | Each release repository verifies the tag against **its own** pinned signers. | A compromised monorepo cannot add a signing key and tag a release. |
| I7 | Protect `main` and publication tags, require owner approval and signed commits, disable force-push, deletion and bypass, and keep the required import check on the protected base. Actions cannot approve pull requests. | A candidate or workflow token cannot approve an import or choose a publication ref. |
| I8 | Workflows pin actions by commit SHA, default to `permissions: {}`, keep `contents: write` out of every job, and restrict `id-token: write` to the attestation and guarded publish jobs. The import and candidate jobs use read-only repository access. Workflows use no `pull_request_target` trigger. | Narrows what a malicious pull request can reach. |
| I9 | The release repository rebuilds and re-tests; it never publishes an artifact built elsewhere, and its artifact must equal the monorepo gate's (§3 step 3). | A compromised monorepo build cannot slip bytes through. |
| I10 | Organization settings: two-factor authentication required for every member; base permission "no permission"; members cannot create repositories; the domain verified (done). | Organization defaults cannot widen access. |

What remains, stated plainly:

- **The monorepo's content.** A malicious change merged into the monorepo and then signed by the
  owner flows into every release that imports it. The defences are the owner's signature on each
  tag (I6), the owner's review of each import pull request (§3 step 4), and the release
  repository's own tests and checks (I9). This spec makes a compromise of **one release repository**
  contained; it does not make a bad source change harmless.
- **The owner's accounts.** Whoever holds the owner's GitHub and npm accounts and hardware keys can
  publish anything. That is protected by the account-security steps (security keys, no SMS, a
  separate login address), not by this spec.
- **An implementation fix re-releases few repositories.** Libraries inline contracts, never
  implementations (VER31d §3.1), so fixing `directed-graph-adjacency-implementation` re-releases
  that repository and the `*-composition` repositories that wire it in, and no library.
- **Inlining duplicates code.** A change to `directed-graph-contracts` means a new import in every release
  repository that inlines it. That cost is the price of I5 and is accepted.

## 5. Order of work (nothing here runs before the owner says so)

1. This spec, owner review.
2. Implement the verified export, inlining and artifact checks under the staged
   [VER31f design](https://github.com/adhithyan15/coding-adventures/blob/22255ac5a15e0dda568b5aa9b6461e67e3215d9c/code/specs/VER31f-inlined-first-party-dependencies.md).
   Verify the path and dependency closure and reject a changed export or artifact.
3. Commit and test reviewed workflow templates for read-only import, judging, attestation and
   publication. Prove the import cannot edit workflows or signer configuration, and the publisher
   refuses an artifact with missing approval or a different digest.
4. **Owner step:** create the first release repository in `coding-adventures-dev`, apply §4's
   settings, and install the templates. Claude does not create repositories.
5. A dry run of §3 for `directed-graph-contracts` with publishing disabled.
6. **Owner step:** the first publication by hand, then register the trusted publisher.

## 6. Open questions for the owner

- **Q1.** Repository names equal package names (`directed-graph-contracts`), or a prefix such as
  `release-directed-graph-contracts`?
- **Q2.** Should the import also run on a schedule to *report* (never merge) when the monorepo has a
  newer signed tag?
- **Q3.** Should test kits get release repositories too (VER31d Q2 publishes them)? This spec
  assumes yes.

## 7. Change record

- r1, 2026-12-26: first draft.
- r2: keep import read-only, preserve job separation, and bind each protected publication ref to the approved import and authenticated artifact evidence.

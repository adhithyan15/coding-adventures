# Native Go resolver CI fixture verification

Status: local source and complete-tree gates passed independent final
exact-tree review at `d9ad1914a8f453231b6b4eee81ad73ca18e5d68b`;
P0 integration passed in a disposable merge. CI-S19/security, warehouse
remote and preflight remain pending.
This receipt claims no PR, hosted CI, native Windows run or release.

## Exact source and negative control

The branch `warehouse/go-native-resolver-fixture-current-main` starts at
`main@6d70e0b51302712dac35dd299bb7c39e1af35771`. Its workflow is
`89d201535204f788bac70dba3d4a2f4b69f24881`, registry is
`8e8d6a347ed9eac8977355107926d1159d792c82`, and original native
resolver fixture test is `52d19df979e802347ce50c4474508a46387a8e1a`.
The staged change adds exactly nine test-only `false` assignments: the three
Java/Kotlin/Dart `_OUTPUT` values in the detect guard and three `_REQUIRED`
values in each of the two rollup environments. Workflow, registry, test
predicates and rejection cases are unchanged. The source-only disposable
commit `775a1c2a38df12dfb20865f82f77207909be169a` has reviewed staged
tree `b6fe8b2c7f3bd2b09dc937c95d2273254c819f24` and exact spec parent
`b049052ea916cadfed7ccb299a8de112ca3269ef`.

On untouched main, the direct test ran six methods with seven failing
subtests (log SHA-256
`b8e675c3494f3c8ef20dab0a206c556667e6f631795d40d97e9d6f32f92fe322`),
including Bash's `BUILD_TOOL_JAVA_REQUIRED` unbound-variable failure. The
corrected test passed 6/6 in the complete checkout (log
`464089fb4b797cc01a28521848a7b7caa4a91fd6bd7827b8ee8711468c1eef96`).
Existing missing, null, non-Boolean, mismatched and selected-native-failure
cases still execute and reject through the same assertions. Adjacent
full-tree CI gate registry tests passed 22/22 (log
`60beb7c818f4b92600e0f8f915012c81c6a777c7ae263b8e8b603fa4a8275ea1`),
and metadata consumer split tests passed 19/19 (log
`2816c2409e6a7cd730011acdbd236120eec2b3293b2ddff5cedffba152a6f37e`).

## Repository gates and release boundary

On the complete source tree, CI-S20 passed with 665 shard directories and
only inherited stale warnings (log
`b624e5183f22c13239d2f1bbfa9f9a3c33ae7960c4350b447902174715767bb0`).
The compiled global document-shard check passed with an empty log
`e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855`.
The build-tool boundary sync check passed (log
`7f18a34b5c9d08e960c83ae7549337658462b4f76bb466d8da2390c37988a734`).
The whole human-language-data TypeScript build has inherited paint-vm type
errors (log `ef62ef857c7cb1b7494b036cf2657842cc6f48212a0ae8e20de90e6e48b2c831`);
its emitted document CLI was the binary used for the global check.

The exact branch still inherits the engram-docs comment-only corpus detector
failure: the corpus suite ran 3/4 with one known false positive (log
`e0f5e620b02c82ec50f39b82427bd3cd6e5a02a349b2ec65453f5c444759b7a1`).
The disposable P0 integration commit
`fa4e0abb41996c654f8e6928e09ec1e9ff7a30a3` has parents the source
simulation and independently reviewed corpus fix
`62a4ae10442c7fea45c9475d327f90254108954f`; tree
`40a1749ec1f79d01af6aba29732594cb965e4481` and detector blob
`cc10f62d07941c185281ed1243b141726aa50d5e` match the fix. Its
corpus suite passed 6/6 (log
`06cefa85715d79706ea20f5d0bb2fe4a784ac69a84e34502ac854ef987c2f461`).
Integration evidence is never an exact-branch corpus pass.

The normal validated nonshallow source-only plan used `-diff-base origin/main`,
`-validate-build-files`, `-detect-languages`, and `-emit-plan` without cache
fallback or orphan errors. It found 6,539 packages, zero changed and 62
affected. `go-build-tool-native-resolver` and `contracts-adj-stdlib` were the
only true flags among 33 special jobs (log/JSON SHA-256
`1b652ce5a18e701f009507400dd5ec549199e89b97a86a1a83c912364ad6b95a`/
`672b20cccb45a5cd4b75d938f2501e14e7db528ae221367692db860e25d88fdc`).
The source-only P0 integration plan also found 6,539 packages, zero changed
and 62 affected, with the same two special flags; the comment-only corpus
detector fix did not select `human-language-corpus` (log/JSON SHA-256
`9f44ba82d812526a30ce4329467494dfef05579ab0a9aa3b4fed83b48b3c5c1f`/
`672b20cccb45a5cd4b75d938f2501e14e7db528ae221367692db860e25d88fdc`).
The receipt-inclusive disposable commit
`6ccaad8a960af11a61f7a3dbf374eb45cb275445` has the exact spec parent
and precursor receipt tree `5ef884139b5de7d3b31f7b972bd13ef7da66d283`.
Its validated normal plan (log/JSON SHA-256
`6b01fb1f1c190a14911f63a6f2475f626df9b81c0eac3e6a87d802973194d927`/
`672b20cccb45a5cd4b75d938f2501e14e7db528ae221367692db860e25d88fdc`)
keeps 6,539/0/62 and exactly the same two true special jobs. Its disposable
P0 combination `b3bba3b55865b8c319267bfc2bad56e337808405` has tree
`95bd9e5ae0df68ab4b88dcd010ca0647662de13e`; the combined normal plan
(log/JSON `9036758c283001723719acc903637b919931b7ff7e049f76ed53dd1acd972118`/
`672b20cccb45a5cd4b75d938f2501e14e7db528ae221367692db860e25d88fdc`)
also has the same counts and flags, with no fallback or orphan error. The
subsequent receipt-only accounting is outside package inputs; its final
selection is checked separately before commit. Local Linux tests do
not establish native Windows or SAT/SMT results. The exact branch's corpus
failure holds PR/release until the P0 fix merges; a formal queue request
may truthfully name `after: warehouse/corpus-comment-only-main` once the
exact-head security, remote and preflight gates pass.

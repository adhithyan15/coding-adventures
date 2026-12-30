# Python Graph articulation points — bounded verification

## Source and scope

This warehouse branch starts at
`main@cd25f1c959038d253d99e8a5962073ce7cfae4cd`. Source pins are
`graph.py@1fb04c6d`, `algorithms.py@15761443`,
`__init__.py@36854d5f`, `BUILD@07cfaedf`,
`BUILD_windows@52d4486a`, and monolithic
`CHANGELOG.md@c2f174ab`. The spec-first commit
`76c0f90065b1b7a050a78d2c8e84015a59104cbe` precedes the
independently reviewed, separate byte-exact changelog migration
`3a1abdcfac3389962894aa7e36b79f7e9ba3588c`. Its CLI-rendered
ignored view and tracked parent bytes both have SHA-256
`e4b23ba24d8113160639ddd3d19004f9d1a026d7994c137263d56033f5964493`.
The feature adds only an isolated articulation module and export, a
separate test/BUILD lane, an offline wheel consumer, README and rank-40
changelog shard. It leaves `graph.py` and `algorithms.py` unchanged.
The complete tested source simulation
`79f4ebf5b69e5caf635f8ba2cfebea58815580bc` has tree
`5628dedd9cd443dd43e90851beff8fe1b7f9b520`.

## Executed package evidence

- Ordinary Python graph `BUILD` passed 165 existing TAP cases and all
  seven new unittest cases (log SHA-256
  `0bde2f7e9371946d4db99d66821b36c84249917af0b7cba2585bf22a986ec2a7`).
  A separate coverage run over both scripts reported 96% total
  statements and 100% for `articulation.py` (test/report log SHA-256
  `f78c73afcea40eba758addc9824dab38dcf8506c180decd3298b7758aba8fdb4` /
  `02361e2e0e43053b3117ac38ec79c89c84f887fbc4076de5633acb800a28eb72`).
- A test-owned unordered edge set computes the component count before
  and after each vertex deletion without using production low links or
  Graph neighbor reads. It covers all 1,024 simple-edge masks over five
  nodes, two node-registration orders and both representations (4,096
  graph states); 128 deterministic persistent 24-step node/edge
  histories per representation; and a separate selectable 256-seed ×
  16-byte persistent action corpus per representation, checked after
  each step with seed/step diagnostics. Fabricated skipped, extra and
  stale outputs are rejected through the same acceptance predicate.
  Direct tests cover `None`, distinct equal-`repr` hashable objects,
  zero-weight edges, loops, isolates, deletion/re-add, immutable
  results and nonmutation. A 12,000-edge list path checks depth.
- A controlled root-rule source mutant changed `children > 1` to
  `children > 0`. The same suite rejected it in direct, finite,
  replay, byte and deep checks (mutant log SHA-256
  `77919ac461d54e828882c9641229b47822945e42c1707fc28e4aeb6b29934ae2`);
  the tested source was restored byte-for-byte.
- Ruff check and format passed on the package (log SHA-256
  `09b7b51034d4a9877c651e2963ce9e200973b5e67744602727ed9e5dd970f594` /
  `20c4665c000540ab8515bd949c3c4b3fdb707c2f4a7faf10eaa9030891b09f71`).
  Strict MyPy passed the changed module, export and new tests (log
  SHA-256 `8228fcc5ce46d42d01caf3cd941f4e9c5f2bcc372bb5b147a2f0572d2dd675a8`).
  Whole-package strict MyPy did not pass: unchanged `test_graph.py`
  and test-bootstrap sources report existing annotation/ignore errors
  under the installed MyPy 2.5.0 (log SHA-256
  `6607ed8c5d5376d16ef6cede7c03cd52a8510e1456704ef27ff5d0b7691ca6b8`).
- The package-owned script built a wheel without isolation, installed
  it noneditably with `--no-index --no-deps` in a fresh venv, and ran
  an external `python -I` consumer outside the source tree. It checked
  the imported package path is under that venv and exercised both
  representations, `None`, equal-display distinct labels, zero,
  loops and removal (consumer log SHA-256
  `9fd3dccbbac3646bbc546d33eb2d54e0ccc020a4f8151cb79f1bd04cc4a8f6cb`).

## Global checks, plans and release boundary

Compiled scoped/global doc-shard checks passed with empty logs
(SHA-256 `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855`).
CI-S20 found no new violation, with inherited stale warnings only
(log SHA-256 `dacbc68a29739f3adf9c5381d13d7ea3853b0ec54f5099f2ad5ee39b5f643f47`).
Source-boundary and nonexecuting build-tool corpus checks passed
(log SHA-256 `7f18a34b5c9d08e960c83ae7549337658462b4f76bb466d8da2390c37988a734` /
`7f97a48e62c097445530cbd7224f73e7e7a055553ff97fac28a0bcd60db27ca5`).
The exact stack's human-language corpus guard inherits one failure in
four tests from engram-docs' comment-only mention (log SHA-256
`5b255d6e2cedf5e3c109be19550427db06deb9e27e7da3651c27367344a95424`).
A disposable clean merge of source `79f4ebf5` with independently
reviewed classifier `62a4ae10` produced
`e3460aacdd16b530c78b743a93adfdc4b8d22f47`, tree
`f0596a75487785193b3e22f18293787b43afd514`. The feature and
classifier blobs equal their respective parents; corpus passed 6/6
(log SHA-256 `ffb03fc1ccfaee2fcfc96b054c6203c4260c876cca2e7210f2f8c2715fa1a218`).
That is integration evidence only, not an exact-stack pass or merge.

Normal validated feature-only planning against migration parent
`3a1abdcf` found 6,538 packages, one changed and 206 affected, with
only Windows recipes true among 33 special jobs; orphan checks passed
(log/JSON SHA-256
`838256ca9dd5cef78cf8017b4dfeccb6c6231bda60ef87e8dea448cce0caece3` /
`98baa8b9c92840784a543f0c991bc14dc6414cb421937917e66635e8aeb96e71`).
Normal combined planning against still-current `main@cd25f1c9`
found 6,538 packages, two changed and 214 affected, with only Windows
recipes and human corpus true, orphan OK (log/JSON SHA-256
`5902a5caa37f8d66ecffed0de578f1367cf9698bac0d352467a9ad27fddaa547` /
`1c565ddb6b260c09f1e0753c50805e8f52e2234a0ba4f15322cc3d290fd7cf0e`).
These planner selections are not executed Windows BUILD results.

The receipt-inclusive disposable simulation
`78237327b560cb60a390410713bbba25234af7be` has exact tested
source parent `79f4ebf5` and tree
`ac52664f32a9c549e0ad89993b597d0d966b3e36`; only this receipt
differs from the tested source tree. Its normal validated feature rerun
kept 6,538/one changed/206 affected and only Windows recipes true,
orphan OK (log/JSON SHA-256
`c2223a502c700bcb0ff1697cba2b155e94149a6fdaec515ab95360e4c5aa5ef2` /
`98baa8b9c92840784a543f0c991bc14dc6414cb421937917e66635e8aeb96e71`).
The fresh-main merge tree is clean and equals that receipt tree. Its
normal validated combined plan kept 6,538/two changed/214 affected,
Windows recipes plus human corpus true and all other special jobs
false, orphan OK (log/JSON SHA-256
`a6d0d57a0bdbcedaecb77be0a27ce70f09d208dfce42a7b4b777d841469fc41f` /
`1c565ddb6b260c09f1e0753c50805e8f52e2234a0ba4f15322cc3d290fd7cf0e`).

`BUILD_windows` contains the matching recipe but no native Windows run
occurred. A finite vertex-deletion connectivity SAT encoding is
feasible, but no solver run or certificate is claimed. Independent
correctness/security review passed at exact staged tree
`ba0bc92ad1f5c75d09e74179c5997a325cfd7789`, warehouse-only.
Exact implementation commit `2c389e9aaaa785a69efc54352f68ac98b5b2e340`
passed CI-S19/security review: the full history scan had only eight
generated Codex author/committer mail hits (log SHA-256
`1a0a211caa5e869910ae6757460ef608a1a0775397b4eccaa2c6770e9ce49530`);
private, trigger and open-PR gates passed. One-time reviewed warehouse
upload succeeded, and an independent fresh ls-remote/fetch verified
that exact commit, tree `ba32c65803dbdad4dcaee73ee4b7b3bdba930131`,
source/test blobs and trailers with no remote/local diff. The durable
backlog pin and its docs-only normal plan are recorded separately. PR,
hosted CI, merge and any second queue request are held for the P0
corpus release sequence; the Python bridges export overlap also
requires a future restack.

The docs-only disposable simulation
`b43369df500e444559ccb244d077f04e0a778d01` has exact
implementation parent `2c389e9aaaa785a69efc54352f68ac98b5b2e340`
and staged metadata tree `76f754a582d07003f17add5c108ffa45fba7ed8e`.
Its normal validated plan discovered 6,538 packages, no package files
changed, all 33 special jobs false and orphan checks OK (log/JSON
SHA-256 `f8f0a1b12b289457e3fa6c4f75502ae02a6acd75b339040f25f940d0ea326f90` /
`161708b94fbd13128809579f3c7e04b1fc2843535fa3e5fa1eac8b2de4d84172`).
This is planner evidence, not a package BUILD run.
Independent docs-only review passed at exact staged tree
`63083dc26b9dc9c8f03758d6c15a7b53b8d7005a`.
Metadata CI-S19/security scan, warehouse upload and final fresh remote
verification remain pending.

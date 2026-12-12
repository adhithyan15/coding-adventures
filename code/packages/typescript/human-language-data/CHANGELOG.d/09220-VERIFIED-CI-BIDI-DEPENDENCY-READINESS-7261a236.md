### Verified: CI bidi dependency readiness

The Books workflow already installs `texlive-lang-arabic` in its bounded APT
transaction. Its preflight now requires installed base/Arabic/XeTeX packages,
logs their versions, checks that TeX assets are readable regular files, and
requires the resolved `bidi.sty` to belong to the distribution's Arabic package.
The existing real bilingual layout test is explicitly named in the workflow
and retains its unchanged warning checks. No extra CI job or runtime dependency
was added.

Local repair evidence: Debian `texlive-lang-arabic` version `2024.20250309-1`
matches the installed TeX base; its bidi 25.2.2 passes all five native TeX
policy/layout tests and nine isolation controls. The actual Arabic book now
compiles under the unchanged sandbox. A newer upstream bidi 26.01.08 had
reproduced an undefined `UseMathForPositioningText` macro with the older base,
which is why CI uses coherent distribution packages and the real fixture.
Hosted execution remains deferred while CI is backlogged.

The actual workflow preflight body passes a controlled installed-package
case and refuses missing/config-files/unmanaged/nonfile cases. The 11 action
identity guard tests pass; the Arabic book retains zero warnings in all six
baseline categories. No package-version equality across separately updated
Debian source packages is assumed; the real bilingual fixture checks runtime
compatibility.

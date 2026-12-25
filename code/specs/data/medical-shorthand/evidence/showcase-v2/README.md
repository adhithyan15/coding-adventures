# MYCIN v2 end-to-end showcase

Open **index.html** from the downloaded archive for a standalone recorded
walkthrough. It requires no server, scripts, numerical libraries or network.
The [presenter guide](WALKTHROUGH.md) includes commands to rerun actual inference
and CPU reasoning using an explicitly selected local environment and binaries.

This fresh execution uses the exact saved v2 reader: three neural calls, a
supplied typed answer, an existing CAS rulebook update and five cold stdlib
replays with zero neural calls. Exact source spans, raw/grounded frames,
actual emitted ADJ, CPU questions, all reports and CAS objects are retained.
The two supplemental uncertainty/query controls are recorded predictions from
the earlier completed experiment, separately labeled, not new showcase calls.

The HTML route passed six mobile/tablet/desktop theme checks (320/768/1280px),
keyboard expansion, all audit panels expanded, 200% zoom and no remote requests.
Screenshots were visually inspected. Browser automation is existing test tooling,
not an application dependency; the reader still requires local NumPy for new
inference. Native executables are not bundled. Saved replay pins their exact
Linux hashes; the producer's socket-denied cold replay is Linux-specific.
The static viewer can be shown on a Mac without running that Linux harness.

Synthetic controls and unreviewed draft clinical rules do not establish medical
accuracy. Scores are uncalibrated and treatment constraints illustrative. Profiles
and typed answers are supplied inputs. Updating a rule demonstrates localized
recomputation, not clinical correctness of the replacement. The socket filter
is an observed offline control, not complete OS confinement. Source capability
profiles and transitive analysis gaps remain explicit in RUN.json.

Original training results and archives remain unchanged under ../layout-repair-v2/.
Downloadable showcase identity is in ARCHIVE.json; INVENTORY.json binds all
showcase payloads except itself and the final archive receipt. Python bytecode
caches are excluded; all 89 frozen runtime source/assets and 14 clinical assets
are pinned to the already verified source archives.

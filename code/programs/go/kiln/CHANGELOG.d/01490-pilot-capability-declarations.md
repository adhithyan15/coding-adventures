`required_capabilities.json` now declares what the pilot commands already do
(#22955): the removal of the `--summary` and `--report` paths of `kiln pilot
gate` and of the `--report` path of `kiln pilot run`, and the creating, writing
and removal of the `.kiln-report-*` temporary file beside `--report`. No
behaviour changed. The owner's approval is by pull request review, since Spec
13's signed approval is not yet enforced before publishing.

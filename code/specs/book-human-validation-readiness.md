# Books: exact-form human-review readiness

Issue: #20448. Extends HL15's human-validation queue and HL16's independent
human evidence requirement. This changes dispatch eligibility, not the meaning
of a human review or any assessment, language or learner pass threshold.

## Structural evidence

The production mock-status reader reports every declared form's stable mock
ID, structural completeness and unmet prerequisites. Completeness requires
the exact form's distinct learner paper, rubric, answer key and valid structure
manifest, a task-shape inventory and satisfied book-teaching prerequisites.
Include additional declared forms beyond the policy minimum.

Aggregate counts and a list truncated to the minimum missing mocks cannot
prove that a particular form is ready. A missing status or per-form observation
means unmeasured, never ready. Preserve structural validation errors and the
containment/regular-file checks on evidence reads.

## Queue behavior

For each contracted track, join missing human-evidence mock IDs to exact form
observations through the requested ceiling. Include earlier rungs even when
the corpus has progressed further: an eligible pre-A1 form can be reviewed
without waiting for an unfinished B2 form.

- A ready human-validation item names only complete, prerequisite-ready forms.
- A blocked item retains the other form IDs and their concrete blockers.
- Mixed readiness produces separate ready and blocked portions; neither
  portion disappears or prevents the other from being represented.
- Keep the earliest ready rung and earliest blocked rung per track in the
  enumerable queue, following the existing per-family frontier. Projection
  still counts all missing human-evidence artifacts.
- The ready item retains `human-validation/<track>/<level>`; a blocked portion
  adds `/blocked`. Both expose `mockIds` for exact dispatch.
- An absent human-status report or missing required rung observation prevents
  a structurally finished track from being counted done. Represent missing
  measurement as blocked status work without inventing human results.

Apply these rules to both track-construction branches. Keep qualified language
review, pilot design, learner execution and analysis distinct; an eligible
form is an input to those processes, not evidence that any occurred.

## Acceptance

Exercise the actual producer and planner with no complete forms, mixed
ready/blocked forms, all-ready forms, extra declared forms, missing per-form
measurement, unmet teaching prerequisites and unknown human-status coverage.
Include lower-rung eligible forms beside later blocked work and both track
branches. Assert exact IDs, blockers, counts and unique item IDs.

The real C2 CLI must dispatch no human-review item whose named forms are
incomplete. Retain visible human debt and the full-mock/human evidence
projection; do not turn blocked work into a zero or a pass.

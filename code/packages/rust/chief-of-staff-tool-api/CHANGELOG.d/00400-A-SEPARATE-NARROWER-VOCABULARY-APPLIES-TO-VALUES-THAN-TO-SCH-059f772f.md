- A separate, narrower vocabulary applies to values than to schema properties.
  A schema property named `agent` is a tool asking the caller to name one; a
  key named `agent` inside an opaque blob is usually the blob's own identity --
  `agent` is a first-class frontmatter key in this repo's SKILL.md manifest
  format, so treating them alike would have made `skill.install` unable to
  accept any real manifest. `host_id`/`hostname` are excluded for the same
  reason: in a job spec they name a machine.

# Fail the run when a fixture cannot be read

On Node 22 a throwing `node:test` `describe` callback is reported `not ok` but
counts `fail 0` and exits 0, so a missing or broken fixture read inside one
could silently drop its tests (#22723). The fixtures the conformance, chunk,
corpus, lane-follow-up and review-fix tests need while defining their groups are
now loaded at module top level, where a throw fails the file. Test names, counts
and assertions are unchanged.

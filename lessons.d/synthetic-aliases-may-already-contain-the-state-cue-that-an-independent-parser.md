---
category: Testing & coverage
---

# Synthetic aliases may already contain the state cue that an independent parser strips

The layout-repair renderer's independent finished-text checker initially treated
`No Clear Source` as an added denial cue followed by an unknown alias. The catalog
actually defines the full phrase as an observed unknown-source value. The first
3,000-row smoke check rejected it before any corpus was generated or trained.

Recognize complete registered aliases before stripping added state prefixes;
after stripping a wrapper, require a unique literal catalog meaning. Keep
observed negative/unknown values distinct from denial. Test canonical, denial,
uncertainty and question renderings of every alias, including aliases whose
first word looks like a state cue. Pass a precomputed alias index explicitly so
independent checks stay cheap enough for every row of a large corpus.

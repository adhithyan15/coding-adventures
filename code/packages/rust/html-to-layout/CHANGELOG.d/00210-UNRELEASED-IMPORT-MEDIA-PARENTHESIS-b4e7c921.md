## Unreleased

- A conditional `@import` with a media feature, such as `@import "a.css" screen and (min-width: 200px)`, lost the closing parenthesis of its query. Under the stricter media-query reader the truncated query was false, so the imported sheet was never fetched. Only the parenthesis that closes `url(` is now dropped.

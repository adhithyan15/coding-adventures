### Fixed — roster review findings: bounded payload check, stricter payload and shorthand props (#23294)

The payload check is two set lookups a prop (it compared every prop with
every parameter of every referenced emit). Payload props come from the first
`onClick` / `onTap` only and may not be `emit:` values. `slot:` on `Text` and
`Image`, and `src:` on `Image`, are refused with the prop to write.
`state-when-*` needs a part name. Unknown slot and emit and stray `For` / `If`
prop reports are cut to size and share the report cap, whose summary carries
the kind that was cut. Suggestions escape the candidate.

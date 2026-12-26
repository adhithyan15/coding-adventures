### Fixed — node tags and prop names resolve against a closed roster (#23294)

`Text ( contnet: title )` dropped the value, `Txet` and `Colum [ … ]`
compiled, and `content: selected-Index` matched the slot `selected-index`.
All are now errors (`UnknownProp`, `UnknownPrimitive`, `UnboundName`), with
the nearest valid name suggested. The roster is `NODE_ROSTER`, quoted and
pinned by UI29 §2.5. New: `compile_with_components`,
`validate_with_components` (sibling components mounted by bare name) and
`did_you_mean`.

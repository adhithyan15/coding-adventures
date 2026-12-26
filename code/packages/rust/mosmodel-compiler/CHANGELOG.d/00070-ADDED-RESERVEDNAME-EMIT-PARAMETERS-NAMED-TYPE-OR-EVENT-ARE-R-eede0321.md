### Added — `ReservedName`: emit parameters named `type` or `event` are refused

`validate` now refuses an emit parameter named in the new public
`RESERVED_EMIT_PARAM_NAMES` (`type`, `event`, `__proto__`): keys the
dispatched event object owns. The web backends dispatch `{ type, <params> }`,
so `emit onSave ( type : text )` let a Web Component text field send
`{type:'save',type:<typed text>}`, and the user's text chose which action the
host received; the native runtime envelope carries `"event"` the same way.
`__proto__` is not a grammar identifier today and is listed as defence in
depth.

Names are judged as backends emit them, camel-cased: the grammar admits
`Type`, which every backend spells `type`, so it is refused too. The same rule
closes two silent overwrites: two parameters of one emit (`my-type`,
`myType`) or two slots (`cell-value`, `cellValue`) that camel-case to one key
are now `DuplicateName`. All 119 `.mil` files in the repo still compile
(UI13 §6). Found by the security review of the Web Component text-field
payload fix.


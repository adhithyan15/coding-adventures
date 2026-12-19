---
category: Testing & coverage
---

# A patch on someone else's object breaks when the owner changes, far from the patch

`fs-adapter`'s tests needed `expect(p).rejects.toThrow(...)` before
test-bootstrap had it, so they added it themselves:
`Expectation.prototype.rejects = function ...`. Months later test-bootstrap
shipped `rejects` as a getter. The assignment then threw
`Cannot set property rejects of #<Expectation> which has only a getter`,
and every package that loaded `fs-adapter`'s test setup went red on main
(fixed in #21865). Nothing in test-bootstrap's own change could have shown
the breakage: the patch lived in another package.

The same shape was still on main in other places: tests writing
`Object.defineProperty(Asn1Element.prototype, "tag", ...)`, src code
assigning `PortableScore.prototype.toJson`, Perl tests doing
`local *Other::Module::sub = sub {...}`, Python tests setting
`other_module.MAX_FILES = 1`, Go tests reassigning package-level function
variables.

What to do instead:

- Missing matcher or helper: add it to the framework that owns it, or
  write a standalone function (`expectRejects(promise, matcher)`).
- Need a fake clock, filesystem, env or component: inject it through a
  parameter and pass a fake or an `fn()` spy. If there is no seam, add one.
- Need a test-only behaviour (timeout, capture strategy): make it an
  option with a production default, not a package variable to flip.
- If you own the object, freeze it (`Object.freeze` on prototypes and
  exported singletons) so a patch fails at the patch site.

CI-S16 and `code/scripts/monkey_patch_policy.py` now enforce this with a
shrink-only count ratchet in every language.

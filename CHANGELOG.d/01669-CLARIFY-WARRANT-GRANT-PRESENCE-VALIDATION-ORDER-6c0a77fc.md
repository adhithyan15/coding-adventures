### Clarify Warrant grant presence validation order

- Specify all outer grant presence checks before request validation, followed by paired request-field presence and value checks in the existing order.
- Add three defensive exact-instance examples with literal expected/candidate denial fields; preserve public constructors and the section 8 wire rules.
- Specification only: no helper implementation or executed test, codec, transport or provider qualification.

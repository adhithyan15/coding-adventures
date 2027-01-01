- Add a snapshot membersOf query to TypeScript DisjointSet. It validates the
  key at call time, returns constructor-ordered members in a frozen detached
  array, and remains stable across later unions.
- Add independent partition histories, mutation replay, edge-key and
  wrong-answer controls for the new query.

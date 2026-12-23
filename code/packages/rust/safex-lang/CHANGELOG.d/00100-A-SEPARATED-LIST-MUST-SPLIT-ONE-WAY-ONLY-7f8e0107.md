## A separated list must split one way only

- **Breaking.** A separated list in which a text matching the separator can
  reach into an item, or in which one text has two readings, is now error
  `SFX-AMBIG-004` with the text and both splits (SAFEX20 §7.5). Before, a list
  whose items could hold the separator compiled with a warning or with nothing,
  and a consumer cutting at the separator could be handed an item the list
  never held (CWE-436, CWE-20). There is no opt-out.
- The check is exact: the item and separator are written out as automata with
  the list's bounds and searched in pairs, look-arounds included. A check that
  cannot finish within the ambiguity budgets is error `SFX-LIM-007`.

## Every repetition of a hand-written list is judged

- A repetition that an earlier one had already counted as more of the same is
  now judged from its own side too. Before, lists that split two ways compiled,
  such as `any number of (("a" or ","), ","), any number of (("a" or ","),
  ","), "a" or ",", ","`, where only the second repetition stands beside the
  written list (CWE-436, CWE-20).
- **More is refused.** On 120,000 random forms, 2,495 that split one way and
  were accepted before are now refused, all with two or three repetitions;
  writing them with `separated by` avoids this (SAFEX20 §7.5).
- A second brute-force law writes the repeated body twice, over a stock that
  includes literals of two characters and a choice of literals.

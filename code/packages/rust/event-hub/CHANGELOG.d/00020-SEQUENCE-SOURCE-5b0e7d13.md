### Changed

- Sequence numbers come from an injected `SeqSource` (`Counter` by default);
  the hub keeps them strictly increasing whatever it says.
  `FaultySeqSource` (feature `fake`) injects each way it can be wrong.

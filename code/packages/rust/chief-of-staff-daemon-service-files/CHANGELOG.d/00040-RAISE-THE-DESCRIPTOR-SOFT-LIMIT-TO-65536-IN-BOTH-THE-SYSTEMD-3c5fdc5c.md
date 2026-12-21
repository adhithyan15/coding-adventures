- Raise the descriptor soft limit to 65536 in both the systemd unit
  (`LimitNOFILE`) and the launchd plist (`SoftResourceLimits/NumberOfFiles`).
  The supervisor holds three descriptors per agent, so the default soft
  `RLIMIT_NOFILE` of 1024 is exhausted at roughly 340 agents. D18S's capacity
  analysis puts this ahead of every limit except memory, and its failure mode
  is why it is worth raising up front: the spawn fails with a descriptor error
  naming neither the agent nor the cause, and looks like a bug in whatever was
  being launched.

## 0.1.0 - 2026-08-03


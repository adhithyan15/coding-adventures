## Review findings on brick 7

- A UI vector whose only positive expectation is a transcript is refused
  (`ErrorKind::TranscriptOnly`). Two `HostButton` vectors now also assert the
  button node.
- A transcript line may be a name plus 92 bytes; other strings keep 1024.

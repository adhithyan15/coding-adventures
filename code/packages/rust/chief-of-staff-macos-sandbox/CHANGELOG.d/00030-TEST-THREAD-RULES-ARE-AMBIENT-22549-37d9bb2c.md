- The deny-default profile test now also pins `thread:spawn` and
  `thread:message` to `ambient`: Seatbelt has no operation that withholds
  thread creation (issue 22549). The profile is unchanged.


- The relay gives back reservations that requests leave open (#22151).
  - After each `Response`, before the host sees it, the relay abandons any
    reservation the request left pending, whatever the broker reported. What
    storage will not let go of is retried before and after later requests.
  - However the relay ends (stop, exit, missed deadline, violation, bad
    frame or write failure), it notes the request in flight and makes one
    more pass, after reporting its end. Before, an early return skipped it.

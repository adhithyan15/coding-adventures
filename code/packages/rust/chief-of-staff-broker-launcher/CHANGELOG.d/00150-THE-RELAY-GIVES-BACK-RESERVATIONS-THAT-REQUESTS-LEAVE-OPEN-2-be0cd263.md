- The relay gives back reservations that requests leave open (#22151).
  - After each `Response`, before the host sees it, the relay abandons any
    reservation the request left pending, whatever the broker reported. What
    storage will not let go of is retried before and after later requests.

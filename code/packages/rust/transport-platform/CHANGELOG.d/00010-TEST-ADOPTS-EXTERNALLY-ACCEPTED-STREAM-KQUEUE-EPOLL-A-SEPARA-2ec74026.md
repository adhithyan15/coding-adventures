- Test `adopts_externally_accepted_stream` (kqueue + epoll): a separate std
  listener accepts a real loopback connection, its socket is adopted into the
  platform, and the adopted stream reads/writes correctly.

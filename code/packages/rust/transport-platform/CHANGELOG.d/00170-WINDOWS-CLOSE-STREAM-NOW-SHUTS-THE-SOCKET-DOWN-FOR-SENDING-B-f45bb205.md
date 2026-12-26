- Windows `close_stream` now shuts the socket down for sending before
  dropping it. Winsock turns `closesocket()` into an RST while an overlapped
  `WSARecv` is pending (this provider nearly always has one), and the peer
  then discards bytes it had not read yet: `websocket-runtime`'s Close echo
  arrived as `ConnectionReset`. New `close_after_write_delivers_data_then_eof`
  test on Linux and Windows.

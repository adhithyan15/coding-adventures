- Stopped half-closing the connection after writing a request (#23170).
  The client now flushes and reads with the write half open, so async Node,
  uvicorn and context-aware Go servers no longer treat it as gone and drop the
  response. Added the `Connector` and `Connection` traits, `TcpConnector`,
  `get_with` and `post_form_with`, so the transport can be injected; the new
  tests use a fake one for operation order, transport faults and a hostile
  response corpus.

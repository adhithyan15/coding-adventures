- Routed mailbox-mode worker execution through `generic-job-runtime` so the
  embeddable TCP server can use a configurable stdio process pool instead of
  owning one ad hoc child process.

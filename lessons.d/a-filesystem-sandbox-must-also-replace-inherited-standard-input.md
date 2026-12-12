---
category: Security boundaries
---

# A filesystem sandbox must also replace inherited standard input

Independent review showed that the native launcher inherited fd 0. A strict
Books fixture embedded test-owned caller input through the native PDF reader's
descriptor path even though the caller's home/filesystem were not mounted.
The unrestricted control and the original driver both reproduced the disclosure.
Pass `stdin=subprocess.DEVNULL` for every noninteractive native invocation;
environment clearing and filesystem isolation do not close inherited standard
descriptors. Reopen the owned input for the production regression so an EOF
left by the control cannot fake a refusal.

---
category: CI & GitHub Actions
---

# Copied executable artifacts need byte and mode checks

A saved binary copy had the expected bytes but lacked its executable bit. A digest comparison passed, while process creation failed with permission denied before any program ran. The saved copy had been made with a byte-only copy operation.

Validate the saved artifact itself before recording it as executable: require a regular file, compare its digest, and check the intended executable mode. Preserve the mode when copying or set a narrow mode on the owned copy explicitly. A content digest does not preserve filesystem permissions.

Keep a failed launch capture as evidence of an incomplete attempt, and give a retry a new capture name. Do not describe a failed process creation as a program run or a passing validation.

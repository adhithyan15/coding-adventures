## [Unreleased] — expose atomic composer validation (#13689)

The native adapter now publishes plain-language task-name and due-date error
slots. Invalid submissions leave the workspace and id sequence unchanged;
correcting the relevant value clears its error, while transient validation
state remains outside durable snapshots.


- Add `CommandStatus::NotDispatched` for a command that was authorized and
  recorded but sent to no device because no integration is connected (#22156).
  It is not accepted and counts as a failure.

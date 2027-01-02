module EventLoop.Messages
  ( exceptionPrefix
  , redactedValue
  , invalidValue
  , errorIdInvalidBudget
  , errorIdMaxSourcesExceeded
  , errorIdMaxHandlersExceeded
  , errorIdMaxQueueExceeded
  , errorIdIterationBudgetExceeded
  , msgInvalidBudget
  , msgMaxSourcesExceeded
  , msgMaxHandlersExceeded
  , msgMaxQueueExceeded
  , msgIterationBudgetExceeded
  ) where

exceptionPrefix :: String
exceptionPrefix = "EventLoopError"

redactedValue :: String
redactedValue = "<redacted>"

invalidValue :: String
invalidValue = "<invalid>"

errorIdInvalidBudget :: String
errorIdInvalidBudget = "EVENT_LOOP_INVALID_BUDGET"

errorIdMaxSourcesExceeded :: String
errorIdMaxSourcesExceeded = "EVENT_LOOP_MAX_SOURCES_EXCEEDED"

errorIdMaxHandlersExceeded :: String
errorIdMaxHandlersExceeded = "EVENT_LOOP_MAX_HANDLERS_EXCEEDED"

errorIdMaxQueueExceeded :: String
errorIdMaxQueueExceeded = "EVENT_LOOP_MAX_QUEUE_EXCEEDED"

errorIdIterationBudgetExceeded :: String
errorIdIterationBudgetExceeded = "EVENT_LOOP_ITERATION_BUDGET_EXCEEDED"

msgInvalidBudget :: String
msgInvalidBudget =
  "Event loop iteration budget " ++ invalidValue ++ " is outside allowed bounds."

msgMaxSourcesExceeded :: String
msgMaxSourcesExceeded =
  "Event loop source registration limit exceeded."

msgMaxHandlersExceeded :: String
msgMaxHandlersExceeded =
  "Event loop handler registration limit exceeded."

msgMaxQueueExceeded :: String
msgMaxQueueExceeded =
  "Event loop per-iteration event queue limit exceeded for " ++ redactedValue ++ "."

msgIterationBudgetExceeded :: String
msgIterationBudgetExceeded =
  "Event loop exceeded its configured finite iteration budget."

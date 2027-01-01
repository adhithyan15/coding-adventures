module MarkovChain.Messages
  ( exceptionPrefix
  , redactedValue
  , invalidValue
  , errorIdInvalidOrder
  , errorIdInvalidSmoothing
  , errorIdInvalidLength
  , errorIdInvalidDraw
  , errorIdSeedTooShort
  , errorIdUnknownState
  , errorIdNotErgodic
  , errorIdResourceLimitExceeded
  , msgInvalidOrder
  , msgInvalidSmoothing
  , msgInvalidLength
  , msgInvalidDraw
  , msgSeedTooShort
  , msgUnknownState
  , msgNotErgodic
  , msgResourceLimitExceeded
  ) where

exceptionPrefix :: String
exceptionPrefix = "MarkovError"

redactedValue :: String
redactedValue = "<redacted>"

invalidValue :: String
invalidValue = "<invalid>"

errorIdInvalidOrder :: String
errorIdInvalidOrder = "MARKOV_INVALID_ORDER"

errorIdInvalidSmoothing :: String
errorIdInvalidSmoothing = "MARKOV_INVALID_SMOOTHING"

errorIdInvalidLength :: String
errorIdInvalidLength = "MARKOV_INVALID_LENGTH"

errorIdInvalidDraw :: String
errorIdInvalidDraw = "MARKOV_INVALID_DRAW"

errorIdSeedTooShort :: String
errorIdSeedTooShort = "MARKOV_SEED_TOO_SHORT"

errorIdUnknownState :: String
errorIdUnknownState = "MARKOV_UNKNOWN_STATE"

errorIdNotErgodic :: String
errorIdNotErgodic = "MARKOV_NOT_ERGODIC"

errorIdResourceLimitExceeded :: String
errorIdResourceLimitExceeded = "MARKOV_RESOURCE_LIMIT_EXCEEDED"

msgInvalidOrder :: String
msgInvalidOrder =
  "Markov chain order " ++ invalidValue ++ " is outside allowed bounds."

msgInvalidSmoothing :: String
msgInvalidSmoothing =
  "Markov chain smoothing parameter " ++ invalidValue ++ " must be finite and within bounds."

msgInvalidLength :: String
msgInvalidLength =
  "Requested generation length " ++ invalidValue ++ " must be non-negative."

msgInvalidDraw :: String
msgInvalidDraw =
  "Injected sampling draw " ++ invalidValue ++ " must be finite and in [0, 1)."

msgSeedTooShort :: String
msgSeedTooShort =
  "Provided training sequence or seed is shorter than required by chain order."

msgUnknownState :: String
msgUnknownState =
  "Context " ++ redactedValue ++ " has no outgoing transitions."

msgNotErgodic :: String
msgNotErgodic =
  "Markov chain is not ergodic (empty, sink, reducible, periodic, or unconverged)."

msgResourceLimitExceeded :: String
msgResourceLimitExceeded =
  "Markov chain input or table exceeded configured safety limits."

module MarkovChain.Errors
  ( MarkovError(..)
  , errorCode
  , errorMessage
  ) where

import Control.Exception (Exception(..))
import MarkovChain.Messages
  ( errorIdInvalidDraw
  , errorIdInvalidLength
  , errorIdInvalidOrder
  , errorIdInvalidSmoothing
  , errorIdNotErgodic
  , errorIdResourceLimitExceeded
  , errorIdSeedTooShort
  , errorIdUnknownState
  , exceptionPrefix
  , msgInvalidDraw
  , msgInvalidLength
  , msgInvalidOrder
  , msgInvalidSmoothing
  , msgNotErgodic
  , msgResourceLimitExceeded
  , msgSeedTooShort
  , msgUnknownState
  )

data MarkovError
  = InvalidOrderError
  | InvalidSmoothingError
  | InvalidLengthError
  | InvalidDrawError
  | SeedTooShortError
  | UnknownStateError
  | NotErgodicError
  | ResourceLimitExceededError
  deriving (Eq, Ord)

errorCode :: MarkovError -> String
errorCode InvalidOrderError = errorIdInvalidOrder
errorCode InvalidSmoothingError = errorIdInvalidSmoothing
errorCode InvalidLengthError = errorIdInvalidLength
errorCode InvalidDrawError = errorIdInvalidDraw
errorCode SeedTooShortError = errorIdSeedTooShort
errorCode UnknownStateError = errorIdUnknownState
errorCode NotErgodicError = errorIdNotErgodic
errorCode ResourceLimitExceededError = errorIdResourceLimitExceeded

errorMessage :: MarkovError -> String
errorMessage InvalidOrderError = msgInvalidOrder
errorMessage InvalidSmoothingError = msgInvalidSmoothing
errorMessage InvalidLengthError = msgInvalidLength
errorMessage InvalidDrawError = msgInvalidDraw
errorMessage SeedTooShortError = msgSeedTooShort
errorMessage UnknownStateError = msgUnknownState
errorMessage NotErgodicError = msgNotErgodic
errorMessage ResourceLimitExceededError = msgResourceLimitExceeded

instance Show MarkovError where
  show err = exceptionPrefix ++ "[" ++ errorCode err ++ "]: " ++ errorMessage err

instance Exception MarkovError where
  displayException = show

module EventLoop.Errors
  ( EventLoopError(..)
  , errorCode
  , errorMessage
  ) where

import Control.Exception (Exception(..))
import EventLoop.Messages
  ( errorIdInvalidBudget
  , errorIdIterationBudgetExceeded
  , errorIdMaxHandlersExceeded
  , errorIdMaxQueueExceeded
  , errorIdMaxSourcesExceeded
  , exceptionPrefix
  , msgInvalidBudget
  , msgIterationBudgetExceeded
  , msgMaxHandlersExceeded
  , msgMaxQueueExceeded
  , msgMaxSourcesExceeded
  )

data EventLoopError
  = InvalidBudgetError
  | MaxSourcesExceededError
  | MaxHandlersExceededError
  | MaxQueueExceededError
  | IterationBudgetExceededError
  deriving (Eq, Ord)

errorCode :: EventLoopError -> String
errorCode InvalidBudgetError = errorIdInvalidBudget
errorCode MaxSourcesExceededError = errorIdMaxSourcesExceeded
errorCode MaxHandlersExceededError = errorIdMaxHandlersExceeded
errorCode MaxQueueExceededError = errorIdMaxQueueExceeded
errorCode IterationBudgetExceededError = errorIdIterationBudgetExceeded

errorMessage :: EventLoopError -> String
errorMessage InvalidBudgetError = msgInvalidBudget
errorMessage MaxSourcesExceededError = msgMaxSourcesExceeded
errorMessage MaxHandlersExceededError = msgMaxHandlersExceeded
errorMessage MaxQueueExceededError = msgMaxQueueExceeded
errorMessage IterationBudgetExceededError = msgIterationBudgetExceeded

instance Show EventLoopError where
  show err = exceptionPrefix ++ "[" ++ errorCode err ++ "]: " ++ errorMessage err

instance Exception EventLoopError where
  displayException = show

module Brotli.Errors
  ( BrotliError (..)
  , errorMessage
  ) where

import Control.Exception (Exception)
import Brotli.Messages
  ( msgBitStreamExhausted
  , msgInputTooLarge
  , msgInvalidDistance
  , msgInvalidStream
  , msgInvalidTable
  , msgLengthMismatch
  , msgLiteralTableOverflow
  , msgOutputLimitExceeded
  , msgTrailingData
  , msgTruncatedInput
  )

data BrotliError
  = InputTooLargeError
  | OutputLimitExceededError
  | LiteralTableOverflowError
  | TruncatedInputError
  | InvalidTableError
  | BitStreamExhaustedError
  | InvalidDistanceError
  | InvalidStreamError
  | LengthMismatchError
  | TrailingDataError
  deriving (Eq, Ord)

errorMessage :: BrotliError -> String
errorMessage InputTooLargeError = msgInputTooLarge
errorMessage OutputLimitExceededError = msgOutputLimitExceeded
errorMessage LiteralTableOverflowError = msgLiteralTableOverflow
errorMessage TruncatedInputError = msgTruncatedInput
errorMessage InvalidTableError = msgInvalidTable
errorMessage BitStreamExhaustedError = msgBitStreamExhausted
errorMessage InvalidDistanceError = msgInvalidDistance
errorMessage InvalidStreamError = msgInvalidStream
errorMessage LengthMismatchError = msgLengthMismatch
errorMessage TrailingDataError = msgTrailingData

instance Show BrotliError where
  show = errorMessage

instance Exception BrotliError

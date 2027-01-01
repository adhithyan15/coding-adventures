module Brotli.Messages
  ( msgInputTooLarge
  , msgOutputLimitExceeded
  , msgLiteralTableOverflow
  , msgTruncatedInput
  , msgInvalidTable
  , msgBitStreamExhausted
  , msgInvalidDistance
  , msgInvalidStream
  , msgLengthMismatch
  , msgTrailingData
  ) where

msgInputTooLarge :: String
msgInputTooLarge = "CMP06_INPUT_TOO_LARGE: input exceeds maximum compression size"

msgOutputLimitExceeded :: String
msgOutputLimitExceeded = "CMP06_OUTPUT_LIMIT_EXCEEDED: declared length exceeds decompression limit"

msgLiteralTableOverflow :: String
msgLiteralTableOverflow = "CMP06_LITERAL_TABLE_OVERFLOW: context literal table exceeds header capacity"

msgTruncatedInput :: String
msgTruncatedInput = "CMP06_TRUNCATED_INPUT: compressed frame ended before header or tables completed"

msgInvalidTable :: String
msgInvalidTable = "CMP06_INVALID_TABLE: Huffman code-length table violates CMP06 constraints"

msgBitStreamExhausted :: String
msgBitStreamExhausted = "CMP06_BIT_STREAM_EXHAUSTED: bitstream ended before decoding completed"

msgInvalidDistance :: String
msgInvalidDistance = "CMP06_INVALID_DISTANCE: copy distance is outside the emitted history window"

msgInvalidStream :: String
msgInvalidStream = "CMP06_INVALID_STREAM: bitstream references a missing or unassigned Huffman code"

msgLengthMismatch :: String
msgLengthMismatch = "CMP06_LENGTH_MISMATCH: command output exceeds declared original length"

msgTrailingData :: String
msgTrailingData = "CMP06_TRAILING_DATA: unexpected trailing bytes or non-zero padding bits"

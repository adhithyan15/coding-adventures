module Brotli.Constants
  ( headerBytes
  , iccEntryBytes
  , distEntryBytes
  , litEntryBytes
  , numContexts
  , maxIccCount
  , minIccCount
  , maxIccSymbol
  , iccSentinel
  , maxDistCount
  , maxDistSymbol
  , maxLitSymbol
  , maxTableEntriesByte
  , maxCodeLength
  , maxWindow
  , minMatch
  , maxMatch
  , maxInsertPerIcc
  , defaultMaxDecompressedBytes
  , maxCompressInputBytes
  , ctxDigitLow
  , ctxDigitHigh
  , ctxUpperLow
  , ctxUpperHigh
  , ctxLowerLow
  , ctxLowerHigh
  , IccEntry (..)
  , DistEntry (..)
  , iccTable
  , distTable
  , bitsPerByte
  , emptyFrameBytes
  ) where

import Data.Array (Array, listArray)
import Data.Word (Word8)

headerBytes :: Int
headerBytes = 10

iccEntryBytes :: Int
iccEntryBytes = 2

distEntryBytes :: Int
distEntryBytes = 2

litEntryBytes :: Int
litEntryBytes = 3

numContexts :: Int
numContexts = 4

minIccCount :: Int
minIccCount = 1

maxIccCount :: Int
maxIccCount = 64

maxIccSymbol :: Int
maxIccSymbol = 63

iccSentinel :: Int
iccSentinel = 63

maxDistCount :: Int
maxDistCount = 32

maxDistSymbol :: Int
maxDistSymbol = 31

maxLitSymbol :: Int
maxLitSymbol = 255

maxTableEntriesByte :: Int
maxTableEntriesByte = 255

maxCodeLength :: Int
maxCodeLength = 32

maxWindow :: Int
maxWindow = 65535

minMatch :: Int
minMatch = 4

maxMatch :: Int
maxMatch = 258

maxInsertPerIcc :: Int
maxInsertPerIcc = 32

defaultMaxDecompressedBytes :: Int
defaultMaxDecompressedBytes = 16777216

maxCompressInputBytes :: Int
maxCompressInputBytes = 16777216

bitsPerByte :: Int
bitsPerByte = 8

ctxDigitLow :: Word8
ctxDigitLow = 0x30

ctxDigitHigh :: Word8
ctxDigitHigh = 0x39

ctxUpperLow :: Word8
ctxUpperLow = 0x41

ctxUpperHigh :: Word8
ctxUpperHigh = 0x5A

ctxLowerLow :: Word8
ctxLowerLow = 0x61

ctxLowerHigh :: Word8
ctxLowerHigh = 0x7A

data IccEntry = IccEntry
  { iccInsertBase :: !Int
  , iccInsertExtra :: !Int
  , iccCopyBase :: !Int
  , iccCopyExtra :: !Int
  } deriving (Eq, Show)

data DistEntry = DistEntry
  { distBase :: !Int
  , distExtra :: !Int
  } deriving (Eq, Show)

iccTable :: Array Int IccEntry
iccTable = listArray (0, maxIccSymbol)
  [ IccEntry 0  0   4 0, IccEntry 0  0   5 0, IccEntry 0  0   6 0, IccEntry 0  0   8 1
  , IccEntry 0  0  10 1, IccEntry 0  0  14 2, IccEntry 0  0  18 2, IccEntry 0  0  26 3
  , IccEntry 0  0  34 3, IccEntry 0  0  50 4, IccEntry 0  0  66 4, IccEntry 0  0  98 5
  , IccEntry 0  0 130 5, IccEntry 0  0 194 6, IccEntry 0  0 258 7, IccEntry 0  0 514 8
  , IccEntry 1  0   4 0, IccEntry 1  0   5 0, IccEntry 1  0   6 0, IccEntry 1  0   8 1
  , IccEntry 1  0  10 1, IccEntry 1  0  14 2, IccEntry 1  0  18 2, IccEntry 1  0  26 3
  , IccEntry 2  0   4 0, IccEntry 2  0   5 0, IccEntry 2  0   6 0, IccEntry 2  0   8 1
  , IccEntry 2  0  10 1, IccEntry 2  0  14 2, IccEntry 2  0  18 2, IccEntry 2  0  26 3
  , IccEntry 3  1   4 0, IccEntry 3  1   5 0, IccEntry 3  1   6 0, IccEntry 3  1   8 1
  , IccEntry 3  1  10 1, IccEntry 3  1  14 2, IccEntry 3  1  18 2, IccEntry 3  1  26 3
  , IccEntry 5  2   4 0, IccEntry 5  2   5 0, IccEntry 5  2   6 0, IccEntry 5  2   8 1
  , IccEntry 5  2  10 1, IccEntry 5  2  14 2, IccEntry 5  2  18 2, IccEntry 5  2  26 3
  , IccEntry 9  3   4 0, IccEntry 9  3   5 0, IccEntry 9  3   6 0, IccEntry 9  3   8 1
  , IccEntry 9  3  10 1, IccEntry 9  3  14 2, IccEntry 9  3  18 2, IccEntry 9  3  26 3
  , IccEntry 17 4   4 0, IccEntry 17 4   5 0, IccEntry 17 4   6 0, IccEntry 17 4   8 1
  , IccEntry 17 4  10 1, IccEntry 17 4  14 2, IccEntry 17 4  18 2, IccEntry 0  0   0 0
  ]

distTable :: Array Int DistEntry
distTable = listArray (0, maxDistSymbol)
  [ DistEntry     1  0, DistEntry     2  0, DistEntry     3  0, DistEntry     4  0
  , DistEntry     5  1, DistEntry     7  1, DistEntry     9  2, DistEntry    13  2
  , DistEntry    17  3, DistEntry    25  3, DistEntry    33  4, DistEntry    49  4
  , DistEntry    65  5, DistEntry    97  5, DistEntry   129  6, DistEntry   193  6
  , DistEntry   257  7, DistEntry   385  7, DistEntry   513  8, DistEntry   769  8
  , DistEntry  1025  9, DistEntry  1537  9, DistEntry  2049 10, DistEntry  3073 10
  , DistEntry  4097 11, DistEntry  6145 11, DistEntry  8193 12, DistEntry 12289 12
  , DistEntry 16385 13, DistEntry 24577 13, DistEntry 32769 14, DistEntry 49153 14
  ]

emptyFrameBytes :: [Word8]
emptyFrameBytes =
  [ 0x00, 0x00, 0x00, 0x00
  , 0x01, 0x00, 0x00, 0x00, 0x00, 0x00
  , 0x3F, 0x01
  , 0x00
  ]

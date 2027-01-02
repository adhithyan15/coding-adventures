module BrotliSpec
  ( runAllTests
  ) where

import Control.Exception (evaluate, throwIO, try)
import Data.Bits (shiftR, (.&.))
import Data.ByteString (ByteString)
import qualified Data.ByteString as BS
import Data.List (isInfixOf)
import Data.Word (Word64, Word8)

import Brotli (BrotliError (..), compress, decompress, decompressBounded)
import Brotli.Constants (defaultMaxDecompressedBytes, maxCompressInputBytes)
import Brotli.Errors (errorMessage)
import Corpus (BrotliCase (..), decodeHex, loadCorpus)

runAllTests :: IO Int
runAllTests = do
  cases <- loadCorpus
  mapM_ runCorpusCase cases
  runSecurityShowcase
  runPropertyTests 200
  runFuzzLoop 10000
  pure (length cases + 15 + 200 + 1)

assertEq :: (Eq a, Show a) => String -> a -> a -> IO ()
assertEq label expected actual
  | expected == actual = pure ()
  | otherwise = fail (label ++ ": expected " ++ show expected ++ ", got " ++ show actual)

assertBool :: String -> Bool -> IO ()
assertBool _ True = pure ()
assertBool label False = fail (label ++ ": assertion failed")

mapErrorKind :: String -> IO BrotliError
mapErrorKind "inputTooLarge" = pure InputTooLargeError
mapErrorKind "outputLimitExceeded" = pure OutputLimitExceededError
mapErrorKind "literalTableOverflow" = pure LiteralTableOverflowError
mapErrorKind "truncatedInput" = pure TruncatedInputError
mapErrorKind "invalidTable" = pure InvalidTableError
mapErrorKind "bitStreamExhausted" = pure BitStreamExhaustedError
mapErrorKind "invalidDistance" = pure InvalidDistanceError
mapErrorKind "invalidStream" = pure InvalidStreamError
mapErrorKind "lengthMismatch" = pure LengthMismatchError
mapErrorKind "trailingData" = pure TrailingDataError
mapErrorKind k = fail ("unknown error_kind: " ++ k)

runCorpusCase :: BrotliCase -> IO ()
runCorpusCase bc =
  case bcOp bc of
    "roundtrip_exact" -> do
      raw <- reqHex (bcId bc) (bcInputHex bc)
      wire <- reqHex (bcId bc) (bcWireHex bc)
      assertEq (bcId bc ++ " compress") (Right wire) (compress raw)
      assertEq (bcId bc ++ " decompress") (Right raw) (decompress wire)
    "roundtrip" -> do
      raw <- reqHex (bcId bc) (bcInputHex bc)
      expectedLen <- case bcExpectedWireLen bc of
        Just n -> pure n
        Nothing -> fail (bcId bc ++ ": missing expected_wire_length")
      comp <- case compress raw of
        Right c -> pure c
        Left err -> fail (bcId bc ++ " compress failed: " ++ show err)
      assertEq (bcId bc ++ " wire length") expectedLen (BS.length comp)
      assertEq (bcId bc ++ " decompress") (Right raw) (decompress comp)
    "compress" -> do
      raw <- reqHex (bcId bc) (bcInputHex bc)
      expectedErr <- reqErr (bcId bc) (bcErrorKind bc)
      assertEq (bcId bc ++ " compress err") (Left expectedErr) (compress raw)
    "decompress" -> do
      wire <- reqHex (bcId bc) (bcWireHex bc)
      expectedErr <- reqErr (bcId bc) (bcErrorKind bc)
      let limit = maybe defaultMaxDecompressedBytes id (bcMaxDecompBytes bc)
      assertEq (bcId bc ++ " decompress err") (Left expectedErr) (decompressBounded limit wire)
    other -> fail (bcId bc ++ ": unsupported operation " ++ other)

reqHex :: String -> Maybe String -> IO ByteString
reqHex _ (Just h) = decodeHex h
reqHex cid Nothing = fail (cid ++ ": missing hex field")

reqErr :: String -> Maybe String -> IO BrotliError
reqErr _ (Just k) = mapErrorKind k
reqErr cid Nothing = fail (cid ++ ": missing error_kind")

runSecurityShowcase :: IO ()
runSecurityShowcase = do
  -- 1. CWE-400: negative decompression bound fails immediately before allocation
  let emptyFrame = BS.pack [0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 63, 1, 0]
  assertEq "negative maxBytes" (Left OutputLimitExceededError) (decompressBounded (-1) emptyFrame)
  -- 2. CWE-400: compress oversized input returns InputTooLargeError
  assertEq "oversized compress"
    (Left InputTooLargeError)
    (compress (BS.replicate (maxCompressInputBytes + 1) 0x41))
  -- 3. CWE-20: unassigned bit '1' in single-symbol ICC tree yields InvalidStreamError
  let badSingleBit = BS.pack [0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 63, 1, 0x01]
  assertEq "single-symbol bit 1" (Left InvalidStreamError) (decompress badSingleBit)
  -- 4. CWE-20: non-zero padding bit after valid copy+flush stream yields TrailingDataError
  let badPad = BS.pack [0, 0, 0, 1, 1, 0, 1, 0, 0, 0, 63, 1, 0, 0x61, 1, 0x80]
  assertEq "nonzero pad on literal frame" (Left TrailingDataError) (decompress badPad)
  -- 5. CWE-20: out-of-order (non-duplicate) table entries rejected
  let unsortedTable = BS.pack [0, 0, 0, 0, 2, 0, 0, 0, 0, 0, 63, 1, 0, 1, 0]
  assertEq "unsorted table" (Left InvalidTableError) (decompress unsortedTable)
  -- 6. CWE-20: valid stream with copy length > 0 and exact flush=0 still requires ICC=63 sentinel
  let truncatedAfterCopy = BS.pack [0, 0, 0, 4, 2, 1, 1, 0, 0, 0, 0, 1, 63, 1, 0, 1, 0, 0x41, 1, 0]
  -- (ICC=0 ins=0 copy=4 at dist=1 with empty output -> InvalidDistanceError)
  assertEq "dist exceeds empty output" (Left InvalidDistanceError) (decompress truncatedAfterCopy)
  -- 7. CWE-20: truncated during insert literal decoding
  -- ICC=48 (ins=9..16, insExtra=3, copy=4, copyExtra=0): 1+3=4 bits, then 9 literals need 9 bits = 13 bits > 8 bits (1 byte)
  let truncatedIns = BS.pack [0, 0, 0, 13, 2, 1, 1, 0, 0, 0, 48, 1, 63, 1, 0, 1, 0, 0x21, 1, 0x00]
  assertEq "truncated insert literal" (Left BitStreamExhaustedError) (decompress truncatedIns)
  -- 7b. CWE-20: truncated during insert extra bits (ICC=48 len=6, bits 0..5=111110 -> 0x1F, + 3 insert extra bits = 9 bits > 8 bits)
  let truncatedInsExtra =
        BS.pack
          [ 0, 0, 0, 13, 7, 1, 1, 0, 0, 0
          , 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 48, 6, 63, 6
          , 0, 1
          , 0, 0x21, 1
          , 0x1F
          ]
  assertEq "truncated insert extra" (Left BitStreamExhaustedError) (decompress truncatedInsExtra)
  -- 7c. CWE-20: truncated during distance extra bits (ICC=48 ins=9 copy=4 + dist=31 extra=14 -> needs 1+3+9+1+14=28 bits, give 2 bytes=16 bits)
  let truncatedDistExtra = BS.pack [0, 0, 0, 13, 2, 1, 1, 0, 0, 0, 48, 1, 63, 1, 31, 1, 0, 0x21, 1, 0x00, 0x00]
  assertEq "truncated dist extra" (Left BitStreamExhaustedError) (decompress truncatedDistExtra)
  -- 7d. CWE-20: truncated right when reading distance Huffman code (ICC=40 ins=5..8 insExtra=2 -> 1+2+5=8 bits, dist read at bit 8!)
  let truncatedDistCode = BS.pack [0, 0, 0, 9, 2, 1, 1, 0, 0, 0, 40, 1, 63, 1, 0, 1, 0, 0x21, 1, 0x00]
  assertEq "truncated dist code" (Left BitStreamExhaustedError) (decompress truncatedDistCode)
  -- 7e. CWE-20: sliding window pruning (>65535 bytes with unique 4-byte marker beyond maxWindow)
  let longWinPayload = BS.concat [BS.pack [0x55, 0x51, 0x30, 0x31], BS.replicate 65540 0x41, BS.pack [0x55, 0x51, 0x30, 0x31]]
  case compress longWinPayload of
    Left err -> fail ("longWin compress failed: " ++ show err)
    Right c -> assertEq "longWin roundtrip" (Right longWinPayload) (decompress c)
  -- 7f. CWE-20: sparse Kraft-valid tree decoding (unassigned right-branch code rejected as InvalidStreamError)
  -- ICC: (0,1)=0, (1,3)=100, (2,3)=101, (63,3)=110; stream bits 0..2 = 111 (unassigned) -> InvalidStreamError
  let sparseInvalidCode = BS.pack [0, 0, 0, 0, 4, 0, 0, 0, 0, 0, 0, 1, 1, 3, 2, 3, 63, 3, 0x07]
  assertEq "sparse unassigned code" (Left InvalidStreamError) (decompress sparseInvalidCode)
  -- 8. CWE-20: truncated during copy extra bits inside loop (valid 2-entry tree)
  let truncatedCopyExtra = BS.pack [0x00, 0x00, 0x02, 0x02, 2, 1, 0, 0, 0, 0, 15, 1, 63, 1, 0, 1, 0x00]
  assertEq "truncated copy extra" (Left BitStreamExhaustedError) (decompress truncatedCopyExtra)
  -- 9. CWE-209: every error emits static message with zero payload reflection and supports Exception
  let secret = "SECRET_PAYLOAD_12345"
      allErrs =
        [ InputTooLargeError
        , OutputLimitExceededError
        , LiteralTableOverflowError
        , TruncatedInputError
        , InvalidTableError
        , BitStreamExhaustedError
        , InvalidDistanceError
        , InvalidStreamError
        , LengthMismatchError
        , TrailingDataError
        ]
  mapM_ (\e -> do
    let msg = errorMessage e
    assertEq "show == errorMessage" msg (show e)
    assertBool "non-empty static msg" (not (null msg))
    assertBool "no payload leak" (not (secret `isInfixOf` msg))
    caught <- try (throwIO e) :: IO (Either BrotliError ())
    assertEq "exception roundtrip" (Left e) caught
    ) allErrs
  -- 10. Verify copy-length gap & multi-command compress/decompress including 258-byte max match
  let maxMatchPayload = BS.replicate 300 0x42
  case compress maxMatchPayload of
    Left err -> fail ("maxMatch compress failed: " ++ show err)
    Right c -> assertEq "maxMatch roundtrip" (Right maxMatchPayload) (decompress c)

-- Deterministic 64-bit LCG (Knuth MMIX constants)
lcgNext :: Word64 -> Word64
lcgNext s = s * 6364136223846793005 + 1442695040888963407

runPropertyTests :: Int -> IO ()
runPropertyTests count = go 0 (0xC06B0001DEADBEEF :: Word64)
  where
    go i seed
      | i >= count = pure ()
      | otherwise = do
          let s1 = lcgNext seed
              len = fromIntegral (s1 `mod` 180) :: Int
              mode = fromIntegral ((s1 `shiftR` 16) `mod` 4) :: Int
              (payload, s2) = genPayload mode len (lcgNext s1)
          case compress payload of
            Left err -> fail ("property case " ++ show i ++ " compress failed: " ++ show err)
            Right comp ->
              assertEq ("property case " ++ show i) (Right payload) (decompress comp)
          go (i + 1) s2

    genPayload mode len s0 =
      let (ws, sEnd) = goGen mode len s0 []
       in (BS.pack (reverse ws), sEnd)

    goGen _ 0 s acc = (acc, s)
    goGen mode k s acc =
      let s1 = lcgNext s
          raw = fromIntegral ((s1 `shiftR` 32) .&. 0xFF) :: Word8
          b = case mode of
                0 -> raw -- arbitrary binary (< 180 bytes so never overflows 255)
                1 -> 0x41 + (raw `mod` 4) -- high-repetition uppercase
                2 -> if raw `mod` 5 == 0 then 0x20 else 0x30 + (raw `mod` 43) -- mixed ASCII
                _ -> -- patterned 4-byte blocks with variations
                  let pat = [0x61, 0x62, 0x63, 0x64]
                   in case drop (k `mod` 4) pat of
                        (x : _) -> x
                        [] -> 0x61
       in goGen mode (k - 1) s1 (b : acc)

runFuzzLoop :: Int -> IO ()
runFuzzLoop iters = go 0 (0xF022C06B12345678 :: Word64)
  where
    maxOut = 4096

    go i seed
      | i >= iters = pure ()
      | otherwise = do
          let s1 = lcgNext seed
              len = fromIntegral (s1 `mod` 48) :: Int
              (bs, s2) = genBytes len (lcgNext s1) []
          res <- evaluate (decompressBounded maxOut bs)
          case res of
            Left _ -> pure ()
            Right out ->
              assertBool ("fuzz output bound " ++ show i) (BS.length out <= maxOut)
          go (i + 1) s2

    genBytes 0 s acc = (BS.pack (reverse acc), s)
    genBytes k s acc =
      let s1 = lcgNext s
          b = fromIntegral ((s1 `shiftR` 24) .&. 0xFF) :: Word8
       in genBytes (k - 1) s1 (b : acc)

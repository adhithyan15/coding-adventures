{-# LANGUAGE BangPatterns #-}

-- | Bounded native GHC-HPC feedback campaigns for public parser outcomes.
-- This is test-only instrumentation, not a Haskell VER06 engine port.
module FuzzSupport (runRequest, runResponse, runHtml) where

import Control.Monad (unless)
import qualified Data.ByteString as B
import Data.Bits (shiftL, xor)
import Data.Char (chr)
import Data.List (isPrefixOf, isSuffixOf)
import qualified Data.Set as Set
import Data.Word (Word64, Word8)
import Trace.Hpc.Reflect (examineTix)
import Trace.Hpc.Tix (Tix(..), TixModule(..))

import CodingAdventures.TestBootstrap.Prng (newRng, nextU64)
import HttpOracle (requestOracle, responseOracle)
import HistoricalWeb
import Assurance (validateArena)

data Report = Report
  { reportIterations :: !Int
  , reportCorpusSize :: !Int
  , reportNewTicks :: !Int
  , reportMaxInput :: !Int
  }
  deriving (Eq, Show)

check :: String -> Bool -> IO ()
check label condition = unless condition (error ("historical-web fuzz assurance: " ++ label))

productionTicks :: IO [Integer]
productionTicks = do
  Tix modules <- examineTix
  -- Cabal qualifies the MIX/TIX module with the package id; match the final
  -- module component exactly and require exactly one production-module match.
  case [ticks | TixModule name _ _ ticks <- modules,
        "historical-web-" `isPrefixOf` name, "/HistoricalWeb" `isSuffixOf` name] of
    [ticks] -> pure ticks
    matches -> error ("expected exactly one HPC module HistoricalWeb, observed " ++ show (length matches))

newlyCovered :: [Integer] -> [Integer] -> [Int]
newlyCovered before after =
  [i | (i, (old, new)) <- zip [0..] (zip before after), old == 0, new > 0]

forceValue :: Show a => a -> IO ()
forceValue value = length (show value) `seq` pure ()

requestTarget, responseTarget, htmlTarget :: B.ByteString -> IO ()
requestTarget bytes = do
  let expected = requestOracle bytes
      actual = parseHttp09Request bytes
  check "request parser disagreed with independent oracle" (actual == expected)
  forceValue (actual, expected)

responseTarget bytes = do
  let expected = responseOracle bytes
      actual = decodeHttp09Response bytes
  check "response decoder disagreed with independent oracle" (actual == expected)
  forceValue (actual, expected)

htmlTarget bytes = case parseHtmlTags1992 (map (chr . fromIntegral) (B.unpack bytes)) of
  Left err -> error ("byte-derived scalar string was rejected: " ++ show err)
  Right document -> validateArena "fuzz HTML arena" document >> forceValue document

mutate :: Word64 -> B.ByteString -> B.ByteString
mutate word input =
  let len = B.length input
      byte = fromIntegral (word `mod` 256) :: Word8
      slot = if len == 0 then 0 else fromIntegral ((word `div` 257) `mod` fromIntegral (len + 1))
      flipSlot = if len == 0 then 0 else fromIntegral ((word `div` 257) `mod` fromIntegral len)
      byteAt i = if i < len then B.index input i else 0
      boundedAppend out = B.take 128 out
  in case (word `div` 65537) `mod` 4 of
       0 | len > 0 -> B.take flipSlot input <> B.singleton (byteAt flipSlot `xor` (1 `shiftL` fromIntegral (word `mod` 8))) <> B.drop (flipSlot + 1) input
       1 | len < 128 -> boundedAppend (B.take slot input <> B.singleton byte <> B.drop slot input)
       2 | len > 0 -> B.take slot input <> B.drop (slot + 1) input
       _ -> boundedAppend (input <> B.singleton (poolByte (word `mod` 12)))
  where
    poolByte n = [60,62,47,32,61,34,39,97,101,116,10,13] !! fromIntegral n

coverageGate :: Int -> Int -> Either String ()
coverageGate minimumNew actual
  | actual < minimumNew = Left ("coverage failure: expected at least " ++ show minimumNew ++ " new production ticks, found " ++ show actual)
  | otherwise = Right ()

runCampaign :: String -> Int -> Word64 -> [B.ByteString] -> (B.ByteString -> IO ()) -> IO Report
runCampaign label maxIterations seed initial target = do
  before <- productionTicks
  check (label ++ " production module has no ticks") (not (null before))
  rng <- newRng seed
  seenRef <- foldSeeds rng Set.empty initial
  loop rng initial seenRef 0 0 0
  where
    foldSeeds _ seen [] = pure seen
    foldSeeds rng seen (candidate:rest) = do
      before <- productionTicks
      target candidate
      after <- productionTicks
      let seen' = foldr Set.insert seen (newlyCovered before after)
      foldSeeds rng seen' rest
    loop _ corpus _seen iteration newly maxLen
      | iteration >= maxIterations = pure (Report iteration (length corpus) newly maxLen)
    loop rng corpus seen iteration newly maxLen = do
      word <- nextU64 rng
      let parent = corpus !! fromIntegral (word `mod` fromIntegral (length corpus))
          candidate = mutate (word `xor` (fromIntegral iteration * 0x9e3779b97f4a7c15)) parent
      before <- productionTicks
      target candidate
      after <- productionTicks
      let discoveries = filter (`Set.notMember` seen) (newlyCovered before after)
          seen' = foldr Set.insert seen discoveries
          corpus' = if null discoveries || length corpus >= 64 then corpus else corpus ++ [candidate]
          largest = max maxLen (B.length candidate)
      check (label ++ " exceeded input bound") (largest <= 128)
      loop rng corpus' seen' (iteration + 1) (newly + length discoveries) largest

runRequest, runResponse, runHtml :: IO ()
runRequest = do
  virgin <- productionTicks
  check "request HPC process must start clean" (all (== 0) virgin)
  deterministic <- sameSplitMixStream
  check "native SplitMix stream is reproducible" deterministic
  check "mutation at maximum input length remains bounded" $
    all (\word -> B.length (mutate word (B.replicate 128 0)) <= 128) [0..4095]
  let iterations = 2500
  request <- runCampaign "request" iterations 0x4845425749524539
    [B.pack [71,69,84,32]] requestTarget
  check "request campaign iteration floor" (reportIterations request == iterations)
  check "request campaign corpus bounded" (reportCorpusSize request <= 64)
  check "request campaign input maximum reported" (reportMaxInput request <= 128)
  check "request campaign found new production ticks" (reportNewTicks request > 0)
  let sampleWire = B.pack [71,69,84,32,47,10]
      mutatedWire = B.pack [88,69,84,32,47,10]
      correct = parseHttp09Request sampleWire
      mutated = parseHttp09Request mutatedWire
      wrongExpected = Right (B.pack [47,120])
  check "sample request agrees with independent oracle" (correct == requestOracle sampleWire)
  check "sample mutation changes the parser outcome" (mutated /= correct)
  check "sample mutation agrees with independent oracle" (mutated == requestOracle mutatedWire)
  check "wrong expected result is rejected by differential comparison" (correct /= wrongExpected)
  putStrLn ("historical-web HTTP request HPC campaign: " ++ show request)

runResponse = do
  virgin <- productionTicks
  check "response HPC process must start clean" (all (== 0) virgin)
  let iterations = 2500
  response <- runCampaign "response" iterations 0x4857454252455350 [B.empty] responseTarget
  check "response campaign iteration floor" (reportIterations response == iterations)
  check "response campaign corpus bounded" (reportCorpusSize response <= 64)
  check "response campaign input maximum reported" (reportMaxInput response <= 128)
  check "response campaign found new production ticks" (reportNewTicks response > 0)
  putStrLn ("historical-web HTTP response HPC campaign: " ++ show response)

runHtml = do
  virgin <- productionTicks
  check "HTML HPC process must start clean" (all (== 0) virgin)
  let iterations = 2500
  html <- runCampaign "html" iterations 0x4857454248544d4c [B.singleton 60] htmlTarget
  check "HTML campaign iteration floor" (reportIterations html == iterations)
  check "HTML campaign corpus bounded" (reportCorpusSize html <= 64)
  check "HTML campaign input maximum reported" (reportMaxInput html <= 128)
  check "HTML campaign found new production ticks" (reportNewTicks html > 0)
  check "parser positive coverage control" (coverageGate 1 (reportNewTicks html) == Right ())
  check "no-coverage control is an honest failure" $
    coverageGate 1 0 == Left "coverage failure: expected at least 1 new production ticks, found 0"
  putStrLn ("historical-web HTML HPC campaign: " ++ show html)

sameSplitMixStream :: IO Bool
sameSplitMixStream = do
  left <- newRng 0x4845425749524539
  right <- newRng 0x4845425749524539
  pairs <- sequence [ (,) <$> nextU64 left <*> nextU64 right | _ <- [1..32 :: Int] ]
  pure (all (uncurry (==)) pairs)

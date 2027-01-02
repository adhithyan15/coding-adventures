module MarkovChainSpec
  ( runAllTests
  ) where

import Control.Exception (displayException)
import Control.Monad (foldM, forM_, unless)
import Data.List (isInfixOf)
import qualified Data.Map.Strict as Map
import Data.Word (Word64)

import Corpus (Json(..), MarkovCase(..), loadCorpus)
import MarkovChain
import MarkovChain.Constants
  ( maxGenerateLength
  , maxOrder
  , maxSequenceLength
  , maxSmoothing
  , maxStates
  )
import MarkovChain.Errors (errorCode, errorMessage)
import MarkovChain.Messages (exceptionPrefix)

assert :: String -> Bool -> IO ()
assert label ok =
  unless ok $ fail ("FAIL: " ++ label)

assertEq :: (Eq a, Show a) => String -> a -> a -> IO ()
assertEq label expected actual =
  assert (label ++ " (expected " ++ show expected ++ ", got " ++ show actual ++ ")")
    (expected == actual)

assertNear :: String -> Double -> Double -> Double -> IO ()
assertNear label tol expected actual =
  assert (label ++ " (expected " ++ show expected ++ " +/- " ++ show tol ++ ", got " ++ show actual ++ ")")
    (abs (expected - actual) <= tol)

expectRight :: String -> Either MarkovError a -> IO a
expectRight _ (Right v) = pure v
expectRight label (Left e) = fail ("FAIL: " ++ label ++ " unexpected error: " ++ show e)

errorKindToAdt :: String -> MarkovError
errorKindToAdt "invalidOrder" = InvalidOrderError
errorKindToAdt "invalidSmoothing" = InvalidSmoothingError
errorKindToAdt "invalidLength" = InvalidLengthError
errorKindToAdt "invalidDraw" = InvalidDrawError
errorKindToAdt "seedTooShort" = SeedTooShortError
errorKindToAdt "unknownState" = UnknownStateError
errorKindToAdt "notErgodic" = NotErgodicError
errorKindToAdt "resourceLimitExceeded" = ResourceLimitExceededError
errorKindToAdt other = error ("unknown error_kind: " ++ other)

getInt :: String -> [(String, Json)] -> Int -> Int
getInt k fs def = case lookup k fs of
  Just (JInt n) -> fromInteger n
  _ -> def

getDouble :: String -> [(String, Json)] -> Double -> Double
getDouble k fs def = case lookup k fs of
  Just (JNumber d) -> d
  Just (JInt n) -> fromInteger n
  _ -> def

getStr :: String -> [(String, Json)] -> String
getStr k fs = case lookup k fs of
  Just (JString s) -> s
  _ -> error ("missing string field: " ++ k)

getStrList :: String -> [(String, Json)] -> [String]
getStrList k fs = case lookup k fs of
  Just (JArray xs) -> [s | JString s <- xs]
  _ -> []

getStrLists :: String -> [(String, Json)] -> [[String]]
getStrLists k fs = case lookup k fs of
  Just (JArray rows) -> [[s | JString s <- xs] | JArray xs <- rows]
  _ -> []

getDoubleList :: String -> [(String, Json)] -> [Double]
getDoubleList k fs = case lookup k fs of
  Just (JArray xs) ->
    [ case x of
        JNumber d -> d
        JInt n -> fromInteger n
        _ -> 0.0
    | x <- xs
    ]
  _ -> []

buildChainFromCase :: MarkovCase -> Either MarkovError MarkovChain
buildChainFromCase mc = do
  let fs = mcFields mc
      k = getInt "order" fs 1
      alpha = getDouble "smoothing" fs 0.0
      initStates = getStrList "initial_states" fs
  c0 <- newMarkovChain k alpha initStates
  c1 <- foldM (flip train) c0 (getStrLists "train_sequences" fs)
  foldM (flip trainString) c1 (getStrList "train_strings" fs)

runCase :: MarkovCase -> IO ()
runCase mc = do
  let fs = mcFields mc
      label = "conformance[" ++ mcId mc ++ "]"
      tol = getDouble "tolerance" fs 1e-9
  case mcOutcome mc of
    "error" -> do
      let expectedErr = maybe (error "missing error_kind") errorKindToAdt (mcErrorKind mc)
          result = do
            ch <- buildChainFromCase mc
            case mcOp mc of
              "construct" -> pure ()
              "next_state" -> () <$ nextStateWithDraw (getStrList "context" fs) (getDouble "draw" fs 0.0) ch
              "generate" -> () <$ generateWithDraws (getStrList "context" fs) (getInt "length" fs 0) (getDoubleList "draws" fs) ch
              "stationary_distribution" -> () <$ stationaryDistribution ch
              other -> error ("unexpected error op: " ++ other)
      assertEq label (Left expectedErr) result
    _ -> do
      ch <- case buildChainFromCase mc of
        Left e -> fail (label ++ " unexpected build error: " ++ show e)
        Right c -> pure c
      case mcOp mc of
        "states" ->
          assertEq label (getStrList "expected" fs) (states ch)
        "probability" -> do
          let expVal = getDouble "expected" fs 0.0
          case probability (getStrList "context" fs) (getStr "target" fs) ch of
            Left e -> fail (label ++ " error: " ++ show e)
            Right p -> assertNear label tol expVal p
        "next_state" ->
          assertEq label (Right (getStr "expected" fs))
            (nextStateWithDraw (getStrList "context" fs) (getDouble "draw" fs 0.0) ch)
        "generate" ->
          assertEq label (Right (getStrList "expected" fs))
            (generateWithDraws (getStrList "context" fs) (getInt "length" fs 0) (getDoubleList "draws" fs) ch)
        "generate_string" ->
          assertEq label (Right (getStr "expected" fs))
            (generateStringWithDraws (getStr "seed_string" fs) (getInt "length" fs 0) (getDoubleList "draws" fs) ch)
        "stationary_distribution" -> do
          let expObj = case lookup "expected" fs of
                Just (JObject ps) -> ps
                _ -> []
          case stationaryDistribution ch of
            Left e -> fail (label ++ " error: " ++ show e)
            Right dist -> do
              assertEq (label ++ " key count") (length expObj) (Map.size dist)
              forM_ expObj $ \(k, v) -> do
                let ev = case v of
                      JNumber d -> d
                      JInt n -> fromInteger n
                      _ -> 0.0
                assertNear (label ++ " state " ++ k) tol ev (Map.findWithDefault (-1.0) k dist)
        "stationary_context_distribution" -> do
          let expItems = case lookup "expected" fs of
                Just (JArray xs) -> xs
                _ -> []
          case stationaryContextDistribution ch of
            Left e -> fail (label ++ " error: " ++ show e)
            Right dist -> do
              assertEq (label ++ " ctx count") (length expItems) (Map.size dist)
              forM_ expItems $ \item -> case item of
                JObject ifs -> do
                  let ctx = getStrList "context" ifs
                      ev = getDouble "probability" ifs 0.0
                  assertNear (label ++ " ctx " ++ show ctx) tol ev (Map.findWithDefault (-1.0) ctx dist)
                _ -> fail (label ++ " bad expected item")
        other -> fail (label ++ " unsupported op: " ++ other)

testStandingRule20Errors :: IO ()
testStandingRule20Errors = do
  let variants =
        [ InvalidOrderError
        , InvalidSmoothingError
        , InvalidLengthError
        , InvalidDrawError
        , SeedTooShortError
        , UnknownStateError
        , NotErgodicError
        , ResourceLimitExceededError
        ]
  assert "errors eq" (variants == variants)
  forM_ variants $ \err -> do
    let shown = show err
        prefix = exceptionPrefix ++ "[" ++ errorCode err ++ "]: "
    assert ("prefix " ++ show err) (take (length prefix) shown == prefix)
    assertEq ("displayException " ++ show err) shown (displayException err)
    assert ("non-empty msg " ++ show err) (not (null (errorMessage err)))

testSecurityShowcase :: IO ()
testSecurityShowcase = do
  -- 1. Zero ambient authority / metadata getters / transitionMatrix.
  base <- expectRight "new base" (newMarkovChain 1 0.0 [])
  trained <- expectRight "train base" (train ["A", "B", "A"] base)
  assertEq "order getter" 1 (order trained)
  assertEq "smoothing getter" 0.0 (smoothing trained)
  assert "transitionMatrix non-empty" (not (Map.null (transitionMatrix trained)))
  assert "order > 1 rejects stationaryDistribution"
    (case newMarkovChain 2 0.0 [] >>= stationaryDistribution of
      Left InvalidOrderError -> True
      _ -> False)

  -- 2. Embedded NUL context collision immunity.
  nul0 <- expectRight "new nul0" (newMarkovChain 2 0.0 [])
  nul1 <- expectRight "train nul1" (train ["a\0b", "c", "x"] nul0)
  nul2 <- expectRight "train nul2" (train ["a", "b\0c", "y"] nul1)
  assertEq "nul ctx 1" (Right 1.0) (probability ["a\0b", "c"] "x" nul2)
  assertEq "nul ctx 2" (Right 1.0) (probability ["a", "b\0c"] "y" nul2)
  assertEq "nul ctx cross zero" (Right 0.0) (probability ["a\0b", "c"] "y" nul2)

  -- 3. CWE-400 bounds (order, smoothing, NaN/Inf, states, infinite sequence, gen length).
  assertEq "order > max" (Left InvalidOrderError) (newMarkovChain (maxOrder + 1) 0.0 [])
  assertEq "smoothing > max" (Left InvalidSmoothingError) (newMarkovChain 1 (maxSmoothing + 1.0) [])
  assertEq "smoothing NaN" (Left InvalidSmoothingError) (newMarkovChain 1 (0.0 / 0.0) [])
  assertEq "smoothing Inf" (Left InvalidSmoothingError) (newMarkovChain 1 (1.0 / 0.0) [])
  assertEq "states > max" (Left ResourceLimitExceededError)
    (newMarkovChain 1 0.0 [show i | i <- [0 .. maxStates]])
  assertEq "infinite train seq bounded" (Left ResourceLimitExceededError)
    (train (repeat "x") base)
  assertEq "seq > maxSequenceLength" (Left ResourceLimitExceededError)
    (train (replicate (maxSequenceLength + 1) "x") base)
  assertEq "gen > maxGenerateLength" (Left ResourceLimitExceededError)
    (generateWithDraws ["A"] (maxGenerateLength + 1) [] trained)
  assertEq "draw NaN rejected" (Left InvalidDrawError)
    (nextStateWithDraw ["A"] (0.0 / 0.0) trained)
  assertEq "insufficient draws rejected" (Left InvalidDrawError)
    (generateWithDraws ["A"] 5 [0.0] trained)

  -- 4. Zero payload reflection on errors.
  let canary = "CANARY_MARKOV_SECRET_4411"
  case nextStateWithDraw [canary] 0.5 trained of
    Left err -> do
      assert "show hides canary" (not (canary `isInfixOf` show err))
      assert "display hides canary" (not (canary `isInfixOf` displayException err))
    Right _ -> fail "expected UnknownStateError"

  -- 5. Context length validation (incl. infinite lazy lists), maxContexts bound,
  --    and order-1 smoothed unseen state uniform row.
  assertEq "short ctx prob" (Left SeedTooShortError) (probability [] "A" nul2)
  assertEq "long ctx prob" (Left UnknownStateError) (probability ["A", "B", "C"] "A" nul2)
  assertEq "infinite ctx prob bounded" (Left UnknownStateError)
    (probability (repeat "A") "B" trained)
  assertEq "short ctx next" (Left SeedTooShortError) (nextStateWithDraw [] 0.5 nul2)
  assertEq "long ctx next" (Left UnknownStateError) (nextStateWithDraw ["A", "B", "C"] 0.5 nul2)
  assertEq "infinite ctx next bounded" (Left UnknownStateError)
    (nextStateWithDraw (repeat "A") 0.5 trained)
  assertEq "infinite generate seed bounded" (Left ResourceLimitExceededError)
    (generateWithDraws (repeat "A") 5 [0.0, 0.0, 0.0, 0.0] trained)

  ctx0 <- expectRight "new ctx0" (newMarkovChain 2 0.0 [])
  let batch1 = [s | i <- [0 .. 199 :: Int], j <- [0 .. 199 :: Int], s <- [show i, show j]]
      batch2 = [s | i <- [200 .. 399 :: Int], j <- [200 .. 399 :: Int], s <- [show i, show j]]
  ctx1 <- expectRight "train batch1" (train batch1 ctx0)
  case train batch2 ctx1 of
    Left ResourceLimitExceededError -> pure ()
    _ -> fail "FAIL: expected ResourceLimitExceededError when exceeding maxContexts"

  sm0 <- expectRight "new sm0" (newMarkovChain 1 1.0 ["A", "B", "C"])
  sm1 <- expectRight "train sm1" (train ["A", "B"] sm0)
  assertNear "unseen smoothed state uniform" 1e-12 (1.0 / 3.0)
    (either (const (-1.0)) id (probability ["C"] "A" sm1))

nextRand :: Word64 -> Word64
nextRand s = s * 6364136223846793005 + 1442695040888963407

testProperty200 :: IO ()
testProperty200 = go (200 :: Int) 20270105
  where
    go 0 _ = pure ()
    go k seed0 = do
      let s1 = nextRand seed0
          s2 = nextRand s1
          nSteps = 4 + fromIntegral (s1 `mod` 10) :: Int
          toks = [if (nextRand (s2 + fromIntegral i) `mod` 3) == 0 then "A" else "B" | i <- [0 .. nSteps]]
          draws = [fromIntegral (nextRand (s1 + fromIntegral i) `mod` 1000) / 1000.0 | i <- [0 .. 9 :: Int]]
      ch0 <- expectRight "prop ch0" (newMarkovChain 1 1.0 ["A", "B"])
      ch1 <- expectRight "prop ch1" (train toks ch0)
      case generateWithDraws ["A"] 8 draws ch1 of
        Left e -> fail ("property generate failed: " ++ show e)
        Right out -> assertEq ("property len " ++ show k) 8 (length out)
      case stationaryDistribution ch1 of
        Left e -> fail ("property stationary failed: " ++ show e)
        Right dist -> do
          assertNear ("property sum " ++ show k) 1e-8 1.0 (sum (Map.elems dist))
          assert ("property non-neg " ++ show k) (all (>= 0.0) (Map.elems dist))
      go (k - 1) s2

testFuzz10000 :: IO ()
testFuzz10000 = go (10000 :: Int) 31415926
  where
    go 0 _ = pure ()
    go k seed0 = do
      let s1 = nextRand seed0
          s2 = nextRand s1
          s3 = nextRand s2
          ord = fromIntegral (s1 `mod` 5) - 1 :: Int
          alpha = fromIntegral (s2 `mod` 4) - 1.0 :: Double
          draw = fromIntegral (s3 `mod` 12) / 10.0 - 0.1 :: Double
      case newMarkovChain ord alpha ["a", "b"] of
        Left err -> assert "fuzz construct code" (not (null (errorCode err)))
        Right ch0 ->
          case train (take (1 + fromIntegral (s1 `mod` 5)) ["a", "b", "a", "a", "b"]) ch0 of
            Left err -> assert "fuzz train code" (not (null (errorCode err)))
            Right ch1 ->
              case nextStateWithDraw (replicate ord "a") draw ch1 of
                Left err -> assert "fuzz next code" (not (null (errorCode err)))
                Right st -> assert "fuzz state valid" (st `elem` ["a", "b"])
      go (k - 1) s3

runAllTests :: IO Int
runAllTests = do
  cases <- loadCorpus
  assert "markov-chain-v1 has at least 26 vectors" (length cases >= 26)
  forM_ cases runCase
  testStandingRule20Errors
  testSecurityShowcase
  testProperty200
  testFuzz10000
  pure (length cases + 4)

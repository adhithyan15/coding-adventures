-- | Deterministic Level 0 test runner and TAP v14 protocol (TF01 sections 5-6).
--
-- Features:
--
-- * strict CLI parsing (@--seed@, @--sabotage always-pass@, @--nocapture@)
--   with exit code 2 on usage errors and zero stdout on error;
-- * test-id validation (@[A-Za-z0-9._/-]+@, unique) with upfront @Bail out!@;
-- * unsigned UTF-8 byte sorting followed by SplitMix64 Fisher-Yates shuffle;
-- * isolated per-test sub-seeds via 'subSeed';
-- * upfront flushed TAP v14 plan (@1..N@) before any test executes;
-- * synchronous exception containment via 'tryRecoverable' (never swallowing
--   'SomeAsyncException', and never copying exception text into TAP);
-- * closed 15-ID failure vocabulary enforced at the TAP serialization boundary;
-- * YAML 1.2 double-quoted escaping for every control and line-breaking scalar.
module CodingAdventures.TestBootstrap.L0.Harness
  ( -- * Options and CLI parsing
    SabotageMode (..)
  , RunOptions (..)
  , defaultRunOptions
  , parseArgs
    -- * Per-test context
  , Ctx (..)
  , ctxDeepEqual
  , ctxErrorIs
    -- * Suite construction
  , isValidTestId
  , Suite
  , newSuite
  , addTest
  , addPureTest
    -- * Execution results
  , Outcome (..)
  , Summary (..)
  , RunResult (..)
    -- * TAP formatting and execution
  , yamlQuote
  , runSuiteWith
  , runSuite
  , runMainWithArgs
  , runMain
  ) where

import Control.Exception (IOException, evaluate, try)
import qualified Data.ByteString as B
import Data.Char (isDigit, ord)
import Data.List (foldl')
import qualified Data.Map.Strict as M
import qualified Data.Set as Set
import Data.Text (Text)
import qualified Data.Text as T
import qualified Data.Text.Encoding as TE
import Data.Word (Word64)
import Numeric (showHex)
import System.Environment (getArgs)
import System.Exit (ExitCode (..), exitSuccess, exitWith)
import System.IO (Handle, hFlush, stderr, stdout)

import CodingAdventures.TestBootstrap.CorpusJson.Escape (needsEscape)
import CodingAdventures.TestBootstrap.L0.Verdict
import CodingAdventures.TestBootstrap.Pbt.Safe (tryRecoverable)
import CodingAdventures.TestBootstrap.Prng (shuffleOrder, subSeed)
import CodingAdventures.TestBootstrap.Tfv (TfvValue, isValidRecordId)

-- | Sabotage mode for external negative controls (TF01 section 6).
data SabotageMode
  = SabotageNone
  | SabotageAlwaysPass
  deriving (Eq, Show)

-- | Command-line options for an L0 test runner.
data RunOptions = RunOptions
  { optSeed :: !Word64
  , optSabotage :: !SabotageMode
  }
  deriving (Eq, Show)

defaultRunOptions :: RunOptions
defaultRunOptions = RunOptions {optSeed = 0, optSabotage = SabotageNone}

-- | Parses @--seed \<decimal u64\>@, @--sabotage always-pass@, and @--nocapture@.
-- Rejects unknown flags, positional arguments, missing values, non-ASCII
-- digits, negative numbers, and seeds exceeding @2^64 - 1@.
parseArgs :: [String] -> Either String RunOptions
parseArgs = go defaultRunOptions
  where
    go !opts [] = Right opts
    go opts ("--nocapture" : rest) = go opts rest
    go _ ["--seed"] = Left "missing value for --seed"
    go opts ("--seed" : val : rest) = case parseSeed val of
      Left e -> Left e
      Right s -> go (opts {optSeed = s}) rest
    go _ ["--sabotage"] = Left "missing value for --sabotage"
    go opts ("--sabotage" : "always-pass" : rest) =
      go (opts {optSabotage = SabotageAlwaysPass}) rest
    go _ ("--sabotage" : bad : _) =
      Left ("unsupported --sabotage mode: " ++ bad ++ " (expected always-pass)")
    go _ (arg : _) = Left ("unknown argument: " ++ arg)

parseSeed :: String -> Either String Word64
parseSeed s
  | null s = Left "empty --seed value"
  | not (all isAsciiDigit s) = Left ("invalid --seed (expected ASCII decimal u64): " ++ s)
  | otherwise =
      let val :: Integer
          val = foldl' (\acc c -> acc * 10 + toInteger (ord c - ord '0')) 0 s
       in if val > toInteger (maxBound :: Word64)
            then Left ("--seed out of u64 range: " ++ s)
            else Right (fromInteger val)
  where
    isAsciiDigit c = isDigit c && ord c <= 0x39

-- | Per-test execution context carrying the isolated sub-seed and sabotage flag.
data Ctx = Ctx
  { ctxSeed :: !Word64
  , ctxSabotage :: !SabotageMode
  }
  deriving (Eq, Show)

-- | Context-aware 'deepEqual': returns 'Pass' under 'SabotageAlwaysPass'.
ctxDeepEqual :: Ctx -> TfvValue -> TfvValue -> Verdict
ctxDeepEqual ctx actual expected = case ctxSabotage ctx of
  SabotageAlwaysPass -> Pass
  SabotageNone -> deepEqual actual expected

-- | Context-aware 'errorIs': returns 'Pass' under 'SabotageAlwaysPass'.
ctxErrorIs :: Ctx -> Maybe Text -> Text -> Verdict
ctxErrorIs ctx raised expectedId = case ctxSabotage ctx of
  SabotageAlwaysPass -> Pass
  SabotageNone -> errorIs raised expectedId

-- | Valid test id predicate: non-empty ASCII matching @[A-Za-z0-9._/-]+@.
isValidTestId :: Text -> Bool
isValidTestId = isValidRecordId

-- | An ordered collection of named L0 tests and any registration error.
data Suite = Suite
  { suiteTests :: ![(Text, Ctx -> IO Verdict)]
  , suiteSeenIds :: !(Set.Set Text)
  , suiteRegProblem :: !(Maybe Text)
  }

newSuite :: Suite
newSuite = Suite {suiteTests = [], suiteSeenIds = Set.empty, suiteRegProblem = Nothing}

-- | Registers an 'IO' test body in the suite, recording the first invalid or
-- duplicate test id as a pre-run bail-out reason.
addTest :: Text -> (Ctx -> IO Verdict) -> Suite -> Suite
addTest tid body suite
  | Just _ <- suiteRegProblem suite = suite
  | not (isValidTestId tid) = suite {suiteRegProblem = Just "invalid test id"}
  | Set.member tid (suiteSeenIds suite) =
      suite {suiteRegProblem = Just ("duplicate test id: " <> tid)}
  | otherwise =
      suite
        { suiteTests = (tid, body) : suiteTests suite
        , suiteSeenIds = Set.insert tid (suiteSeenIds suite)
        }

-- | Registers a pure test function in the suite.
addPureTest :: Text -> (Ctx -> Verdict) -> Suite -> Suite
addPureTest tid f = addTest tid (pure . f)

data Outcome = Outcome
  { outId :: !Text
  , outVerdict :: !Verdict
  }
  deriving (Eq, Show)

data Summary = Summary
  { sumPassed :: !Int
  , sumFailed :: !Int
  , sumBailed :: !Bool
  , sumExitCode :: !Int
  }
  deriving (Eq, Show)

data RunResult = RunResult
  { resSummary :: !Summary
  , resOutcomes :: ![Outcome]
  }
  deriving (Eq, Show)

-- | Formats a 'Text' as a YAML 1.2 double-quoted scalar, escaping quotes,
-- backslashes, @\\n@, @\\r@, @\\t@, and every character in 'needsEscape' so
-- untrusted failure messages can never forge TAP lines or inject control chars.
yamlQuote :: Text -> Text
yamlQuote t = "\"" <> T.concatMap esc t <> "\""
  where
    esc :: Char -> Text
    esc '\n' = "\\n"
    esc '\r' = "\\r"
    esc '\t' = "\\t"
    esc '\\' = "\\\\"
    esc '"' = "\\\""
    esc ch
      | needsEscape ch =
          let cp = ord ch
              h = showHex cp ""
           in if cp > 0xFFFF
                then T.pack ("\\U" ++ replicate (8 - length h) '0' ++ h)
                else T.pack ("\\u" ++ replicate (4 - length h) '0' ++ h)
      | otherwise = T.singleton ch

writeUtf8 :: Handle -> Text -> IO ()
writeUtf8 h txt = B.hPut h (TE.encodeUtf8 txt)

-- | Runs the suite, writing TAP v14 output to @outH@.  Propagates any
-- 'IOException' from writing or flushing @outH@ and rethrows asynchronous
-- exceptions.
runSuiteWith :: Handle -> RunOptions -> Suite -> IO RunResult
runSuiteWith outH opts suite = do
  writeUtf8
    outH
    ( "TAP version 14\n# tf-lane: haskell\n# tf-seed: "
        <> T.pack (show (optSeed opts))
        <> "\n"
    )
  case suiteRegProblem suite of
    Just reason -> do
      writeUtf8 outH ("Bail out! " <> reason <> "\n")
      hFlush outH
      pure (RunResult (Summary 0 0 True 1) [])
    Nothing -> do
      let testMap = M.fromList (suiteTests suite)
          orderedIds = shuffleOrder (optSeed opts) (M.keys testMap)
      writeUtf8 outH ("1.." <> T.pack (show (length orderedIds)) <> "\n")
      hFlush outH
      stepRun 1 0 0 [] testMap orderedIds
  where
    stepRun :: Int -> Int -> Int -> [Outcome] -> M.Map Text (Ctx -> IO Verdict) -> [Text] -> IO RunResult
    stepRun _ !passed !failed acc _ [] = do
      hFlush outH
      let code = if failed == 0 then 0 else 1
      pure (RunResult (Summary passed failed False code) (reverse acc))
    stepRun !idx !passed !failed acc testMap (tid : rest) = do
      let ctx = Ctx {ctxSeed = subSeed (optSeed opts) tid, ctxSabotage = optSabotage opts}
          body = testMap M.! tid
      r <- tryRecoverable $ do
        v <- body ctx
        evaluate (forceVerdict v)
        pure v
      let verdict = case r of
            Right v -> v
            Left _ -> Fail "panic" "the test panicked"
      case verdict of
        Pass -> do
          writeUtf8 outH ("ok " <> T.pack (show idx) <> " - " <> tid <> "\n")
          stepRun (idx + 1) (passed + 1) failed (Outcome tid Pass : acc) testMap rest
        Fail fid msg
          | not (isRegisteredFailureId fid) -> do
              writeUtf8 outH "Bail out! invalid failure id\n"
              hFlush outH
              pure (RunResult (Summary passed failed True 1) (reverse acc))
          | otherwise -> do
              writeUtf8
                outH
                ( "not ok "
                    <> T.pack (show idx)
                    <> " - "
                    <> tid
                    <> "\n  ---\n  failure_id: "
                    <> yamlQuote fid
                    <> "\n  message: "
                    <> yamlQuote msg
                    <> "\n  ...\n"
                )
              stepRun (idx + 1) passed (failed + 1) (Outcome tid verdict : acc) testMap rest

-- | Runs the suite writing TAP v14 output to 'stdout'.
runSuite :: RunOptions -> Suite -> IO RunResult
runSuite = runSuiteWith stdout

-- | Process-level entry point with injectable handles and arguments.
-- Returns exit code @0@ (all passed), @1@ (failure, bail-out, or write error),
-- or @2@ (CLI usage error with empty @outH@).
runMainWithArgs :: Handle -> Handle -> [String] -> Suite -> IO Int
runMainWithArgs outH errH args suite = case parseArgs args of
  Left errMsg -> do
    writeUtf8 errH (T.pack errMsg <> "\n")
    hFlush errH
    pure 2
  Right opts -> do
    res <- try (runSuiteWith outH opts suite) :: IO (Either IOException RunResult)
    case res of
      Left ioErr -> do
        _ <- try (writeUtf8 errH ("tap output error: " <> T.pack (show ioErr) <> "\n") >> hFlush errH) :: IO (Either IOException ())
        pure 1
      Right runRes -> pure (sumExitCode (resSummary runRes))

-- | Standard @main@ helper: parses CLI arguments from 'getArgs', runs the
-- suite on 'stdout'/'stderr', and exits with code @0@, @1@, or @2@.
runMain :: Suite -> IO ()
runMain suite = do
  args <- getArgs
  code <- runMainWithArgs stdout stderr args suite
  if code == 0 then exitSuccess else exitWith (ExitFailure code)

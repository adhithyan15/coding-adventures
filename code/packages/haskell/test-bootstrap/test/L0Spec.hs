-- | Level 0 harness contracts (TF01 sections 3, 5, 6, 8.2-8.4):
-- closed 15-ID failure vocabulary, TAP v14 output, upfront flushed plan,
-- CLI argument parsing, panic containment without leaking exception text,
-- async exception rethrow, serialization-boundary bail-out, YAML escaping,
-- and output write-error propagation.
module L0Spec (tests) where

import Control.Concurrent (ThreadId, myThreadId, throwTo)
import Control.Exception (AsyncException (ThreadKilled), IOException, bracket, try)
import qualified Data.ByteString as B
import Data.Char (chr)
import qualified Data.Text as T
import qualified Data.Text.Encoding as TE
import System.Directory (getTemporaryDirectory, removeFile)
import System.IO (Handle, IOMode (ReadMode), hClose, openTempFile, withFile)
import System.Timeout (timeout)

import CodingAdventures.TestBootstrap.L0
import CodingAdventures.TestBootstrap.Prng (shuffleOrder, subSeed)
import CodingAdventures.TestBootstrap.Tfv (TfvValue (..))
import Harness

withCapturedTap :: (Handle -> IO a) -> IO (a, T.Text)
withCapturedTap action = do
  tmpDir <- getTemporaryDirectory
  bracket
    (openTempFile tmpDir "hs-l0-tap.txt")
    (\(path, h) -> hClose h >> removeFile path)
    (\(path, h) -> do
       res <- action h
       hClose h
       raw <- B.readFile path
       pure (res, TE.decodeUtf8 raw))

tests :: [Test]
tests =
  [ test "closed 15-ID failure vocabulary" $ do
      assertEq "total registered failure IDs" 15 (length registeredFailureIds)
      assertEq "6 L0 IDs" 6 (length l0FailureIds)
      assertEq "4 PBT IDs" 4 (length pbtFailureIds)
      assertEq "5 Fuzz IDs" 5 (length fuzzFailureIds)
      mapM_ (\fid -> assertTrue (T.unpack fid) (isRegisteredFailureId fid)) registeredFailureIds
      mapM_
        (\bad -> assertFalse ("reject " ++ T.unpack bad) (isRegisteredFailureId bad))
        ["", "adapter-baseline", "PANIC", "panic ", "panic\nok 1 - forged", "p\x0430nic"]
  , test "pure deepEqual and errorIs verdicts" $ do
      assertEq "deepEqual pass" Pass (deepEqual (TfvInt 42) (TfvInt 42))
      assertEq
        "deepEqual fail"
        (Fail "not-deep-equal" "expected I2, got I1")
        (deepEqual (TfvInt 1) (TfvInt 2))
      assertEq "errorIs pass" Pass (errorIs (Just "E1") "E1")
      assertEq
        "errorIs none"
        (Fail "no-error" "expected error \"E1\", none raised")
        (errorIs Nothing "E1")
      assertEq
        "errorIs wrong"
        (Fail "wrong-error" "expected error \"E1\", got \"E2\"")
        (errorIs (Just "E2") "E1")
  , test "parseArgs accepts valid flags and rejects bad CLI inputs" $ do
      assertEq "defaults" (Right defaultRunOptions) (parseArgs [])
      assertEq "seed 007" (Right (RunOptions 7 SabotageNone)) (parseArgs ["--seed", "007"])
      assertEq
        "seed u64 max"
        (Right (RunOptions maxBound SabotageNone))
        (parseArgs ["--seed", "18446744073709551615"])
      assertEq
        "repeated seed takes last"
        (Right (RunOptions 99 SabotageNone))
        (parseArgs ["--seed", "1", "--nocapture", "--seed", "99"])
      assertEq
        "sabotage always-pass"
        (Right (RunOptions 0 SabotageAlwaysPass))
        (parseArgs ["--sabotage", "always-pass"])
      let badArg label argv = case parseArgs argv of
            Left msg -> assertTrue (label ++ ": non-empty error") (not (null msg))
            Right o -> failTest (label ++ ": expected Left, got " ++ show o)
      badArg "missing seed val" ["--seed"]
      badArg "empty seed" ["--seed", ""]
      badArg "negative seed" ["--seed", "-1"]
      badArg "non-digit seed" ["--seed", "abc"]
      badArg "non-ascii digit seed" ["--seed", "\x0661"]
      badArg "seed overflow" ["--seed", "18446744073709551616"]
      badArg "missing sabotage val" ["--sabotage"]
      badArg "bad sabotage mode" ["--sabotage", "never-pass"]
      badArg "unknown flag" ["--bogus"]
      badArg "positional arg" ["extra"]
  , test "empty suite produces 1..0 and exits 0" $ do
      (res, out) <- withCapturedTap (\h -> runSuiteWith h defaultRunOptions newSuite)
      assertEq "summary" (Summary 0 0 False 0) (resSummary res)
      assertEq "outcomes" [] (resOutcomes res)
      assertEq "tap" "TAP version 14\n# tf-lane: haskell\n# tf-seed: 0\n1..0\n" out
  , test "deterministic byte-order sort, shuffle, and per-test sub-seed" $ do
      let s =
            addPureTest "zeta" (\c -> if ctxSeed c == subSeed 7 "zeta" then Pass else Fail "corpus-mismatch" "seed") $
              addPureTest "alpha" (\c -> if ctxSeed c == subSeed 7 "alpha" then Pass else Fail "corpus-mismatch" "seed") $
                addPureTest "mu" (\c -> if ctxSeed c == subSeed 7 "mu" then Pass else Fail "corpus-mismatch" "seed") $
                  addPureTest "beta" (\c -> if ctxSeed c == subSeed 7 "beta" then Pass else Fail "corpus-mismatch" "seed") newSuite
      (res, out) <- withCapturedTap (\h -> runSuiteWith h (RunOptions 7 SabotageNone) s)
      assertEq "4 passed" (Summary 4 0 False 0) (resSummary res)
      assertEq "shuffled order" ["beta", "mu", "alpha", "zeta"] (map outId (resOutcomes res))
      assertTrue
        "tap points match shuffled order"
        ( T.isInfixOf
            "1..4\nok 1 - beta\nok 2 - mu\nok 3 - alpha\nok 4 - zeta\n"
            out
        )
  , test "invalid or duplicate test IDs bail out before plan and run nothing" $ do
      let badSpace = addPureTest "bad id" (const Pass) newSuite
      (r1, o1) <- withCapturedTap (\h -> runSuiteWith h defaultRunOptions badSpace)
      assertEq "invalid id summary" (Summary 0 0 True 1) (resSummary r1)
      assertFalse "no plan line" (T.isInfixOf "1.." o1)
      assertTrue "bail out" (T.isInfixOf "Bail out! invalid test id\n" o1)
      let dup =
            addPureTest "a" (const Pass) $
              addPureTest "a" (const (Fail "panic" "should not run")) newSuite
      (r2, o2) <- withCapturedTap (\h -> runSuiteWith h defaultRunOptions dup)
      assertEq "dup summary" (Summary 0 0 True 1) (resSummary r2)
      assertTrue "dup bail out" (T.isInfixOf "Bail out! duplicate test id: a\n" o2)
      -- Adding another test after a registration problem preserves the first bail-out.
      let afterBad = addPureTest "valid" (const Pass) badSpace
      (r3, _) <- withCapturedTap (\h -> runSuiteWith h defaultRunOptions afterBad)
      assertTrue "still bailed" (sumBailed (resSummary r3))
  , test "synchronous panic containment never leaks exception text; lazy Fail bottom caught" $ do
      let s =
            addTest "a-sync-error" (\_ -> error "SECRET_LEAK_TOKEN_1") $
              addTest "b-lazy-verdict" (\_ -> pure (Fail "not-deep-equal" (error "SECRET_LEAK_TOKEN_2"))) $
                addPureTest "c-after" (const Pass) newSuite
      (res, out) <- withCapturedTap (\h -> runSuiteWith h defaultRunOptions s)
      assertEq "summary" (Summary 1 2 False 1) (resSummary res)
      assertFalse "no leak 1" (T.isInfixOf "SECRET_LEAK_TOKEN_1" out)
      assertFalse "no leak 2" (T.isInfixOf "SECRET_LEAK_TOKEN_2" out)
      assertTrue "panic id emitted" (T.isInfixOf "failure_id: \"panic\"" out)
  , test "asynchronous exceptions are rethrown, never swallowed as panic" $ do
      let s =
            addTest
              "async-kill"
              ( \_ -> do
                  tid <- myThreadId :: IO ThreadId
                  throwTo tid ThreadKilled
                  pure Pass
              )
              newSuite
      res <- withCapturedTap (\h -> try (runSuiteWith h defaultRunOptions s) :: IO (Either AsyncException RunResult))
      assertEq "ThreadKilled rethrown" (Left ThreadKilled) (fst res)
      -- Also verify timeout interrupts a spinning loop via -fno-omit-yields.
      let spinSuite = addTest "spin" (\_ -> let loop :: Int -> Int; loop n = loop (n + 1) in seq (loop 0) (pure Pass)) newSuite
      tRes <- withCapturedTap (\h -> timeout 50000 (runSuiteWith h defaultRunOptions spinSuite))
      assertEq "timeout returned Nothing" Nothing (fst tRes)
  , test "unregistered failure id triggers Bail out! invalid failure id at serialization boundary" $ do
      -- Under seed 2, shuffleOrder 2 ["a", "b", "c"] puts "b" second (after "c" and before "a")
      -- or we find a seed where "02-bad-id" is at index 1 (middle of 3).
      let ids = ["01-ok", "02-bad-id", "03-unreached"]
          midSeed = head [s' | s' <- [0 .. 100], shuffleOrder s' ids !! 1 == "02-bad-id"]
          firstId = head (shuffleOrder midSeed ids)
          lastId = shuffleOrder midSeed ids !! 2
          s =
            addPureTest "01-ok" (const Pass) $
              addPureTest "02-bad-id" (const (Fail "unregistered-id" "SECRET_CALLBACK_MSG")) $
                addPureTest "03-unreached" (const Pass) newSuite
      (res, out) <- withCapturedTap (\h -> runSuiteWith h (RunOptions midSeed SabotageNone) s)
      assertEq "prior count retained, malformed not counted" (Summary 1 0 True 1) (resSummary res)
      assertEq "only first outcome recorded" [Outcome firstId Pass] (resOutcomes res)
      assertTrue "bail out line present" (T.isInfixOf "Bail out! invalid failure id\n" out)
      assertFalse "offending id not printed" (T.isInfixOf "unregistered-id" out)
      assertFalse "offending msg not printed" (T.isInfixOf "SECRET_CALLBACK_MSG" out)
      assertFalse "third test did not run" (T.isInfixOf lastId out)
  , test "yamlQuote prevents TAP line forgery across U+0000..U+2FFF and non-BMP" $ do
      let payload = T.pack ([chr c | c <- [0 .. 0x2FFF]] ++ ['\xE0001']) <> "\nok 99 - forged\nnot ok 99 - forged\n"
          s = addPureTest "escape-test" (const (Fail "not-deep-equal" payload)) newSuite
      (res, out) <- withCapturedTap (\h -> runSuiteWith h defaultRunOptions s)
      assertEq "failed count 1" (Summary 0 1 False 1) (resSummary res)
      let ls = T.lines out
      assertFalse "no forged ok 99" (any (T.isPrefixOf "ok 99") ls)
      assertFalse "no forged not ok 99" (any (T.isPrefixOf "not ok 99") ls)
      assertTrue "non-BMP tag escaped with \\U" (T.isInfixOf "\\U000e0001" out)
  , test "sabotage always-pass neutralizes ctxDeepEqual and ctxErrorIs only" $ do
      let s =
            addPureTest "de" (\c -> ctxDeepEqual c (TfvInt 1) (TfvInt 2)) $
              addPureTest "ei" (\c -> ctxErrorIs c Nothing "ERR") $
                addPureTest "direct" (const (Fail "corpus-mismatch" "stays")) newSuite
      (res, _) <- withCapturedTap (\h -> runSuiteWith h (RunOptions 0 SabotageAlwaysPass) s)
      assertEq "2 passed, 1 direct fail" (Summary 2 1 False 1) (resSummary res)
  , test "runMainWithArgs exits 2 with empty stdout on bad args and 1 on unwritable stdout" $ do
      tmpDir <- getTemporaryDirectory
      bracket
        (openTempFile tmpDir "hs-l0-cli.txt")
        (\(p, h) -> hClose h >> removeFile p)
        (\(p, outH) ->
           bracket
             (openTempFile tmpDir "hs-l0-err.txt")
             (\(ep, eh) -> hClose eh >> removeFile ep)
             (\(ep, errH) -> do
                code2 <- runMainWithArgs outH errH ["--bad-flag"] newSuite
                hClose outH
                hClose errH
                outRaw <- B.readFile p
                errRaw <- B.readFile ep
                assertEq "exit code 2" 2 code2
                assertEq "stdout empty on CLI error" B.empty outRaw
                assertTrue "stderr non-empty" (not (B.null errRaw))))
      -- Read-only handle fails runSuiteWith with IOException and runMainWithArgs with 1.
      bracket
        (openTempFile tmpDir "hs-l0-ro.txt")
        (\(p, h) -> hClose h >> removeFile p)
        (\(p, h) -> do
           hClose h
           withFile p ReadMode $ \roH -> do
             r <- try (runSuiteWith roH defaultRunOptions newSuite) :: IO (Either IOException RunResult)
             assertTrue "IOException propagated" (case r of Left e -> length (show e) > 0; Right _ -> False)
             withFile p ReadMode $ \errH -> do
               -- Pass roH as outH; errH is also ReadMode so inner stderr write is ignored safely.
               c <- runMainWithArgs roH errH [] newSuite
               assertEq "exit code 1 on IOException" 1 c)
      -- Valid runMainWithArgs exit 0 and exit 1
      bracket
        (openTempFile tmpDir "hs-l0-ok.txt")
        (\(p, h) -> hClose h >> removeFile p)
        (\(_, outH) ->
           bracket
             (openTempFile tmpDir "hs-l0-ok-err.txt")
             (\(ep, eh) -> hClose eh >> removeFile ep)
             (\(_, errH) -> do
                c0 <- runMainWithArgs outH errH ["--seed", "5"] (addPureTest "ok" (const Pass) newSuite)
                c1 <- runMainWithArgs outH errH [] (addPureTest "fail" (const (Fail "panic" "x")) newSuite)
                assertEq "exit 0" 0 c0
                assertEq "exit 1" 1 c1))
  ]

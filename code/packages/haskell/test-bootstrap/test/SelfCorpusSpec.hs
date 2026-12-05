-- | 85-case @test-bootstrap-v1@ self-corpus conformance, sabotage parity,
-- and malformed/mismatch coverage for @L0.SelfCorpus@.
module SelfCorpusSpec (tests) where

import Control.Exception (bracket)
import qualified Data.ByteString as B
import qualified Data.Set as Set
import System.Directory (getTemporaryDirectory, removeFile)
import System.IO (hClose, openTempFile)

import CodingAdventures.TestBootstrap.L0
import CodingAdventures.TestBootstrap.Tfv (TfvRecord (..), TfvValue (..), parseFile)
import Fixture (readBootstrapTfv)
import Harness

tests :: [Test]
tests =
  [ test "85-case test-bootstrap-v1 self-corpus passes and matches sabotage set equality" $ do
      raw <- readBootstrapTfv
      recs <- case parseFile raw of
        Left e -> failTest ("failed to parse test-bootstrap-v1/cases.tfv: " ++ e)
        Right rs -> pure rs
      assertEq "85 cases" selfCorpusCaseCount (length recs)

      let suite = buildSelfCorpusSuite recs
      tmpDir <- getTemporaryDirectory
      (normalRes, sabotageRes) <-
        bracket
          (openTempFile tmpDir "hs-sc-1.txt")
          (\(p, h) -> hClose h >> removeFile p)
          (\(_, h1) ->
             bracket
               (openTempFile tmpDir "hs-sc-2.txt")
               (\(p, h) -> hClose h >> removeFile p)
               (\(_, h2) -> do
                  r1 <- runSuiteWith h1 defaultRunOptions suite
                  r2 <- runSuiteWith h2 (RunOptions 0 SabotageAlwaysPass) suite
                  pure (r1, r2)))

      assertEq "normal summary" (Summary selfCorpusCaseCount 0 False 0) (resSummary normalRes)
      assertTrue "normal all pass" (all ((== Pass) . outVerdict) (resOutcomes normalRes))

      -- TF01 section 8.4: under --sabotage always-pass, the set of not ok ids
      -- is exactly the set of deep_equal / error_is records with verdict="fail".
      let expectedFailIds =
            Set.fromList
              [ recId r
              | r <- recs
              , lookup "op" (recFields r) `elem` [Just (TfvText "deep_equal"), Just (TfvText "error_is")]
              , lookup "verdict" (recFields r) == Just (TfvText "fail")
              ]
          actualFailIds =
            Set.fromList
              [ outId o
              | o <- resOutcomes sabotageRes
              , case outVerdict o of
                  Fail "corpus-mismatch" _ -> True
                  _ -> False
              ]
      assertTrue "non-empty sabotage fail set" (not (Set.null expectedFailIds))
      assertEq "sabotage set equality" expectedFailIds actualFailIds
      assertEq "sabotage exit code 1" 1 (sumExitCode (resSummary sabotageRes))
      assertFalse "sabotage did not bail" (sumBailed (resSummary sabotageRes))
  , test "evaluateRecord handles malformed records and mismatches across all 8 ops" $ do
      let ctx = Ctx 0 SabotageNone
          isMalformed (Fail "corpus-malformed" _) = True
          isMalformed _ = False
          isMismatch (Fail "corpus-mismatch" _) = True
          isMismatch _ = False

      assertTrue "missing op" (isMalformed (evaluateRecord ctx (TfvRecord "x" [])))
      assertTrue "non-text op" (isMalformed (evaluateRecord ctx (TfvRecord "x" [("op", TfvInt 1)])))
      assertTrue "unknown op" (isMalformed (evaluateRecord ctx (TfvRecord "x" [("op", TfvText "bogus")])))

      -- deep_equal malformed variants
      assertTrue "de missing fields" (isMalformed (evaluateRecord ctx (TfvRecord "x" [("op", TfvText "deep_equal")])))
      assertTrue "de extra field on pass" (isMalformed (evaluateRecord ctx (TfvRecord "x" [("op", TfvText "deep_equal"), ("actual", TfvNull), ("expected", TfvNull), ("verdict", TfvText "pass"), ("failure_id", TfvText "x")])))
      assertTrue "de missing failure_id on fail" (isMalformed (evaluateRecord ctx (TfvRecord "x" [("op", TfvText "deep_equal"), ("actual", TfvNull), ("expected", TfvNull), ("verdict", TfvText "fail")])))
      assertTrue "de non-text failure_id" (isMalformed (evaluateRecord ctx (TfvRecord "x" [("op", TfvText "deep_equal"), ("actual", TfvNull), ("expected", TfvNull), ("verdict", TfvText "fail"), ("failure_id", TfvInt 1)])))
      assertTrue "de bad verdict" (isMalformed (evaluateRecord ctx (TfvRecord "x" [("op", TfvText "deep_equal"), ("actual", TfvNull), ("expected", TfvNull), ("verdict", TfvText "maybe")])))
      assertTrue "de mismatch pass vs fail" (isMismatch (evaluateRecord ctx (TfvRecord "x" [("op", TfvText "deep_equal"), ("actual", TfvInt 1), ("expected", TfvInt 2), ("verdict", TfvText "pass")])))
      assertTrue "de mismatch wrong failure_id" (isMismatch (evaluateRecord ctx (TfvRecord "x" [("op", TfvText "deep_equal"), ("actual", TfvInt 1), ("expected", TfvInt 2), ("verdict", TfvText "fail"), ("failure_id", TfvText "panic")])))

      -- error_is malformed / mismatch
      assertTrue "ei missing" (isMalformed (evaluateRecord ctx (TfvRecord "x" [("op", TfvText "error_is")])))
      assertTrue "ei bad raised type" (isMalformed (evaluateRecord ctx (TfvRecord "x" [("op", TfvText "error_is"), ("raised", TfvInt 1), ("expected", TfvText "E"), ("verdict", TfvText "pass")])))

      -- failure_id_valid malformed / mismatch
      assertTrue "fid extra field" (isMalformed (evaluateRecord ctx (TfvRecord "x" [("op", TfvText "failure_id_valid"), ("input", TfvText "panic"), ("valid", TfvBool True), ("extra", TfvNull)])))
      assertTrue "fid bad types" (isMalformed (evaluateRecord ctx (TfvRecord "x" [("op", TfvText "failure_id_valid"), ("input", TfvInt 1), ("valid", TfvBool True)])))
      assertTrue "fid mismatch" (isMismatch (evaluateRecord ctx (TfvRecord "x" [("op", TfvText "failure_id_valid"), ("input", TfvText "panic"), ("valid", TfvBool False)])))

      -- splitmix64 malformed / mismatch
      assertTrue "sm extra" (isMalformed (evaluateRecord ctx (TfvRecord "x" [("op", TfvText "splitmix64"), ("seed", TfvInt 0)])))
      assertTrue "sm out-of-range seed" (isMalformed (evaluateRecord ctx (TfvRecord "x" [("op", TfvText "splitmix64"), ("seed", TfvInt (-1)), ("outputs", TfvList [])])))
      assertTrue "sm mismatch" (isMismatch (evaluateRecord ctx (TfvRecord "x" [("op", TfvText "splitmix64"), ("seed", TfvInt 0), ("outputs", TfvList [TfvInt 0])])))

      -- fnv1a64 malformed / mismatch
      assertTrue "fnv extra" (isMalformed (evaluateRecord ctx (TfvRecord "x" [("op", TfvText "fnv1a64")])))
      assertTrue "fnv bad type" (isMalformed (evaluateRecord ctx (TfvRecord "x" [("op", TfvText "fnv1a64"), ("input", TfvText "a"), ("hash", TfvInt 0)])))
      assertTrue "fnv mismatch" (isMismatch (evaluateRecord ctx (TfvRecord "x" [("op", TfvText "fnv1a64"), ("input", TfvBytes B.empty), ("hash", TfvInt 0)])))

      -- shuffle malformed / mismatch
      assertTrue "shuf extra" (isMalformed (evaluateRecord ctx (TfvRecord "x" [("op", TfvText "shuffle")])))
      assertTrue "shuf bad type" (isMalformed (evaluateRecord ctx (TfvRecord "x" [("op", TfvText "shuffle"), ("seed", TfvInt 0), ("ids", TfvList [TfvInt 1]), ("order", TfvList [])])))
      assertTrue "shuf mismatch" (isMismatch (evaluateRecord ctx (TfvRecord "x" [("op", TfvText "shuffle"), ("seed", TfvInt 0), ("ids", TfvList [TfvText "a", TfvText "b"]), ("order", TfvList [TfvText "b", TfvText "a"])])))

      -- sub_seed malformed / mismatch
      assertTrue "ss extra" (isMalformed (evaluateRecord ctx (TfvRecord "x" [("op", TfvText "sub_seed")])))
      assertTrue "ss bad type" (isMalformed (evaluateRecord ctx (TfvRecord "x" [("op", TfvText "sub_seed"), ("seed", TfvInt 0), ("test_id", TfvInt 1), ("sub_seed", TfvInt 0)])))
      assertTrue "ss mismatch" (isMismatch (evaluateRecord ctx (TfvRecord "x" [("op", TfvText "sub_seed"), ("seed", TfvInt 0), ("test_id", TfvText "a"), ("sub_seed", TfvInt 0)])))

      -- tfv_reject malformed / mismatch
      assertTrue "tr extra" (isMalformed (evaluateRecord ctx (TfvRecord "x" [("op", TfvText "tfv_reject")])))
      assertTrue "tr bad type" (isMalformed (evaluateRecord ctx (TfvRecord "x" [("op", TfvText "tfv_reject"), ("text", TfvInt 1)])))
      assertTrue "tr mismatch when accepted" (isMismatch (evaluateRecord ctx (TfvRecord "x" [("op", TfvText "tfv_reject"), ("text", TfvText "tfv 1\n")])))
  ]

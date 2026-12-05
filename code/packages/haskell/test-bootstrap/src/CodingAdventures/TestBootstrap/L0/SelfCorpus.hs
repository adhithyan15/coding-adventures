-- | Pure evaluator for the shared @test-bootstrap-v1@ self-corpus
-- (@code/specs/fixtures/test-bootstrap-v1/cases.tfv@, TF01 section 4).
--
-- This module performs zero I/O so the library package retains an empty
-- capability profile.  The standalone CLI binary @self-corpus-runner@ reads
-- @cases.tfv@ and passes the parsed records to 'buildSelfCorpusSuite'.
module CodingAdventures.TestBootstrap.L0.SelfCorpus
  ( buildSelfCorpusSuite
  , evaluateRecord
  , selfCorpusCaseCount
  ) where

import Data.Foldable (foldl')
import qualified Data.ByteString as B
import qualified Data.Map.Strict as M
import qualified Data.Set as Set
import Data.Text (Text)
import qualified Data.Text as T
import Data.Word (Word64)

import CodingAdventures.TestBootstrap.L0.Harness
  ( Ctx
  , Suite
  , addPureTest
  , ctxDeepEqual
  , ctxErrorIs
  , newSuite
  )
import CodingAdventures.TestBootstrap.L0.Verdict
  ( Verdict (..)
  , isRegisteredFailureId
  )
import CodingAdventures.TestBootstrap.Prng
  ( fnv1a64
  , shuffleOrder
  , stepU64
  , subSeed
  )
import CodingAdventures.TestBootstrap.Tfv
  ( TfvRecord (..)
  , TfvValue (..)
  , parseFileText
  )

-- | Expected number of records in @test-bootstrap-v1/cases.tfv@.
selfCorpusCaseCount :: Int
selfCorpusCaseCount = 85

-- | Turns parsed TFV records into an L0 'Suite'.
buildSelfCorpusSuite :: [TfvRecord] -> Suite
buildSelfCorpusSuite = foldl' (\s rec' -> addPureTest (recId rec') (`evaluateRecord` rec') s) newSuite

-- | Evaluates one @test-bootstrap-v1@ record under the given 'Ctx'.
evaluateRecord :: Ctx -> TfvRecord -> Verdict
evaluateRecord ctx (TfvRecord _ fields) =
  let fm = M.fromList fields
      fieldKeys = M.keysSet fm
      malformed = Fail "corpus-malformed"
      mismatch = Fail "corpus-mismatch"
   in case M.lookup "op" fm of
        Nothing -> malformed "missing op field"
        Just (TfvText op) -> case op of
          "deep_equal" -> case (M.lookup "actual" fm, M.lookup "expected" fm, M.lookup "verdict" fm) of
            (Just actual, Just expected, Just (TfvText verd)) ->
              checkVerdictShape fieldKeys ["op", "actual", "expected", "verdict"] verd fm $ \expectedVerdict ->
                compareVerdict expectedVerdict (ctxDeepEqual ctx actual expected)
            _ -> malformed "deep_equal requires actual, expected, and text verdict"
          "error_is" -> case (M.lookup "raised" fm, M.lookup "expected" fm, M.lookup "verdict" fm) of
            (Just raisedVal, Just (TfvText expectedId), Just (TfvText verd)) ->
              case asMaybeText raisedVal of
                Nothing -> malformed "error_is raised must be null or text"
                Just raised ->
                  checkVerdictShape fieldKeys ["op", "raised", "expected", "verdict"] verd fm $ \expectedVerdict ->
                    compareVerdict expectedVerdict (ctxErrorIs ctx raised expectedId)
            _ -> malformed "error_is requires raised (null|text), expected (text), and verdict (text)"
          "failure_id_valid" ->
            if fieldKeys /= Set.fromList ["op", "input", "valid"]
              then malformed "failure_id_valid requires exactly op, input, valid"
              else case (M.lookup "input" fm, M.lookup "valid" fm) of
                (Just (TfvText cand), Just (TfvBool expectedValid)) ->
                  let got = isRegisteredFailureId cand
                   in if got == expectedValid
                        then Pass
                        else mismatch ("expected valid=" <> showT expectedValid <> ", got " <> showT got)
                _ -> malformed "failure_id_valid requires text input and bool valid"
          "splitmix64" ->
            if fieldKeys /= Set.fromList ["op", "seed", "outputs"]
              then malformed "splitmix64 requires exactly op, seed, outputs"
              else case (M.lookup "seed" fm >>= asU64, M.lookup "outputs" fm >>= asIntList) of
                (Just seed, Just expectedOuts) ->
                  let got = takeOutputs (length expectedOuts) seed
                   in if got == expectedOuts
                        then Pass
                        else mismatch ("splitmix64 outputs mismatch: expected " <> showT expectedOuts <> ", got " <> showT got)
                _ -> malformed "splitmix64 requires u64 seed and int list outputs"
          "fnv1a64" ->
            if fieldKeys /= Set.fromList ["op", "input", "hash"]
              then malformed "fnv1a64 requires exactly op, input, hash"
              else case (M.lookup "input" fm >>= asBytes, M.lookup "hash" fm >>= asU64) of
                (Just bs, Just expectedHash) ->
                  let got = fnv1a64 bs
                   in if got == expectedHash
                        then Pass
                        else mismatch ("expected fnv1a64 " <> showT expectedHash <> ", got " <> showT got)
                _ -> malformed "fnv1a64 requires bytes input and u64 hash"
          "shuffle" ->
            if fieldKeys /= Set.fromList ["op", "seed", "ids", "order"]
              then malformed "shuffle requires exactly op, seed, ids, order"
              else case (M.lookup "seed" fm >>= asU64, M.lookup "ids" fm >>= asTextList, M.lookup "order" fm >>= asTextList) of
                (Just seed, Just ids, Just expectedOrder) ->
                  let got = shuffleOrder seed ids
                   in if got == expectedOrder
                        then Pass
                        else mismatch ("expected order " <> showT expectedOrder <> ", got " <> showT got)
                _ -> malformed "shuffle requires u64 seed and text lists ids, order"
          "sub_seed" ->
            if fieldKeys /= Set.fromList ["op", "seed", "test_id", "sub_seed"]
              then malformed "sub_seed requires exactly op, seed, test_id, sub_seed"
              else case (M.lookup "seed" fm >>= asU64, M.lookup "test_id" fm >>= asText, M.lookup "sub_seed" fm >>= asU64) of
                (Just seed, Just tid, Just expectedSub) ->
                  let got = subSeed seed tid
                   in if got == expectedSub
                        then Pass
                        else mismatch ("expected sub_seed " <> showT expectedSub <> ", got " <> showT got)
                _ -> malformed "sub_seed requires u64 seed, text test_id, and u64 sub_seed"
          "tfv_reject" ->
            if fieldKeys /= Set.fromList ["op", "text"]
              then malformed "tfv_reject requires exactly op, text"
              else case M.lookup "text" fm >>= asText of
                Just txt -> case parseFileText txt of
                  Left _ -> Pass
                  Right _ -> mismatch "expected TFV parser to reject invalid document"
                Nothing -> malformed "tfv_reject requires text field"
          other -> malformed ("unknown op: " <> other)
        Just _ -> malformed "op field must be text"
  where
    checkVerdictShape :: Set.Set Text -> [Text] -> Text -> M.Map Text TfvValue -> (Either Text () -> Verdict) -> Verdict
    checkVerdictShape actualKeys baseKeys verd fm k = case verd of
      "pass"
        | actualKeys == Set.fromList baseKeys -> k (Right ())
        | otherwise -> Fail "corpus-malformed" "passing verdict must not have extra fields"
      "fail"
        | actualKeys == Set.fromList ("failure_id" : baseKeys) -> case M.lookup "failure_id" fm of
            Just (TfvText fid) -> k (Left fid)
            _ -> Fail "corpus-malformed" "failure_id must be text"
        | otherwise -> Fail "corpus-malformed" "failing verdict requires failure_id field"
      _ -> Fail "corpus-malformed" ("verdict must be \"pass\" or \"fail\", got: " <> verd)

    compareVerdict :: Either Text () -> Verdict -> Verdict
    compareVerdict (Right ()) Pass = Pass
    compareVerdict (Right ()) (Fail fid msg) =
      Fail "corpus-mismatch" ("expected pass, got fail (" <> fid <> ": " <> msg <> ")")
    compareVerdict (Left expectedFid) Pass =
      Fail "corpus-mismatch" ("expected fail (" <> expectedFid <> "), got pass")
    compareVerdict (Left expectedFid) (Fail actualFid _)
      | actualFid == expectedFid = Pass
      | otherwise =
          Fail "corpus-mismatch" ("expected failure_id " <> expectedFid <> ", got " <> actualFid)

    asU64 :: TfvValue -> Maybe Word64
    asU64 (TfvInt n)
      | n >= 0 && n <= toInteger (maxBound :: Word64) = Just (fromInteger n)
    asU64 _ = Nothing

    asText :: TfvValue -> Maybe Text
    asText (TfvText t) = Just t
    asText _ = Nothing

    asBytes :: TfvValue -> Maybe B.ByteString
    asBytes (TfvBytes b) = Just b
    asBytes _ = Nothing

    asMaybeText :: TfvValue -> Maybe (Maybe Text)
    asMaybeText TfvNull = Just Nothing
    asMaybeText (TfvText t) = Just (Just t)
    asMaybeText _ = Nothing

    asTextList :: TfvValue -> Maybe [Text]
    asTextList (TfvList xs) = mapM asText xs
    asTextList _ = Nothing

    asIntList :: TfvValue -> Maybe [Integer]
    asIntList (TfvList xs) = mapM (\case TfvInt n -> Just n; _ -> Nothing) xs
    asIntList _ = Nothing

    takeOutputs :: Int -> Word64 -> [Integer]
    takeOutputs 0 _ = []
    takeOutputs k s =
      let (w, s') = stepU64 s
       in toInteger w : takeOutputs (k - 1) s'

    showT :: Show a => a -> Text
    showT = T.pack . show

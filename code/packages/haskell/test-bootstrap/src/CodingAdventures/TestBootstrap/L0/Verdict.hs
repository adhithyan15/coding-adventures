-- | Pure Level 0 verdict core and closed 15-ID failure vocabulary
-- (TF01 sections 3 and 5.3).
--
-- The functions in this module are total and pure: they perform no I/O, throw
-- no exceptions, and read no configuration.  'Fail' intentionally places no
-- runtime restriction on its failure-id field so that the TAP serialization
-- boundary in "CodingAdventures.TestBootstrap.L0.Harness" can enforce
-- 'isRegisteredFailureId' even for hand-constructed verdicts.
module CodingAdventures.TestBootstrap.L0.Verdict
  ( -- * Closed 15-ID failure vocabulary
    l0FailureIds
  , pbtFailureIds
  , fuzzFailureIds
  , registeredFailureIds
  , isRegisteredFailureId
    -- * Verdicts
  , Verdict (..)
  , forceVerdict
  , deepEqual
  , errorIs
  ) where

import qualified Data.Set as Set
import Data.Text (Text)
import qualified Data.Text as T

import CodingAdventures.TestBootstrap.CorpusJson.Escape (escapeText)
import qualified CodingAdventures.TestBootstrap.Pbt.Types as Pbt
import CodingAdventures.TestBootstrap.Tfv (TfvValue, encodeValue, valuesEqual)

-- | The six L0 failure ids (TF01 section 5.3).
l0FailureIds :: [Text]
l0FailureIds =
  [ "not-deep-equal"
  , "no-error"
  , "wrong-error"
  , "panic"
  , "corpus-mismatch"
  , "corpus-malformed"
  ]

-- | The four VER05 property-based testing failure ids (reused from
-- "CodingAdventures.TestBootstrap.Pbt.Types").
pbtFailureIds :: [Text]
pbtFailureIds = Pbt.failureIds

-- | The five VER06 fuzzing failure ids.
fuzzFailureIds :: [Text]
fuzzFailureIds =
  [ "fuzz-crash"
  , "fuzz-timeout"
  , "fuzz-oom"
  , "fuzz-leak"
  , "fuzz-panic"
  ]

-- | Complete closed 15-ID TF01 failure vocabulary in canonical order.
registeredFailureIds :: [Text]
registeredFailureIds = l0FailureIds ++ pbtFailureIds ++ fuzzFailureIds

registeredFailureIdSet :: Set.Set Text
registeredFailureIdSet = Set.fromList registeredFailureIds

-- | 'True' iff @candidate@ belongs to the closed 15-ID protocol vocabulary.
isRegisteredFailureId :: Text -> Bool
isRegisteredFailureId = (`Set.member` registeredFailureIdSet)

-- | Outcome of a single L0 test body.
data Verdict
  = Pass
  | Fail !Text !Text
  deriving (Eq, Show)

-- | Fully evaluates a 'Verdict' (including both 'Text' payloads of 'Fail') so
-- any lazy bottom inside a returned verdict fails inside the runner's
-- exception boundary rather than mid-stream.
forceVerdict :: Verdict -> ()
forceVerdict Pass = ()
forceVerdict (Fail fid msg) = T.length fid `seq` T.length msg `seq` ()

-- | Pure TF01 section 3.1 deep equality verdict.
deepEqual :: TfvValue -> TfvValue -> Verdict
deepEqual actual expected
  | valuesEqual actual expected = Pass
  | otherwise =
      Fail
        "not-deep-equal"
        ("expected " <> encodeValue expected <> ", got " <> encodeValue actual)

-- | Pure TF01 section 3.2 error-matching verdict.
errorIs :: Maybe Text -> Text -> Verdict
errorIs Nothing expectedId =
  Fail "no-error" ("expected error " <> quoteDebug expectedId <> ", none raised")
errorIs (Just raised) expectedId
  | raised == expectedId = Pass
  | otherwise =
      Fail
        "wrong-error"
        ("expected error " <> quoteDebug expectedId <> ", got " <> quoteDebug raised)

quoteDebug :: Text -> Text
quoteDebug t = "\"" <> escapeText True t <> "\""

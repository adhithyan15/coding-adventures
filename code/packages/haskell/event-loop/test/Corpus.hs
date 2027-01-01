module Corpus
  ( Json(..)
  , SourceSpec(..)
  , HandlerRule(..)
  , HandlerSpec(..)
  , LoopCase(..)
  , loadCorpus
  ) where

import Control.Exception (throwIO)
import Data.Char (isDigit, isSpace)
import System.IO (IOMode(ReadMode), hFileSize, hGetContents, withFile)

maxCorpusBytes :: Integer
maxCorpusBytes = 1048576

maxJsonDepth :: Int
maxJsonDepth = 32

corpusPath :: FilePath
corpusPath = "../../../specs/fixtures/event-loop-v1/cases.json"

data Json
  = JObject [(String, Json)]
  | JArray [Json]
  | JString String
  | JBool Bool
  | JInt Integer
  deriving (Eq, Show)

data SourceSpec = SourceSpec
  { ssName :: String
  , ssPolls :: [[String]]
  } deriving (Eq, Show)

data HandlerRule = HandlerRule
  { hrOnEvent :: String
  , hrAction :: String
  } deriving (Eq, Show)

data HandlerSpec = HandlerSpec
  { hsName :: String
  , hsRules :: [HandlerRule]
  } deriving (Eq, Show)

data LoopCase = LoopCase
  { lcId :: String
  , lcOutcome :: String
  , lcErrorKind :: Maybe String
  , lcSources :: [SourceSpec]
  , lcHandlers :: [HandlerSpec]
  , lcMaxIterations :: Int
  , lcRuns :: Int
  , lcEmitIdle :: Bool
  , lcStopBeforeRun :: Bool
  , lcStopOnPollSource :: Maybe String
  , lcStopOnPollIndex :: Maybe Int
  , lcExpectedTrace :: [String]
  } deriving (Eq, Show)

parseJson :: String -> Either String Json
parseJson input = do
  (v, rest) <- parseValue 0 (skip input)
  if null (skip rest)
    then Right v
    else Left "trailing content after JSON root"

skip :: String -> String
skip = dropWhile isSpace

parseValue :: Int -> String -> Either String (Json, String)
parseValue depth _
  | depth > maxJsonDepth = Left "JSON nesting depth exceeded"
parseValue depth ('{' : r) = parseObject (depth + 1) (skip r) []
parseValue depth ('[' : r) = parseArray (depth + 1) (skip r) []
parseValue _ ('"' : r) = do
  (s, rest) <- parseString r ""
  Right (JString s, rest)
parseValue _ ('t' : 'r' : 'u' : 'e' : r) = Right (JBool True, r)
parseValue _ ('f' : 'a' : 'l' : 's' : 'e' : r) = Right (JBool False, r)
parseValue _ ('-' : s@(c : _))
  | isDigit c =
      let (ds, rest) = span isDigit s
       in Right (JInt (negate (read ds)), rest)
parseValue _ s@(c : _)
  | isDigit c =
      let (ds, rest) = span isDigit s
       in Right (JInt (read ds), rest)
parseValue _ s = Left ("unexpected JSON token near: " ++ take 20 s)

parseString :: String -> String -> Either String (String, String)
parseString ('"' : r) acc = Right (reverse acc, r)
parseString ('\\' : '"' : r) acc = parseString r ('"' : acc)
parseString ('\\' : '\\' : r) acc = parseString r ('\\' : acc)
parseString ('\\' : 'n' : r) acc = parseString r ('\n' : acc)
parseString ('\\' : 'r' : r) acc = parseString r ('\r' : acc)
parseString ('\\' : 't' : r) acc = parseString r ('\t' : acc)
parseString ('\\' : c : r) acc = parseString r (c : acc)
parseString (c : r) acc = parseString r (c : acc)
parseString [] _ = Left "unterminated JSON string"

parseObject :: Int -> String -> [(String, Json)] -> Either String (Json, String)
parseObject _ ('}' : r) acc = Right (JObject (reverse acc), r)
parseObject depth ('"' : r) acc = do
  (k, r1) <- parseString r ""
  case skip r1 of
    ':' : r2 -> do
      (v, r3) <- parseValue depth (skip r2)
      case skip r3 of
        ',' : r4 -> parseObject depth (skip r4) ((k, v) : acc)
        '}' : r4 -> Right (JObject (reverse ((k, v) : acc)), r4)
        _ -> Left "expected ',' or '}' in object"
    _ -> Left "expected ':' after object key"
parseObject _ _ _ = Left "malformed JSON object"

parseArray :: Int -> String -> [Json] -> Either String (Json, String)
parseArray _ (']' : r) acc = Right (JArray (reverse acc), r)
parseArray depth s acc = do
  (v, r1) <- parseValue depth s
  case skip r1 of
    ',' : r2 -> parseArray depth (skip r2) (v : acc)
    ']' : r2 -> Right (JArray (reverse (v : acc)), r2)
    _ -> Left "expected ',' or ']' in array"

readBounded :: FilePath -> IO String
readBounded path = withFile path ReadMode $ \h -> do
  size <- hFileSize h
  if size > maxCorpusBytes
    then throwIO (userError "corpus exceeds byte limit")
    else do
      content <- hGetContents h
      length content `seq` pure content

loadCorpus :: IO [LoopCase]
loadCorpus = do
  text <- readBounded corpusPath
  case parseJson text of
    Left err -> fail ("corpus parse error: " ++ err)
    Right (JObject top) ->
      case (lookup "version" top, lookup "cases" top) of
        (Just (JInt 1), Just (JArray items)) -> mapM decodeCase items
        _ -> fail "corpus: missing version=1 or cases array"
    Right _ -> fail "corpus: root must be a JSON object"

decodeCase :: Json -> IO LoopCase
decodeCase (JObject fs) = do
  cid <- reqString "id" fs
  outcome <- reqString "outcome" fs
  let errKind = optString "error_kind" fs
  sources <- reqArray "sources" fs >>= mapM decodeSource
  handlers <- reqArray "handlers" fs >>= mapM decodeHandler
  maxIter <- fromInteger <$> reqInt "max_iterations" fs
  let runs = maybe 1 fromInteger (optInt "runs" fs)
      emitIdle = maybe False id (optBool "emit_idle" fs)
      stopBefore = maybe False id (optBool "stop_before_run" fs)
      stopSrc = optString "stop_on_poll_source" fs
      stopIdx = fmap fromInteger (optInt "stop_on_poll_index" fs)
  expected <- case lookup "expected_trace" fs of
    Nothing -> pure []
    Just (JArray xs) -> mapM asString xs
    Just _ -> fail "expected_trace must be an array"
  pure LoopCase
    { lcId = cid
    , lcOutcome = outcome
    , lcErrorKind = errKind
    , lcSources = sources
    , lcHandlers = handlers
    , lcMaxIterations = maxIter
    , lcRuns = runs
    , lcEmitIdle = emitIdle
    , lcStopBeforeRun = stopBefore
    , lcStopOnPollSource = stopSrc
    , lcStopOnPollIndex = stopIdx
    , lcExpectedTrace = expected
    }
decodeCase _ = fail "case entry must be an object"

decodeSource :: Json -> IO SourceSpec
decodeSource (JObject fs) = do
  name <- reqString "name" fs
  pollRows <- reqArray "polls" fs
  polls <- mapM decodeStringList pollRows
  pure SourceSpec { ssName = name, ssPolls = polls }
decodeSource _ = fail "source must be an object"

decodeHandler :: Json -> IO HandlerSpec
decodeHandler (JObject fs) = do
  name <- reqString "name" fs
  ruleItems <- reqArray "rules" fs
  rules <- mapM decodeRule ruleItems
  pure HandlerSpec { hsName = name, hsRules = rules }
decodeHandler _ = fail "handler must be an object"

decodeRule :: Json -> IO HandlerRule
decodeRule (JObject fs) = do
  ev <- reqString "on_event" fs
  act <- reqString "action" fs
  pure HandlerRule { hrOnEvent = ev, hrAction = act }
decodeRule _ = fail "rule must be an object"

decodeStringList :: Json -> IO [String]
decodeStringList (JArray xs) = mapM asString xs
decodeStringList _ = fail "expected array of strings"

asString :: Json -> IO String
asString (JString s) = pure s
asString _ = fail "expected JSON string"

reqString :: String -> [(String, Json)] -> IO String
reqString k fs = case lookup k fs of
  Just (JString s) -> pure s
  _ -> fail ("missing string field: " ++ k)

optString :: String -> [(String, Json)] -> Maybe String
optString k fs = case lookup k fs of
  Just (JString s) -> Just s
  _ -> Nothing

reqInt :: String -> [(String, Json)] -> IO Integer
reqInt k fs = case lookup k fs of
  Just (JInt n) -> pure n
  _ -> fail ("missing int field: " ++ k)

optInt :: String -> [(String, Json)] -> Maybe Integer
optInt k fs = case lookup k fs of
  Just (JInt n) -> Just n
  _ -> Nothing

optBool :: String -> [(String, Json)] -> Maybe Bool
optBool k fs = case lookup k fs of
  Just (JBool b) -> Just b
  _ -> Nothing

reqArray :: String -> [(String, Json)] -> IO [Json]
reqArray k fs = case lookup k fs of
  Just (JArray xs) -> pure xs
  _ -> fail ("missing array field: " ++ k)

module Corpus
  ( Json(..)
  , MarkovCase(..)
  , loadCorpus
  ) where

import Control.Exception (throwIO)
import Data.Char (chr, digitToInt, isDigit, isHexDigit, isSpace)
import System.IO (IOMode(ReadMode), hFileSize, hGetContents, hSetEncoding, utf8, withFile)

maxCorpusBytes :: Integer
maxCorpusBytes = 1048576

maxJsonDepth :: Int
maxJsonDepth = 32

corpusPath :: FilePath
corpusPath = "../../../specs/fixtures/markov-chain-v1/cases.json"

data Json
  = JObject [(String, Json)]
  | JArray [Json]
  | JString String
  | JBool Bool
  | JInt Integer
  | JNumber Double
  deriving (Eq, Show)

data MarkovCase = MarkovCase
  { mcId :: String
  , mcOp :: String
  , mcOutcome :: String
  , mcErrorKind :: Maybe String
  , mcFields :: [(String, Json)]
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
parseValue _ s@(c : _)
  | c == '-' || isDigit c = parseNum s
parseValue _ s = Left ("unexpected JSON token near: " ++ take 20 s)

parseNum :: String -> Either String (Json, String)
parseNum s =
  let (tok, rest) = span isNumChar s
   in if null tok
        then Left "invalid JSON number"
        else if any (`elem` (".eE" :: String)) tok
          then Right (JNumber (read tok), rest)
          else Right (JInt (read tok), rest)
  where
    isNumChar ch = isDigit ch || ch `elem` ("-+.eE" :: String)

parseString :: String -> String -> Either String (String, String)
parseString ('"' : r) acc = Right (reverse acc, r)
parseString ('\\' : '"' : r) acc = parseString r ('"' : acc)
parseString ('\\' : '\\' : r) acc = parseString r ('\\' : acc)
parseString ('\\' : 'n' : r) acc = parseString r ('\n' : acc)
parseString ('\\' : 'r' : r) acc = parseString r ('\r' : acc)
parseString ('\\' : 't' : r) acc = parseString r ('\t' : acc)
parseString ('\\' : 'u' : h1 : h2 : h3 : h4 : r) acc
  | all isHexDigit [h1, h2, h3, h4] =
      let code = foldl (\a c -> a * 16 + digitToInt c) 0 [h1, h2, h3, h4]
       in parseString r (chr code : acc)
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
  hSetEncoding h utf8
  size <- hFileSize h
  if size > maxCorpusBytes
    then throwIO (userError "corpus exceeds byte limit")
    else do
      content <- hGetContents h
      length content `seq` pure content

loadCorpus :: IO [MarkovCase]
loadCorpus = do
  text <- readBounded corpusPath
  case parseJson text of
    Left err -> fail ("corpus parse error: " ++ err)
    Right (JObject top) ->
      case (lookup "version" top, lookup "cases" top) of
        (Just (JInt 1), Just (JArray items)) -> mapM decodeCase items
        _ -> fail "corpus: missing version=1 or cases array"
    Right _ -> fail "corpus: root must be a JSON object"

decodeCase :: Json -> IO MarkovCase
decodeCase (JObject fs) = do
  cid <- case lookup "id" fs of
    Just (JString s) -> pure s
    _ -> fail "missing id"
  op <- case lookup "operation" fs of
    Just (JString s) -> pure s
    _ -> fail "missing operation"
  outcome <- case lookup "outcome" fs of
    Just (JString s) -> pure s
    _ -> fail "missing outcome"
  let ek = case lookup "error_kind" fs of
        Just (JString s) -> Just s
        _ -> Nothing
  pure MarkovCase
    { mcId = cid
    , mcOp = op
    , mcOutcome = outcome
    , mcErrorKind = ek
    , mcFields = fs
    }
decodeCase _ = fail "case entry must be an object"

module Corpus
  ( BrotliCase (..)
  , loadCorpus
  , decodeHex
  ) where

import Control.Exception (throwIO)
import Data.ByteString (ByteString)
import qualified Data.ByteString as BS
import Data.Char (digitToInt, isDigit, isHexDigit, isSpace)
import Data.Word (Word8)
import System.IO (IOMode (ReadMode), hFileSize, hGetContents, hSetEncoding, utf8, withFile)

maxCorpusBytes :: Integer
maxCorpusBytes = 1048576

maxJsonDepth :: Int
maxJsonDepth = 32

corpusPath :: FilePath
corpusPath = "../../../specs/fixtures/brotli-cmp06-v1/cases.json"

data Json
  = JObject [(String, Json)]
  | JArray [Json]
  | JString String
  | JInt Integer
  deriving (Eq, Show)

data BrotliCase = BrotliCase
  { bcId :: String
  , bcOp :: String
  , bcOutcome :: String
  , bcErrorKind :: Maybe String
  , bcInputHex :: Maybe String
  , bcWireHex :: Maybe String
  , bcExpectedWireLen :: Maybe Int
  , bcMaxDecompBytes :: Maybe Int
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
parseValue _ s@(c : _)
  | c == '-' || isDigit c = parseInt s
parseValue _ s = Left ("unexpected JSON token near: " ++ take 20 s)

parseInt :: String -> Either String (Json, String)
parseInt s =
  let (tok, rest) = span (\ch -> ch == '-' || isDigit ch) s
   in if null tok
        then Left "invalid JSON integer"
        else Right (JInt (read tok), rest)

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
  hSetEncoding h utf8
  size <- hFileSize h
  if size > maxCorpusBytes
    then throwIO (userError "corpus exceeds byte limit")
    else do
      content <- hGetContents h
      length content `seq` pure content

loadCorpus :: IO [BrotliCase]
loadCorpus = do
  text <- readBounded corpusPath
  case parseJson text of
    Left err -> fail ("corpus parse error: " ++ err)
    Right (JObject top) ->
      case (lookup "version" top, lookup "cases" top) of
        (Just (JInt 1), Just (JArray items)) -> mapM decodeCase items
        _ -> fail "corpus: missing version=1 or cases array"
    Right _ -> fail "corpus: root must be a JSON object"

decodeCase :: Json -> IO BrotliCase
decodeCase (JObject fs) = do
  cid <- reqStr "id" fs
  op <- reqStr "operation" fs
  outcome <- reqStr "outcome" fs
  pure BrotliCase
    { bcId = cid
    , bcOp = op
    , bcOutcome = outcome
    , bcErrorKind = optStr "error_kind" fs
    , bcInputHex = optStr "input_hex" fs
    , bcWireHex = optStr "wire_hex" fs
    , bcExpectedWireLen = optInt "expected_wire_length" fs
    , bcMaxDecompBytes = optInt "max_decompressed_bytes" fs
    }
decodeCase _ = fail "case entry must be an object"

reqStr :: String -> [(String, Json)] -> IO String
reqStr k fs =
  case lookup k fs of
    Just (JString s) -> pure s
    _ -> fail ("missing string field: " ++ k)

optStr :: String -> [(String, Json)] -> Maybe String
optStr k fs =
  case lookup k fs of
    Just (JString s) -> Just s
    _ -> Nothing

optInt :: String -> [(String, Json)] -> Maybe Int
optInt k fs =
  case lookup k fs of
    Just (JInt n) -> Just (fromInteger n)
    _ -> Nothing

decodeHex :: String -> IO ByteString
decodeHex hexStr = go hexStr []
  where
    go [] acc = pure (BS.pack (reverse acc))
    go (hi : lo : rest) acc
      | isHexDigit hi && isHexDigit lo =
          let byte = fromIntegral (digitToInt hi * 16 + digitToInt lo) :: Word8
           in go rest (byte : acc)
    go _ _ = fail "invalid hex string in corpus"

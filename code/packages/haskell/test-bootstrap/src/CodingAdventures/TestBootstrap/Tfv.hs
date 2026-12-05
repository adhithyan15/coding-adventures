-- | Strict parser, typed AST, canonical encoder, and deep equality for TFV v1,
-- the line-oriented corpus transport of TF01 section 2.
--
-- > tfv 1
-- > # comment
-- > <id> R<n> K<field> <value> K<field> <value> ...
--
-- A value is one of
--
-- > N  T  F                 null, true, false
-- > I<int>                  canonical decimal integer, at most 1000 digits
-- > D<16 hex>               IEEE-754 big-endian bit pattern, lowercase
-- > X<hex>  S<hex>          bytes / UTF-8 text as even-length lowercase hex
-- > L<n> v1 ... vn          list
-- > M<n> k1 v1 ... kn vn    map; no two keys deep-equal
--
-- Tokens are separated by exactly one ASCII space.  Rejected: uppercase or
-- odd-length hex, @I-0@, @I007@, a count that disagrees with the tokens,
-- trailing tokens, doubled spaces, a duplicate field or record id, invalid UTF-8
-- inside @S@, a carriage return in a record line, nesting deeper than 64
-- containers, integers of more than 1000 digits, more than 1 MiB of input and
-- more than 200,000 tokens.  A count is NEVER used to reserve memory.
--
-- Note on equality: 'Eq' on 'TfvValue' is structural AST equality (preserving
-- raw NaN payloads and map entry order for parser/round-trip assertions).
-- Semantic TF01 section 3.1 deep equality is 'valuesEqual'.
module CodingAdventures.TestBootstrap.Tfv
  ( -- * Bounds
    maxTfvInput
  , maxTfvTokens
  , maxTfvDepth
  , maxTfvIntDigits
    -- * Typed AST
  , TfvValue (..)
  , TfvRecord (..)
    -- * Validation and parsing
  , validate
  , valid
  , parseFile
  , parseFileText
    -- * Canonical encoding
  , encodeValue
  , encodeRecord
  , encodeFile
    -- * IEEE-754 bit operations and TF01 deep equality
  , canonicalF64Bits
  , doubleToF64Bits
  , f64BitsToDouble
  , f64Equals
  , valuesEqual
    -- * Identifier predicates
  , isValidRecordId
  , isValidFieldName
  ) where

import Control.Monad (foldM, unless, when)
import Data.Bits (shiftL, (.&.), (.|.))
import qualified Data.ByteString as B
import qualified Data.ByteString.Char8 as BC
import qualified Data.Set as Set
import Data.Text (Text)
import qualified Data.Text as T
import qualified Data.Text.Encoding as TE
import Data.Word (Word64, Word8)
import GHC.Float (castDoubleToWord64, castWord64ToDouble)
import Numeric (showHex)

import CodingAdventures.TestBootstrap.Util (hexLower, isLowerHexEven, unhex, validUtf8)

maxTfvInput, maxTfvTokens, maxTfvDepth, maxTfvIntDigits :: Int
maxTfvInput = 1048576
maxTfvTokens = 200000
maxTfvDepth = 64
maxTfvIntDigits = 1000

-- | Typed TFV v1 value AST (TF01 section 2.2).
data TfvValue
  = TfvNull
  | TfvBool !Bool
  | TfvInt !Integer
  | TfvF64 !Word64
  | TfvBytes !B.ByteString
  | TfvText !Text
  | TfvList ![TfvValue]
  | TfvMap ![(TfvValue, TfvValue)]
  deriving (Eq, Show)

-- | One parsed TFV v1 record with its id and ordered fields.
data TfvRecord = TfvRecord
  { recId :: !Text
  , recFields :: ![(Text, TfvValue)]
  }
  deriving (Eq, Show)

type E = Either String

-- | 'True' when 'validate' accepts the input.
valid :: B.ByteString -> Bool
valid = either (const False) (const True) . validate

-- | 'Right' for a well-formed document, 'Left' with a reason otherwise.
validate :: B.ByteString -> E ()
validate input = parseFile input >> pure ()

-- | Strictly parses a UTF-8 TFV v1 document into records.
parseFileText :: Text -> E [TfvRecord]
parseFileText = parseFile . TE.encodeUtf8

-- | Strictly parses a raw TFV v1 byte string into records.
parseFile :: B.ByteString -> E [TfvRecord]
parseFile input = do
  when (B.length input > maxTfvInput) (Left ("input of " ++ show (B.length input) ++ " bytes exceeds " ++ show maxTfvInput))
  unless (validUtf8 input) (Left "document is not valid UTF-8")
  let ls0 = BC.split '\n' input
      ls = if not (null ls0) && B.null (last ls0) then init ls0 else ls0
  case ls of
    (h : _) | h == "tfv 1" -> pure ()
    _ -> Left "the first line must be exactly \"tfv 1\""
  (_, _, recsRev) <- foldM step (Set.empty, 0 :: Int, []) (zip [2 :: Int ..] (drop 1 ls))
  pure (reverse recsRev)
  where
    step (seen, toks, acc) (n, line)
      | B.null line || BC.head line == '#' = pure (seen, toks, acc)
      | otherwise = case parseRecord line of
          Left e -> Left ("line " ++ show n ++ ": " ++ e)
          Right (ridBs, rec', used) -> do
            when (Set.member ridBs seen) (Left ("line " ++ show n ++ ": duplicate record id"))
            when (toks + used > maxTfvTokens) (Left ("more than " ++ show maxTfvTokens ++ " tokens"))
            pure (Set.insert ridBs seen, toks + used, rec' : acc)

validRecordIdBs :: B.ByteString -> Bool
validRecordIdBs t = not (B.null t) && BC.all ok t
  where
    ok c = (c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') || c `elem` ("._/-" :: String)

validFieldNameBs :: B.ByteString -> Bool
validFieldNameBs t = case BC.uncons t of
  Just (c, rest) -> c >= 'a' && c <= 'z' && BC.all (\x -> (x >= 'a' && x <= 'z') || (x >= '0' && x <= '9') || x == '_') rest
  Nothing -> False

-- | True iff @t@ matches @[A-Za-z0-9._/-]+@ (non-empty ASCII).
isValidRecordId :: Text -> Bool
isValidRecordId = validRecordIdBs . TE.encodeUtf8

-- | True iff @t@ matches @[a-z][a-z0-9_]*@ (non-empty ASCII).
isValidFieldName :: Text -> Bool
isValidFieldName = validFieldNameBs . TE.encodeUtf8

-- | A count: canonical digits, at most 9.
canonicalNat :: B.ByteString -> E Int
canonicalNat t
  | B.null t = Left "empty count"
  | not (BC.all (\c -> c >= '0' && c <= '9') t) = Left "non-digit in count"
  | B.length t > 1 && BC.head t == '0' = Left "leading zero in count"
  | B.length t > 9 = Left "count too large"
  | otherwise = Right (read (BC.unpack t))

parseInt :: B.ByteString -> E Integer
parseInt body = do
  let (neg, digits) = case BC.uncons body of
        Just ('-', rest) -> (True, rest)
        _ -> (False, body)
  when (B.null digits) (Left "empty integer")
  unless (BC.all (\c -> c >= '0' && c <= '9') digits) (Left "non-digit in integer")
  when (BC.head digits == '0' && (B.length digits > 1 || neg)) (Left "non-canonical integer")
  when (B.length digits > maxTfvIntDigits) (Left ("integer of " ++ show (B.length digits) ++ " digits exceeds " ++ show maxTfvIntDigits))
  let !mag = BC.foldl' (\acc c -> acc * 10 + toInteger (fromEnum c - fromEnum '0')) 0 digits
  pure (if neg then negate mag else mag)

parseF64Bits :: B.ByteString -> E Word64
parseF64Bits body = do
  unless (B.length body == 16 && isLowerHexEven body) (Left "float needs exactly 16 lowercase hex digits")
  let raw = unhex body
  pure $! B.foldl' (\acc b -> (acc `shiftL` 8) .|. fromIntegral b) 0 raw

-- | One record line: its id bytes, parsed 'TfvRecord', and token count.
parseRecord :: B.ByteString -> E (B.ByteString, TfvRecord, Int)
parseRecord line = do
  when (BC.elem '\r' line) (Left "carriage return in a record line")
  let tokens = BC.split ' ' line
  when (any B.null tokens) (Left "leading, trailing or doubled space")
  case tokens of
    (rid : rn : rest) -> do
      unless (validRecordIdBs rid) (Left "bad record id")
      unless (BC.head rn == 'R') (Left "expected R<n>")
      count <- canonicalNat (B.drop 1 rn)
      (left, flds) <- fields count rest Set.empty []
      unless (null left) (Left "trailing tokens after the last field")
      pure (rid, TfvRecord (TE.decodeUtf8 rid) (reverse flds), length tokens)
    _ -> Left "a record needs an id and R<n>"
  where
    fields :: Int -> [B.ByteString] -> Set.Set B.ByteString -> [(Text, TfvValue)] -> E ([B.ByteString], [(Text, TfvValue)])
    fields 0 ts _ acc = Right (ts, acc)
    fields k ts seen acc = case ts of
      [] -> Left "record ends early"
      (key : rest) -> do
        let nameBs = B.drop 1 key
        unless (BC.head key == 'K' && validFieldNameBs nameBs) (Left "bad field key")
        when (Set.member key seen) (Left "duplicate field")
        (rest', val, _) <- parseValue 0 rest
        fields (k - 1) rest' (Set.insert key seen) ((TE.decodeUtf8 nameBs, val) : acc)

-- | Reads one value; returns remaining tokens, the parsed 'TfvValue', and a
-- canonical deep-equality key (equal for two values iff TF01 3.1 calls them
-- deep-equal).
parseValue :: Int -> [B.ByteString] -> E ([B.ByteString], TfvValue, B.ByteString)
parseValue _ [] = Left "record ends early"
parseValue depth (tok : rest) =
  let tag = BC.head tok
      body = B.drop 1 tok
   in case tag of
        'N' -> do
          unless (B.null body) (Left "unexpected body")
          pure (rest, TfvNull, tok)
        'T' -> do
          unless (B.null body) (Left "unexpected body")
          pure (rest, TfvBool True, tok)
        'F' -> do
          unless (B.null body) (Left "unexpected body")
          pure (rest, TfvBool False, tok)
        'I' -> do
          n <- parseInt body
          pure (rest, TfvInt n, tok)
        'D' -> do
          bits <- parseF64Bits body
          pure (rest, TfvF64 bits, floatKey tok (B.unpack (unhex body)))
        'X' -> do
          unless (isLowerHexEven body) (Left "bytes need even-length lowercase hex")
          pure (rest, TfvBytes (unhex body), tok)
        'S' -> do
          unless (isLowerHexEven body) (Left "text needs even-length lowercase hex")
          let bs = unhex body
          unless (validUtf8 bs) (Left "text is not strict UTF-8")
          pure (rest, TfvText (TE.decodeUtf8 bs), tok)
        'L' -> container True body depth rest
        'M' -> container False body depth rest
        _ -> Left "unknown tag"

-- | Every NaN equals every NaN; -0 and +0 stay distinct.
floatKey :: B.ByteString -> [Word8] -> B.ByteString
floatKey tok raw = case raw of
  (b0 : b1 : more) ->
    let ex = ((fromIntegral (b0 `mod` 128) :: Int) * 16) + fromIntegral (b1 `div` 16)
        mantissaZero = b1 `mod` 16 == 0 && all (== 0) more
     in if ex == 0x7ff && not mantissaZero then "Dnan" else tok
  _ -> tok

container :: Bool -> B.ByteString -> Int -> [B.ByteString] -> E ([B.ByteString], TfvValue, B.ByteString)
container isList body depth rest = do
  when (depth + 1 > maxTfvDepth) (Left ("nesting deeper than " ++ show maxTfvDepth))
  count <- canonicalNat body
  if isList
    then do
      (rest', vals, keys) <- items count rest [] []
      pure (rest', TfvList (reverse vals), B.concat ["L[", B.intercalate "," (reverse keys), ",]"])
    else do
      (rest', kvs, entries, _) <- pairs count rest [] [] Set.empty
      pure (rest', TfvMap (reverse kvs), B.concat ["M{", B.concat (sortBS entries), "}"])
  where
    items :: Int -> [B.ByteString] -> [TfvValue] -> [B.ByteString] -> E ([B.ByteString], [TfvValue], [B.ByteString])
    items 0 ts vals acc = Right (ts, vals, acc)
    items k ts vals acc = do
      (ts', val, key) <- parseValue (depth + 1) ts
      items (k - 1) ts' (val : vals) (key : acc)
    pairs :: Int -> [B.ByteString] -> [(TfvValue, TfvValue)] -> [B.ByteString] -> Set.Set B.ByteString -> E ([B.ByteString], [(TfvValue, TfvValue)], [B.ByteString], ())
    pairs 0 ts kvs acc _ = Right (ts, kvs, acc, ())
    pairs k ts kvs acc keys = do
      (ts1, kv, kk) <- parseValue (depth + 1) ts
      (ts2, vv, vk) <- parseValue (depth + 1) ts1
      when (Set.member kk keys) (Left "duplicate map key")
      pairs (k - 1) ts2 ((kv, vv) : kvs) (B.concat ["(", kk, "=>", vk, ")"] : acc) (Set.insert kk keys)
    sortBS = Set.toAscList . Set.fromList

-- | Canonicalizes IEEE-754 float64 bits: every NaN becomes @0x7ff8000000000000@,
-- while @-0.0@ (@0x8000000000000000@), @+0.0@, infinities, and all finite bit
-- patterns stay distinct and unchanged.
canonicalF64Bits :: Word64 -> Word64
canonicalF64Bits bits
  | (bits .&. 0x7ff0000000000000) == 0x7ff0000000000000
      && (bits .&. 0x000fffffffffffff) /= 0 =
      0x7ff8000000000000
  | otherwise = bits

-- | Bit-exact conversion from IEEE-754 'Double' to 64-bit unsigned pattern.
doubleToF64Bits :: Double -> Word64
doubleToF64Bits = castDoubleToWord64

-- | Bit-exact conversion from 64-bit unsigned pattern to IEEE-754 'Double'.
f64BitsToDouble :: Word64 -> Double
f64BitsToDouble = castWord64ToDouble

-- | TF01 section 3.1 float64 equality: every NaN equals every NaN; @-0.0 /= +0.0@.
f64Equals :: Double -> Double -> Bool
f64Equals a b = canonicalF64Bits (doubleToF64Bits a) == canonicalF64Bits (doubleToF64Bits b)

-- | TF01 section 3.1 deep equality over typed TFV values.
valuesEqual :: TfvValue -> TfvValue -> Bool
valuesEqual TfvNull TfvNull = True
valuesEqual (TfvBool a) (TfvBool b) = a == b
valuesEqual (TfvInt a) (TfvInt b) = a == b
valuesEqual (TfvF64 a) (TfvF64 b) = canonicalF64Bits a == canonicalF64Bits b
valuesEqual (TfvBytes a) (TfvBytes b) = a == b
valuesEqual (TfvText a) (TfvText b) = a == b
valuesEqual (TfvList xs) (TfvList ys) =
  length xs == length ys && and (zipWith valuesEqual xs ys)
valuesEqual (TfvMap xs) (TfvMap ys) =
  length xs == length ys && all matchEntry xs
  where
    matchEntry (k, v) = case filter (\(k', _) -> valuesEqual k k') ys of
      [(_, v')] -> valuesEqual v v'
      _ -> False
valuesEqual _ _ = False

-- | Encodes a 'TfvValue' into canonical TFV v1 token notation.
encodeValue :: TfvValue -> Text
encodeValue = \case
  TfvNull -> "N"
  TfvBool True -> "T"
  TfvBool False -> "F"
  TfvInt n -> "I" <> T.pack (show n)
  TfvF64 w ->
    let h = showHex w ""
     in "D" <> T.pack (replicate (16 - length h) '0' ++ h)
  TfvBytes bs -> "X" <> T.pack (hexLower bs)
  TfvText t -> "S" <> T.pack (hexLower (TE.encodeUtf8 t))
  TfvList xs ->
    T.intercalate " " (("L" <> T.pack (show (length xs))) : map encodeValue xs)
  TfvMap kvs ->
    T.intercalate " " (("M" <> T.pack (show (length kvs))) : concatMap (\(k, v) -> [encodeValue k, encodeValue v]) kvs)

validateValueForEncode :: Int -> TfvValue -> E ()
validateValueForEncode depth = \case
  TfvInt n ->
    let digits = show (abs n)
     in when (length digits > maxTfvIntDigits) (Left ("integer exceeds " ++ show maxTfvIntDigits ++ " digits"))
  TfvList xs -> do
    when (depth + 1 > maxTfvDepth) (Left ("nesting deeper than " ++ show maxTfvDepth))
    mapM_ (validateValueForEncode (depth + 1)) xs
  TfvMap kvs -> do
    when (depth + 1 > maxTfvDepth) (Left ("nesting deeper than " ++ show maxTfvDepth))
    checkDistinctKeys kvs
    mapM_ (\(k, v) -> validateValueForEncode (depth + 1) k >> validateValueForEncode (depth + 1) v) kvs
  _ -> pure ()
  where
    checkDistinctKeys [] = pure ()
    checkDistinctKeys ((k, _) : rest)
      | any (\(k', _) -> valuesEqual k k') rest = Left "duplicate map key"
      | otherwise = checkDistinctKeys rest

-- | Validates and encodes one 'TfvRecord' as a canonical TFV v1 line.
encodeRecord :: TfvRecord -> E Text
encodeRecord (TfvRecord rid fields) = do
  unless (isValidRecordId rid) (Left ("bad record id: " ++ T.unpack rid))
  checkFields Set.empty fields
  mapM_ (validateValueForEncode 0 . snd) fields
  pure $
    T.intercalate
      " "
      ( rid
          : ("R" <> T.pack (show (length fields)))
          : concatMap (\(k, v) -> ["K" <> k, encodeValue v]) fields
      )
  where
    checkFields _ [] = Right ()
    checkFields seen ((k, _) : rest) = do
      unless (isValidFieldName k) (Left ("bad field name: " ++ T.unpack k))
      when (Set.member k seen) (Left ("duplicate field: " ++ T.unpack k))
      checkFields (Set.insert k seen) rest

-- | Validates and encodes a list of records into a complete TFV v1 document
-- (with trailing newline).
encodeFile :: [TfvRecord] -> E Text
encodeFile recs = do
  checkIds Set.empty recs
  lines' <- mapM encodeRecord recs
  pure (T.intercalate "\n" ("tfv 1" : lines') <> "\n")
  where
    checkIds _ [] = Right ()
    checkIds seen (TfvRecord rid _ : rest) = do
      when (Set.member rid seen) (Left ("duplicate record id: " ++ T.unpack rid))
      checkIds (Set.insert rid seen) rest

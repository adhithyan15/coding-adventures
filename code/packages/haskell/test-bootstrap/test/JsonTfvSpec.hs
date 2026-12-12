-- | The strict JSON reader and the TFV validator, including every rejection
-- class and every cap (VER05n 8).
module JsonTfvSpec (tests) where

import qualified Data.ByteString as B
import qualified Data.ByteString.Char8 as BC
import Data.Either (isLeft, isRight)
import qualified Data.Text.Encoding as TE

import CodingAdventures.TestBootstrap.CorpusJson.StrictJson
import qualified CodingAdventures.TestBootstrap.Tfv as Tfv
import Fixture (readBootstrapTfv, readCorpus, readTfv)
import Harness

ok :: B.ByteString -> Either JsonError Json
ok = parse

rejected :: String -> B.ByteString -> IO ()
rejected label t = case parse t of
  Left (JsonError m) -> assertTrue (label ++ ": a reason is given") (length m > 0)
  Right _ -> failTest (label ++ " must be rejected")

accepted :: String -> B.ByteString -> IO ()
accepted label t = assertTrue (label ++ " must be accepted") (isRight (parse t))

tfvBad :: String -> B.ByteString -> IO ()
tfvBad label t = case Tfv.validate t of
  Left m -> assertTrue (label ++ ": a reason is given") (length m > 0)
  Right () -> failTest (label ++ " must be rejected")

tfvGood :: String -> B.ByteString -> IO ()
tfvGood label t = assertTrue (label ++ " must be accepted") (Tfv.valid t)

tests :: [Test]
tests =
  [ test "json values" $ do
      assertEq "object" (Right (JObject [("a", JArray [JNumber "1", JBool True, JNull])])) (ok "{\"a\": [1, true, null]}")
      assertEq "empty" (Right (JArray [])) (ok " [ ] ")
      assertEq "empty object" (Right (JObject [])) (ok "{}")
  , test "numbers stay text" $ do
      assertEq "30 digits" (Right (JNumber "123456789012345678901234567890")) (ok "123456789012345678901234567890")
      assertEq "exponent" (Right (JNumber "-1.5E+10")) (ok "-1.5E+10")
      assertEq "zero" (Right (JNumber "0")) (ok "0")
  , test "string escapes decode to UTF-8 bytes" $ do
      assertEq "simple" (Right (JString "a\"\\/\b\f\n\r\t")) (ok "\"a\\\"\\\\\\/\\b\\f\\n\\r\\t\"")
      assertEq "BMP" (Right (JString "\195\169")) (ok "\"\\u00e9\"")
      assertEq "pair" (Right (JString "\240\159\152\128")) (ok "\"\\ud83d\\ude00\"")
      assertEq "upper hex" (Right (JString "\195\169")) (ok "\"\\u00E9\"")
  , test "duplicate keys are refused, compared by decoded bytes" $ do
      rejected "plain" "{\"a\":1,\"a\":2}"
      rejected "escaped" "{\"a\":1,\"\\u0061\":2}"
      accepted "different keys" "{\"a\":1,\"b\":2}"
      rejected "nested dup" "[{\"k\":1,\"k\":1}]"
  , test "trailing data and empty input are refused" $ do
      rejected "trailing" "[] x"
      rejected "second doc" "{} {}"
      rejected "empty" ""
      rejected "whitespace only" "  "
  , test "malformed numbers" $
      mapM_ (\t -> rejected (BC.unpack t) t) ["01", "-01", "+1", ".5", "1.", "1e", "1e+", "-", "NaN", "Infinity", "0x10", "00"]
  , test "malformed literals and structure" $
      mapM_
        (\t -> rejected (BC.unpack t) t)
        ["tru", "nul", "True", "[1,]", "{\"a\":1,}", "[1 2]", "{\"a\" 1}", "{a:1}", "[", "{", "{\"a\":}", "// c\n1", "/* c */ 1", "[1,,2]"]
  , test "malformed strings" $ do
      rejected "unterminated" "\"abc"
      rejected "raw newline" "\"a\nb\""
      rejected "raw tab" "\"a\tb\""
      rejected "bad escape" "\"\\x\""
      rejected "lone high" "\"\\ud800\""
      rejected "lone low" "\"\\udc00\""
      rejected "reversed pair" "\"\\udc00\\ud800\""
      rejected "high then non-escape" "\"\\ud800a\""
      rejected "short hex" "\"\\u12\""
      rejected "non-hex" "\"\\u12g4\""
      rejected "trailing escape" "\"\\"
  , test "invalid UTF-8 and a BOM are refused" $ do
      rejected "BOM" "\239\187\191[]"
      rejected "lone continuation" "\"\128\""
      rejected "overlong C0 80" "\"\192\128\""
      rejected "overlong E0 80 80" "\"\224\128\128\""
      rejected "surrogate ED A0 80" "\"\237\160\128\""
      rejected "above 10FFFF" "\"\244\144\128\128\""
      rejected "truncated" "\"\226\130\""
      rejected "FF" "\"\255\""
      accepted "valid multibyte" "\"\226\130\172 \240\159\152\128\""
  , test "depth is capped at 64 containers" $ do
      let nest n = BC.pack (replicate n '[' ++ replicate n ']')
      accepted "64" (nest 64)
      rejected "65" (nest 65)
      let objs n = BC.pack (concat (replicate n "{\"a\":") ++ "1" ++ replicate n '}')
      accepted "64 objects" (objs 64)
      rejected "65 objects" (objs 65)
      rejected "a million deep" (BC.pack (replicate 1000000 '['))
  , test "size and node caps" $ do
      rejected "over 8 MiB" (B.replicate (8 * 1024 * 1024 + 1) 0x20)
      accepted "exactly 8 MiB of whitespace plus a value" (B.append (B.replicate (8 * 1024 * 1024 - 2) 0x20) "[]")
      let arr n = BC.pack ("[" ++ replicate (n - 1) '1' `joinWith` n ++ "]")
          joinWith _ n = concat (replicate (n - 1) "1,") ++ "1"
      accepted "199,999 elements" (arr 199999)
      rejected "200,000 elements" (arr 200000)
  , test "the committed corpus parses strictly and round trips" $ do
      raw <- readCorpus
      assertTrue "parses" (isRight (parse raw))
      rejected "with a trailing byte" (B.append raw "x")
  , test "tfv accepts minimal and valid documents" $ do
      tfvGood "header only" "tfv 1\n"
      tfvGood "header no newline" "tfv 1"
      tfvGood "comment and blank" "tfv 1\n# note\n\nr R1 Kop S706274\n"
      tfvGood "all value kinds" "tfv 1\nr R6 Ka N Kb T Kc F Kd I-12 Ke X00ff Kf L2 I1 I2\n"
      tfvGood "float ok" "tfv 1\nr R1 Kf D3ff0000000000000"
      tfvGood "map ok" "tfv 1\nr R1 Km M2 S61 I1 S62 I2"
  , test "the committed tfv is valid" $ do
      raw <- readTfv
      tfvGood "cases.tfv" raw
  , test "tfv rejections" $ do
      tfvBad "bad header" "bad header\n"
      tfvBad "empty" ""
      tfvBad "header with trailing space" "tfv 1 \n"
      tfvBad "uppercase hex" "tfv 1\nr R1 Kdata XFF\n"
      tfvBad "odd hex" "tfv 1\nr R1 Kdata Xf\n"
      tfvBad "I-0" "tfv 1\nr R1 Kn I-0\n"
      tfvBad "I007" "tfv 1\nr R1 Kn I007\n"
      tfvBad "empty int" "tfv 1\nr R1 Kn I\n"
      tfvBad "count disagrees (too few)" "tfv 1\nr R1 Kl L2 I1\n"
      tfvBad "trailing tokens" "tfv 1\nr R1 Kn I1 I2\n"
      tfvBad "doubled space" "tfv 1\nr  R1 Kn I1\n"
      tfvBad "trailing space" "tfv 1\nr R1 Kn I1 \n"
      tfvBad "duplicate field" "tfv 1\nr R2 Ka I1 Ka I2\n"
      tfvBad "duplicate record" "tfv 1\nr R1 Ka I1\nr R1 Ka I2\n"
      tfvBad "invalid UTF-8 in S" "tfv 1\nr R1 Ks Sff\n"
      tfvBad "invalid UTF-8 bytes" "tfv 1\nr R1 Ks S61\255\n"
      tfvBad "carriage return" "tfv 1\nr R1 Kn I1\r\n"
      tfvBad "bad field key" "tfv 1\nr R1 KBad I1\n"
      tfvBad "field without K" "tfv 1\nr R1 a I1\n"
      tfvBad "bad record id" "tfv 1\nr!x R1 Ka I1\n"
      tfvBad "missing R" "tfv 1\nr X1 Ka I1\n"
      tfvBad "leading zero count" "tfv 1\nr R01 Ka I1\n"
      tfvBad "huge count" "tfv 1\nr R9999999999 Ka I1\n"
      tfvBad "record ends early" "tfv 1\nr R2 Ka I1\n"
      tfvBad "unknown tag" "tfv 1\nr R1 Ka Z1\n"
      tfvBad "N with a body" "tfv 1\nr R1 Ka N1\n"
      tfvBad "short float" "tfv 1\nr R1 Kf D3ff\n"
      tfvBad "duplicate map key" "tfv 1\nr R1 Km M2 S61 I1 S61 I2\n"
  , test "tfv depth, integer, input and token caps" $ do
      let nest n = BC.pack ("tfv 1\nr R1 Kl " ++ concat (replicate n "L1 ") ++ "N\n")
      tfvGood "64 deep" (nest 64)
      tfvBad "65 deep" (nest 65)
      tfvGood "1000 digits" (BC.pack ("tfv 1\nr R1 Kn I1" ++ replicate 999 '0' ++ "\n"))
      tfvBad "1001 digits" (BC.pack ("tfv 1\nr R1 Kn I1" ++ replicate 1000 '0' ++ "\n"))
      tfvBad "over 1 MiB" (B.append "tfv 1\n# " (B.replicate (1048576 + 1) 0x61))
      tfvGood "199,990 tokens" (BC.pack ("tfv 1\nr R1 Kl L199985" ++ concat (replicate 199985 " I0") ++ "\n"))
      tfvBad "200,001 tokens" (BC.pack ("tfv 1\nr R1 Kl L200000" ++ concat (replicate 200000 " I0") ++ "\n"))
      -- a count is never trusted for allocation: this must be refused quickly
      tfvBad "huge list count" "tfv 1\nr R1 Kl L999999999 I0\n"
  , test "tfv parseFile AST, encoder round-trip, and edge rejections" $ do
      tfvBad "BOM before header" "\239\187\191tfv 1\n"
      tfvBad "CRLF header" "tfv 1\r\n"
      tfvGood "CR inside # comment is allowed" "tfv 1\n# comment\r\nr R0\n"
      tfvBad "duplicate NaN map keys" "tfv 1\nr R1 Km M2 D7ff8000000000000 I1 D7ff0000000000001 I2\n"
      tfvBad "map depth 65 rejected" (BC.pack ("tfv 1\nr R1 Km " ++ concat (replicate 65 "M1 N ") ++ "N\n"))
      tfvGood "map depth 64 accepted" (BC.pack ("tfv 1\nr R1 Km " ++ concat (replicate 64 "M1 N ") ++ "N\n"))
      tfvBad "negative 1001 digits rejected" (BC.pack ("tfv 1\nr R1 Kn I-1" ++ replicate 1000 '0' ++ "\n"))
      tfvGood "negative 1000 digits accepted" (BC.pack ("tfv 1\nr R1 Kn I-1" ++ replicate 999 '0' ++ "\n"))
      tfvBad "non-ASCII digit in int" "tfv 1\nr R1 Kn I\217\161\n"
      tfvBad "uppercase hex in D" "tfv 1\nr R1 Kf D3FF0000000000000\n"
      tfvBad "empty count" "tfv 1\nr R\n"
      tfvBad "negative count" "tfv 1\nr R-1\n"
      tfvBad "non-digit count" "tfv 1\nr Rx\n"
      tfvBad "empty record" "tfv 1\nr\n"
      tfvBad "record ends on value" "tfv 1\nr R1 Ka\n"
      tfvBad "T with body" "tfv 1\nr R1 Ka T1\n"
      tfvBad "F with body" "tfv 1\nr R1 Ka F1\n"
      assertLeft "parseFileText rejects bad" (Tfv.parseFileText "not-tfv")
      -- AST & round-trip over test-bootstrap-v1/cases.tfv
      raw <- readBootstrapTfv
      case Tfv.parseFile raw of
        Left e -> failTest ("failed to parse cases.tfv: " ++ e)
        Right recs -> do
          assertEq "85 records in cases.tfv" 85 (length recs)
          case Tfv.encodeFile recs of
            Left e -> failTest ("encodeFile failed: " ++ e)
            Right encoded -> assertEq "canonical round-trip" (TE.decodeUtf8 raw) encoded
  , test "tfv encodeRecord/encodeFile validation and f64 / valuesEqual" $ do
      assertEq "empty file" (Right "tfv 1\n") (Tfv.encodeFile [])
      assertLeft "bad record id" (Tfv.encodeRecord (Tfv.TfvRecord "bad id" []))
      assertLeft "bad field name" (Tfv.encodeRecord (Tfv.TfvRecord "r" [("Bad", Tfv.TfvNull)]))
      assertLeft "dup field" (Tfv.encodeRecord (Tfv.TfvRecord "r" [("a", Tfv.TfvNull), ("a", Tfv.TfvBool True)]))
      assertLeft "dup record" (Tfv.encodeFile [Tfv.TfvRecord "r" [], Tfv.TfvRecord "r" []])
      assertLeft "int >1000 digits" (Tfv.encodeRecord (Tfv.TfvRecord "r" [("a", Tfv.TfvInt (10 ^ (1000 :: Int)))]))
      let deep65 = iterate (\v -> Tfv.TfvList [v]) Tfv.TfvNull !! 65
      assertLeft "depth 65 encode" (Tfv.encodeRecord (Tfv.TfvRecord "r" [("a", deep65)]))
      assertLeft "dup NaN key encode" (Tfv.encodeRecord (Tfv.TfvRecord "r" [("m", Tfv.TfvMap [(Tfv.TfvF64 0x7ff8000000000000, Tfv.TfvNull), (Tfv.TfvF64 0x7ff0000000000001, Tfv.TfvNull)])]))
      -- IEEE-754 bit operations & valuesEqual
      assertEq "-0.0 bits" 0x8000000000000000 (Tfv.doubleToF64Bits (-0.0))
      assertEq "+0.0 bits" 0x0000000000000000 (Tfv.doubleToF64Bits 0.0)
      assertFalse "-0.0 /= +0.0" (Tfv.f64Equals (-0.0) 0.0)
      assertTrue "NaN == NaN" (Tfv.f64Equals (0.0 / 0.0) (Tfv.f64BitsToDouble 0x7ff0000000000001))
      assertEq "canonicalF64Bits preserves -0.0" 0x8000000000000000 (Tfv.canonicalF64Bits 0x8000000000000000)
      assertEq "canonicalF64Bits preserves +Inf" 0x7ff0000000000000 (Tfv.canonicalF64Bits 0x7ff0000000000000)
      assertEq "canonicalF64Bits collapses NaN" 0x7ff8000000000000 (Tfv.canonicalF64Bits 0xfff0000000000042)
      assertTrue "encode L0" (Tfv.encodeValue (Tfv.TfvList []) == "L0")
      assertTrue "encode M0" (Tfv.encodeValue (Tfv.TfvMap []) == "M0")
      assertTrue "encode bytes" (Tfv.encodeValue (Tfv.TfvBytes "\x00\xff") == "X00ff")
      assertTrue "map equal reordered" (Tfv.valuesEqual (Tfv.TfvMap [(Tfv.TfvText "a", Tfv.TfvInt 1), (Tfv.TfvText "b", Tfv.TfvInt 2)]) (Tfv.TfvMap [(Tfv.TfvText "b", Tfv.TfvInt 2), (Tfv.TfvText "a", Tfv.TfvInt 1)]))
      assertFalse "map size differs" (Tfv.valuesEqual (Tfv.TfvMap [(Tfv.TfvText "a", Tfv.TfvInt 1)]) (Tfv.TfvMap []))
      assertTrue "isLeft check" (isLeft (Tfv.encodeRecord (Tfv.TfvRecord "r" [("m", Tfv.TfvMap [(Tfv.TfvInt 1, Tfv.TfvNull), (Tfv.TfvInt 1, Tfv.TfvNull)])])))
      assertTrue "isValidRecordId" (Tfv.isValidRecordId "a.b_c/d-1" && not (Tfv.isValidRecordId ""))
      assertTrue "isValidFieldName" (Tfv.isValidFieldName "a_1" && not (Tfv.isValidFieldName "1a"))
  ]

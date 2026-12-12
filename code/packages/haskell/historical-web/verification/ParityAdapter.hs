-- A tiny persistent line worker for the optional Python parity audit.
-- Input is a concatenation of six-hex-digit Unicode code points; output is
-- one ASCII-only JSON record for each HWEB00 document.
module Main (main) where

import Data.Array (elems)
import Data.Char (chr, ord)
import Numeric (readHex, showHex)
import System.IO (hIsEOF, stdin)
import HistoricalWeb

main :: IO ()
main = loop
  where
    loop = do
      atEnd <- hIsEOF stdin
      if atEnd
        then pure ()
        else do
          line <- getLine
          putStrLn (renderResult (parseHtmlTags1992 (decodeCodePoints line)))
          loop

decodeCodePoints :: String -> String
decodeCodePoints [] = []
decodeCodePoints encoded =
  case readHex (take 6 encoded) of
    [(value, "")] -> chr value : decodeCodePoints (drop 6 encoded)
    _ -> error "invalid six-digit codepoint in parity input"

renderResult :: Either HistoricalWebError HtmlDocument -> String
renderResult (Left failure) =
  "{\"error\":\""
    ++ jsonString (show (errorKind failure))
    ++ "\",\"offset\":"
    ++ maybe "null" show (errorOffset failure)
    ++ "}"
renderResult (Right document) =
  "{\"nodes\":["
    ++ joinWith "," (map renderNode (elems (documentNodes document)))
    ++ "],\"attributes\":["
    ++ joinWith "," (map renderAttribute (elems (documentAttributes document)))
    ++ "],\"root_count\":"
    ++ show (rootCount document)
    ++ ",\"first_root\":"
    ++ show (firstRoot document)
    ++ "}"

renderNode :: HtmlNode -> String
renderNode node =
  "{\"kind\":"
    ++ jsonString
      (case nodeKind node of
        HtmlText -> "text"
        HtmlElement -> "element")
    ++ ",\"parent_index\":"
    ++ show (parentIndex node)
    ++ ",\"first_child_index\":"
    ++ show (firstChildIndex node)
    ++ ",\"next_sibling_index\":"
    ++ show (nextSiblingIndex node)
    ++ ",\"tag\":"
    ++ maybe "null" jsonString (nodeTag node)
    ++ ",\"text\":"
    ++ maybe "null" jsonString (nodeText node)
    ++ ",\"first_attribute_index\":"
    ++ show (firstAttributeIndex node)
    ++ ",\"attribute_count\":"
    ++ show (nodeAttributeCount node)
    ++ "}"

renderAttribute :: HtmlAttribute -> String
renderAttribute attribute =
  "{\"name\":"
    ++ jsonString (attributeName attribute)
    ++ ",\"value\":"
    ++ maybe "null" jsonString (attributeValue attribute)
    ++ "}"

jsonString :: String -> String
jsonString value = '"' : concatMap escape value ++ "\""
  where
    escape character =
      case character of
        '"' -> "\\\""
        '\\' -> "\\\\"
        '\b' -> "\\b"
        '\f' -> "\\f"
        '\n' -> "\\n"
        '\r' -> "\\r"
        '\t' -> "\\t"
        _
          | ord character < 0x20 -> unicodeEscape (ord character)
          | ord character <= 0x7e -> [character]
          | otherwise -> concatMap unicodeEscape (utf16Units (ord character))

    unicodeEscape codePoint = "\\u" ++ pad4 (showHex codePoint "")
    pad4 digits = replicate (4 - length digits) '0' ++ digits

    utf16Units codePoint
      | codePoint <= 0xffff = [codePoint]
      | otherwise =
          let scalar = codePoint - 0x10000
           in [0xd800 + scalar `div` 0x400, 0xdc00 + scalar `mod` 0x400]

joinWith :: String -> [String] -> String
joinWith _ [] = ""
joinWith separator (first : rest) = first ++ concatMap (separator ++) rest

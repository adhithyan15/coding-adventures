module Main (main) where

import Data.Array (elems)
import qualified Data.ByteString as B
import HistoricalWeb
import Assurance (runAssurance)

check :: (Eq a, Show a) => String -> a -> a -> IO ()
check label actual expected = if actual == expected then pure () else error (label ++ ": got " ++ show actual ++ ", expected " ++ show expected)

main :: IO ()
main = do
  runAssurance
  let address = B.pack [47,120]
  check "request encoder" (encodeHttp09Request address) (Right (B.pack [71,69,84,32,47,120,13,10]))
  check "request parser" (parseHttp09Request (B.pack [71,69,84,32,47,120,10])) (Right address)
  check "invalid address offset" (encodeHttp09Request (B.pack [47,32])) (Left (HistoricalWebError InvalidAddress (Just 1)))
  check "response decoder" (decodeHttp09Response (B.pack [65,0,13,10])) (Right "A\0\r\n")
  check "invalid response offset" (decodeHttp09Response (B.pack [65,128])) (Left (HistoricalWebError InvalidResponse (Just 1)))
  d <- expectRight (parseHtmlTags1992 "<UL><LI>A&amp;B<LI>C</UL>")
  check "root count" (rootCount d) 1
  check "flat tree preorder" (map nodeTagOrText (elems (documentNodes d))) [Just "ul",Just "li",Just "A&B",Just "li",Just "C"]
  attrs <- expectRight (parseHtmlTags1992 "<a href name='' href=x>link</a>")
  check "valueless attribute" (attributeAt attrs 0) (Just (HtmlAttribute "href" Nothing))
  check "empty attribute" (attributeAt attrs 1) (Just (HtmlAttribute "name" (Just "")))
  malformed <- expectRight (parseHtmlTags1992 "<a href=>broken</a>")
  check "empty value after equals is valueless" (attributeAt malformed 0) (Just (HtmlAttribute "href" Nothing))
  check "negative index" (nodeAt d (-1)) Nothing
  check "surrogate offset" (parseHtmlTags1992 ['x','\xd800']) (Left (HistoricalWebError InvalidUnicode (Just 1)))
  raw <- expectRight (parseHtmlTags1992 "<!--gone--><xmp>&lt;<XMP>tail</xmp><")
  check "raw text and malformed tag" (map nodeTagOrText (elems (documentNodes raw))) [Just "xmp",Just "&lt;<XMP>tail",Just "<"]
  comment <- expectRight (parseHtmlTags1992 "a<!--ignored-->b")
  check "comment preserves adjacent text coalescing" (elems (documentNodes comment)) [HtmlNode HtmlText (-1) (-1) (-1) Nothing (Just "ab") (-1) 0]
  unterminated <- expectRight (parseHtmlTags1992 "a<!--ignored")
  check "unterminated comment preserves preceding text" (map nodeText (elems (documentNodes unterminated))) [Just "a"]
  putStrLn "historical-web checks passed"
  where
    expectRight (Right x) = pure x
    expectRight (Left e) = error ("unexpected parser error: " ++ show e)
    nodeTagOrText n = case nodeTag n of Just x -> Just x; Nothing -> nodeText n

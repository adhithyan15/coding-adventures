module HistoricalWebSpec (spec) where
import Data.Array (elems)
import qualified Data.ByteString as B
import Test.Hspec
import HistoricalWeb

spec :: Spec
spec = do
  describe "HTTP/0.9" $ do
    it "encodes and parses the exact request line" $ do
      let address = B.pack [47,120]
      encodeHttp09Request address `shouldBe` Right (B.pack [71,69,84,32,47,120,13,10])
      parseHttp09Request (B.pack [71,69,84,32,47,120,10]) `shouldBe` Right address
    it "validates address and response octets with offsets" $ do
      encodeHttp09Request (B.pack [47,32]) `shouldBe` Left (HistoricalWebError InvalidAddress (Just 1))
      decodeHttp09Response (B.pack [65,128]) `shouldBe` Left (HistoricalWebError InvalidResponse (Just 1))
    it "preserves ASCII response contents" $ decodeHttp09Response (B.pack [65,0,13,10]) `shouldBe` Right "A\0\r\n"
  describe "HTML Tags 1992" $ do
    it "builds flat ordered output and decodes only archived entities" $ do
      let Right d = parseHtmlTags1992 "<UL><LI>A&amp;B<LI>C</UL>"
      rootCount d `shouldBe` 1
      nodeAt d (firstRoot d) `shouldBe` Just (HtmlNode HtmlElement (-1) 1 (-1) (Just "ul") Nothing (-1) 0)
      map nodeTagOrText (elems (documentNodes d)) `shouldBe` [Just "ul",Just "li",Just "A&B",Just "li",Just "C"]
    it "keeps first recognized anchor values and null distinct from empty" $ do
      let Right d = parseHtmlTags1992 "<a href name='' href=x>link</a>"
      attributeAt d 0 `shouldBe` Just (HtmlAttribute "href" Nothing)
      attributeAt d 1 `shouldBe` Just (HtmlAttribute "name" (Just ""))
      attributeAt d (-1) `shouldBe` Nothing
    it "rejects surrogate code points before normalization" $
      parseHtmlTags1992 ['x','\xd800'] `shouldBe` Left (HistoricalWebError InvalidUnicode (Just 1))
    it "handles raw text, comments, and malformed tag prefixes" $ do
      let Right d = parseHtmlTags1992 "<!--gone--><xmp>&lt;<XMP>tail</xmp><"
      map nodeText (elems (documentNodes d)) `shouldBe` [Nothing,Just "&lt;<XMP>tail",Just "<"]
  where
    nodeTagOrText n = case nodeTag n of Just x -> Just x; Nothing -> nodeText n

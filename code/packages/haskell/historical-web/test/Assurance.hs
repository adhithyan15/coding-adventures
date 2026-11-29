{-# LANGUAGE OverloadedStrings #-}

-- | HWEB00 fixtures, finite boundary sets, and flat-arena invariants.
module Assurance (runAssurance, validateArena) where

import Control.Monad (forM_, unless)
import Data.Array (elems)
import qualified Data.ByteString as B
import qualified Data.ByteString.Char8 as BC
import Data.Char (chr)
import Data.List (foldl', sort)
import Data.Maybe (fromMaybe)
import qualified Data.IntMap.Strict as IM
import qualified Data.Text as T
import qualified Data.Text.Encoding as TE
import System.Directory (canonicalizePath, doesFileExist)
import System.FilePath (takeDirectory, (</>))

import HistoricalWeb
import HttpOracle (requestOracle, responseOracle)
import CodingAdventures.TestBootstrap.Pbt.Gen (bytes, int, list, mapG, tuple2)
import CodingAdventures.TestBootstrap.Pbt.Runner (checkPure)
import CodingAdventures.TestBootstrap.Pbt.Types (CiMode(..), Options(..), Verdict(..), defaultOptions, failureCounterexample)
import CodingAdventures.TestBootstrap.CorpusJson.StrictJson (Json(..), parse)
import CodingAdventures.TestBootstrap.Util (unhex)

data Tree = TextNode String | Element String [(String, Maybe String)] [Tree]
  deriving (Eq, Show)

check :: (Eq a, Show a) => String -> a -> a -> IO ()
check label actual expected = unless (actual == expected) $
  error (label ++ ": got " ++ show actual ++ ", expected " ++ show expected)

findFixture :: FilePath -> IO FilePath
findFixture relative = canonicalizePath "." >>= go (12 :: Int)
  where
    go 0 _ = ioError (userError ("fixture not found: " ++ relative))
    go n dir = do
      let candidate = dir </> "code" </> "specs" </> "fixtures" </> "historical-web-v1" </> relative
      exists <- doesFileExist candidate
      if exists then pure candidate else
        let parent = takeDirectory dir
        in if parent == dir then ioError (userError ("fixture not found: " ++ relative)) else go (n - 1) parent

fixture :: IO Json
fixture = do
  path <- findFixture "vectors.json"
  raw <- B.readFile path
  either (error . show) pure (parse raw)

field :: String -> Json -> Maybe Json
field name (JObject fields) = lookup (BC.pack name) fields
field _ _ = Nothing

asString :: Json -> String
asString (JString utf8Bytes) = T.unpack (TE.decodeUtf8 utf8Bytes)
asString other = error ("expected fixture string, got " ++ show other)

asList :: Json -> [Json]
asList (JArray values) = values
asList other = error ("expected fixture list, got " ++ show other)

required :: String -> Json -> Json
required name value = fromMaybe (error ("missing fixture field " ++ name)) (field name value)

expectedTree :: Json -> Tree
expectedTree (JString text) = TextNode (T.unpack (TE.decodeUtf8 text))
expectedTree (JObject fields) =
  let name = asString (required "tag" (JObject fields))
      attrs = case required "attributes" (JObject fields) of
        JObject entries -> [(BC.unpack key, attrValue value) | (key, value) <- entries]
        other -> error ("expected attributes object, got " ++ show other)
      children = map expectedTree (asList (required "children" (JObject fields)))
  in Element name attrs children
  where
    attrValue JNull = Nothing
    attrValue (JString utf8Bytes) = Just (T.unpack (TE.decodeUtf8 utf8Bytes))
    attrValue other = error ("invalid fixture attribute value " ++ show other)
expectedTree other = error ("invalid fixture tree node " ++ show other)

actualTree :: HtmlDocument -> [Tree]
actualTree document = walkSiblings (-1) (firstRoot document) (rootCount document)
  where
    nodes = elems (documentNodes document)
    attrs = elems (documentAttributes document)
    walkSiblings _ _ 0 = []
    walkSiblings parent index remaining
      | remaining < 0 = error "negative sibling count"
      | index < 0 || index >= length nodes = error ("sibling index out of range: " ++ show index)
      | otherwise =
          let node = nodes !! index
          in if parentIndex node /= parent
               then error ("sibling parent mismatch at node " ++ show index)
               else nodeTree node : walkSiblings parent (nextSiblingIndex node) (remaining - 1)
    nodeTree node = case nodeKind node of
      HtmlText -> TextNode (fromMaybe (error "text node lacks text") (nodeText node))
      HtmlElement ->
        let start = firstChildIndex node
            children = if start < 0 then [] else childrenFrom (indexOf node) start
            nodeAttrs = if nodeAttributeCount node == 0 then [] else
              let begin = firstAttributeIndex node
              in [(attributeName a, attributeValue a) | a <- take (nodeAttributeCount node) (drop begin attrs)]
        in Element (fromMaybe (error "element node lacks tag") (nodeTag node)) nodeAttrs children
    childrenFrom parent start =
      let count = length [n | n <- nodes, parentIndex n == parent]
      in walkSiblings parent start count
    indexOf target = fromMaybe (error "node is not in its arena") (findIndexEq target nodes)
    findIndexEq target = go 0
      where
        go _ [] = Nothing
        go i (x:xs) | x == target = Just i | otherwise = go (i + 1) xs

hexField :: String -> Json -> B.ByteString
hexField name value = unhex (BC.pack (asString (required name value)))

httpVectors :: Json -> IO ()
httpVectors root = do
  let http = required "http-0.9" root
      requests = asList (required "requests" http)
      responses = asList (required "responses" http)
      badAddresses = asList (required "invalid_addresses" http)
      badRequests = asList (required "invalid_request_hex" http)
      badResponses = asList (required "invalid_response_hex" http)
  forM_ requests $ \item -> do
    let address = BC.pack (asString (required "address" item))
        wire = hexField "wire_hex" item
        canonical = B.concat [B.pack [71,69,84,32], address, B.pack [13,10]]
    check "vector request encoder" (encodeHttp09Request address) (Right canonical)
    check "vector request parser" (parseHttp09Request wire) (Right address)
  forM_ responses $ \item -> do
    let wire = hexField "wire_hex" item
        body = asString (required "body" item)
    check "vector response decoder" (decodeHttp09Response wire) (Right body)
  forM_ badAddresses $ \item -> do
    let address = TE.encodeUtf8 (T.pack (asString item))
        offset = if B.null address then Nothing else B.findIndex (\b -> b < 0x21 || b > 0x7e) address
    check "vector invalid address" (encodeHttp09Request address)
      (Left (HistoricalWebError InvalidAddress offset))
  forM_ badRequests $ \item -> do
    let wire = unhex (BC.pack (asString item))
    check "vector invalid request" (parseHttp09Request wire) (requestOracle wire)
  forM_ badResponses $ \item -> do
    let wire = unhex (BC.pack (asString item))
    check "vector invalid response" (decodeHttp09Response wire) (responseOracle wire)
  let exchanges = asList (required "exchanges" root)
  forM_ exchanges $ \item -> do
    let address = BC.pack (asString (required "address" item))
        request = hexField "request_hex" item
        response = hexField "response_hex" item
        html = map (chr . fromIntegral) (B.unpack response)
    check "exchange request bytes" (encodeHttp09Request address) (Right request)
    check "exchange request parser" (parseHttp09Request request) (Right address)
    case parseHtmlTags1992 html of
      Left err -> error ("exchange HTML failed: " ++ show err)
      Right document -> check "exchange HTML tree" (actualTree document)
        (map expectedTree (asList (required "tree" item)))

htmlVectors :: Json -> IO ()
htmlVectors root = do
  let cases = asList (required "html-tags-1992" root)
  check "HTML vector count" (length cases) 13
  forM_ cases $ \item -> do
    let source = asString (required "source" item)
        expected = map expectedTree (asList (required "tree" item))
    case parseHtmlTags1992 source of
      Left err -> error ("HTML fixture " ++ asString (required "id" item) ++ " failed: " ++ show err)
      Right document -> check ("HTML vector " ++ asString (required "id" item)) (actualTree document) expected

shortAddresses :: [B.ByteString]
shortAddresses = B.empty : [B.singleton a | a <- [0..255]] ++
  [B.pack [a,b] | a <- [0..255], b <- [0..255]]

shortResponses :: [B.ByteString]
shortResponses = shortAddresses

runAssurance :: IO ()
runAssurance = do
  vectors <- fixture
  httpVectors vectors
  htmlVectors vectors
  forM_ shortAddresses $ \address -> forM_ [B.pack [10], B.pack [13,10]] $ \ending -> do
    let wire = B.concat [B.pack [71,69,84,32], address, ending]
    check "all framed short-address request oracle" (parseHttp09Request wire) (requestOracle wire)
  forM_ shortResponses $ \body ->
    check "all short response bodies oracle" (decodeHttp09Response body) (responseOracle body)
  check "all short-address LF and CRLF request wires" (length shortAddresses * 2) 131586
  check "all raw short response bodies" (length shortResponses) 65793
  forM_ [ B.empty, B.singleton 71, B.pack [71,69,84], B.pack [71,69,84,32,47]
        , B.pack [71,69,84,32,10], B.pack [71,69,84,32,47,32,10]
        , B.pack [71,69,84,32,47,10,88,10] ] $ \wire ->
    check "typed request framing offset oracle" (parseHttp09Request wire) (requestOracle wire)
  forM_ [0..255] $ \octet -> do
    let input = B.singleton octet
        wire = B.pack [71,69,84,32,octet,13,10]
        requestExpected = if octet >= 0x21 && octet <= 0x7e
          then Right (B.pack [71,69,84,32,octet,13,10])
          else Left (HistoricalWebError InvalidAddress (Just 0))
        responseExpected = if octet <= 0x7f then Right [chr (fromIntegral octet)]
          else Left (HistoricalWebError InvalidResponse (Just 0))
    check "all address octets" (encodeHttp09Request input) requestExpected
    check "all response octets" (decodeHttp09Response input) responseExpected
    if octet >= 0x21 && octet <= 0x7e
      then check "all request octets parse" (parseHttp09Request wire) (Right input)
      else pure ()
  seededProperties
  forM_ [0xd800..0xdfff] $ \codepoint ->
    check "surrogate invalid offset" (parseHtmlTags1992 [chr codepoint])
      (Left (HistoricalWebError InvalidUnicode (Just 0)))
  let allScalars = [chr cp | cp <- [0..0x10ffff], cp < 0xd800 || cp > 0xdfff]
  case parseHtmlTags1992 allScalars of
    Left err -> error ("valid Unicode scalar sweep rejected: " ++ show err)
    Right document -> do
      check "all scalars become one text root" (rootCount document) 1
      check "all scalar chars remain exact" (elems (documentNodes document))
        [HtmlNode HtmlText (-1) (-1) (-1) Nothing (Just allScalars) (-1) 0]
  case parseHtmlTags1992 "\r\x000e" of
    Left err -> error ("isolated CR and U+000E rejected: " ++ show err)
    Right document -> check "isolated CR is preserved" (nodeText =<< nodeAt document 0) (Just "\r\x000e")
  case parseHtmlTags1992 "<=" of
    Left err -> error ("malformed less-than text rejected: " ++ show err)
    Right document -> check "malformed less-than text is preserved" (nodeText =<< nodeAt document 0) (Just "<=")
  forM_ ["<!--no end", "<", "<a x='>' href=z>v</a>"] $ \source ->
    case parseHtmlTags1992 source of Left err -> error ("malformed recovery returned error: " ++ show err); Right _ -> pure ()
  case parseHtmlTags1992 "<a href=/kept ?bad=stops name=lost>link</a>" of
    Left err -> error ("malformed anchor attribute sequence failed: " ++ show err)
    Right document -> do
      check "malformed attr keeps parsed href" (attributeAt document 0) (Just (HtmlAttribute "href" (Just "/kept")))
      check "malformed attr stops later names" (nodeAttributeCount <$> nodeAt document 0) (Just 1)
  case parseHtmlTags1992 "<a href=>link</a>" of
    Left err -> error ("valueless anchor attribute failed: " ++ show err)
    Right document -> do
      check "empty first href remains valueless" (attributeAt document 0) (Just (HtmlAttribute "href" Nothing))
  case parseHtmlTags1992 "<a name=empty>link</a>" of
    Left err -> error ("nonempty anchor name failed: " ++ show err)
    Right document -> check "empty anchor name retained" (attributeAt document 0) (Just (HtmlAttribute "name" (Just "empty")))
  let longValue = replicate 20000 'v'
  case parseHtmlTags1992 ("<a href='" ++ longValue ++ "'>x</a>") of
    Left err -> error ("long anchor attribute failed: " ++ show err)
    Right document -> check "long anchor attribute remains intact"
      (attributeAt document 0) (Just (HtmlAttribute "href" (Just longValue)))
  deep <- parseTotal "deep nesting" (concat (replicate 12000 "<a>") ++ "x" ++ concat (replicate 12000 "</a>"))
  flat <- parseTotal "wide list" ("<ul>" ++ concat (replicate 12000 "<li>x") ++ "</ul>")
  wideRoots <- parseTotal "wide roots" (concat (replicate 12000 "<li>x"))
  validateArena "deep arena" deep
  validateArena "flat arena" flat
  validateArena "wide root arena" wideRoots
  check "deep arena node count" (length (elems (documentNodes deep))) 12001
  check "flat arena root count" (rootCount flat) 1
  check "wide root count" (rootCount wideRoots) 12000
  putStrLn "historical-web exhaustive assurance passed: 131,586 framed requests, 65,793 short responses, 256 octets, 1,112,064 valid scalars, 2,048 surrogates"

seededProperties :: IO ()
seededProperties = do
  let options = defaultOptions {optNumTests = 900, optCi = CiOff}
      wireGenerator = bytes 0 32
      framedGenerator = mapG
        (\(payload, ending) -> B.concat
          [B.pack [71,69,84,32], payload, if ending == 0 then B.pack [10] else B.pack [13,10]])
        (tuple2 (bytes 0 32) (int 0 1))
      addressGenerator = mapG
        (B.pack . map (\n -> fromInteger (n + 33)))
        (list (int 0 93) 1 32)
      requestProp wire = parseHttp09Request wire == requestOracle wire
      responseProp body = decodeHttp09Response body == responseOracle body
      addressProp address = case encodeHttp09Request address of
        Left _ -> False
        Right request -> parseHttp09Request request == Right address
  arbitraryRequests <- checkPure 0x4857454250524f50 wireGenerator options requestProp
  framedRequests <- checkPure 0x485745424652414d framedGenerator options requestProp
  responses <- checkPure 0x4857454252455350 wireGenerator options responseProp
  addresses <- checkPure 0x4857454241444452 addressGenerator options addressProp
  forM_ [ ("arbitrary request wires", arbitraryRequests)
        , ("framed request wires", framedRequests)
        , ("response bodies", responses)
        , ("accepted addresses", addresses) ] $ \(label, verdict) -> do
    check (label ++ " property passed") (vPassed verdict) True
    check (label ++ " case count") (vCasesRun verdict) 900
  let negativeOptions = options {optNumTests = 1, optMaxShrinkSteps = 10}
  negative <- checkPure 0x485745424e454741 wireGenerator negativeOptions (const False)
  check "deliberate false property is rejected" (vPassed negative) False
  check "deliberate false property failure id" (vFailureId negative) (Just failureCounterexample)
  check "deliberate false property runs one case" (vCasesRun negative) 1
  putStrLn "historical-web property checks passed: 900 arbitrary requests, 900 framed requests, 900 responses, 900 accepted addresses"

parseTotal :: String -> String -> IO HtmlDocument
parseTotal label source = case parseHtmlTags1992 source of
  Left err -> error (label ++ " returned an error: " ++ show err)
  Right document -> pure document

validateArena :: String -> HtmlDocument -> IO ()
validateArena label document = do
  let ns = elems (documentNodes document)
      as = elems (documentAttributes document)
      n = length ns
      a = length as
      validLink i = i == -1 || (i >= 0 && i < n)
      indexedNodes = IM.fromList (zip ([0..] :: [Int]) ns)
      groupedRev = foldl' (\groups (i,node) -> IM.insertWith (++) (parentIndex node) [i] groups)
        IM.empty (zip ([0..] :: [Int]) ns)
      childrenByParent = IM.map reverse groupedRev
      roots = IM.findWithDefault [] (-1) childrenByParent
  check (label ++ " node lookup below range") (nodeAt document (-1)) Nothing
  check (label ++ " node lookup past range") (nodeAt document n) Nothing
  check (label ++ " attribute lookup below range") (attributeAt document (-1)) Nothing
  check (label ++ " attribute lookup past range") (attributeAt document a) Nothing
  forM_ (zip ([0..] :: [Int]) ns) $ \(i,node) -> do
    check (label ++ " indexed node lookup") (nodeAt document i) (Just node)
    unless (all validLink [parentIndex node, firstChildIndex node, nextSiblingIndex node]) $
      error (label ++ " invalid link in node " ++ show i)
    case parentIndex node of
      -1 -> pure ()
      parent -> do
        unless (parent < i) (error (label ++ " parent is not earlier in preorder at index " ++ show i))
        case IM.lookup parent indexedNodes of
          Just p | nodeKind p == HtmlElement -> pure ()
          _ -> error (label ++ " node has no element parent at index " ++ show i)
    case nodeKind node of
      HtmlText -> do
        check (label ++ " text node has text") (nodeText node /= Nothing) True
        check (label ++ " text node has no tag") (nodeTag node) Nothing
        check (label ++ " text node has no children") (firstChildIndex node) (-1)
        check (label ++ " text node has no attributes") (nodeAttributeCount node, firstAttributeIndex node) (0, -1)
      HtmlElement -> do
        check (label ++ " element node has tag") (nodeTag node /= Nothing) True
        check (label ++ " element node has no direct text") (nodeText node) Nothing
    unless (nodeAttributeCount node >= 0 && (nodeAttributeCount node == 0
      && firstAttributeIndex node == -1 || nodeAttributeCount node > 0
      && firstAttributeIndex node >= 0
      && firstAttributeIndex node + nodeAttributeCount node <= a)) $
      error (label ++ " invalid attribute range at node " ++ show i)
  check (label ++ " root count") (length roots) (rootCount document)
  check (label ++ " first root") (firstRoot document) (case roots of [] -> -1; x:_ -> x)
  forM_ (IM.toList childrenByParent) $ \(parent, childIds) -> do
    forM_ (zip childIds (drop 1 childIds ++ [-1])) $ \(i, expectedNext) -> do
      node <- maybe (error (label ++ " missing node " ++ show i)) pure (IM.lookup i indexedNodes)
      check (label ++ " parent identity") (parentIndex node) parent
      check (label ++ " exact ordered sibling link") (nextSiblingIndex node) expectedNext
    if parent == -1 then pure () else do
      owner <- maybe (error (label ++ " missing parent " ++ show parent)) pure (IM.lookup parent indexedNodes)
      check (label ++ " parent must be an element") (nodeKind owner) HtmlElement
      check (label ++ " exact first child") (firstChildIndex owner) (case childIds of [] -> -1; x:_ -> x)
  let attributeIndices = concat
        [ [firstAttributeIndex node .. firstAttributeIndex node + nodeAttributeCount node - 1]
        | node <- ns, nodeAttributeCount node > 0 ]
  check (label ++ " attribute ranges partition arena") (sort attributeIndices) [0..a-1]
  forM_ (zip ([0..] :: [Int]) as) $ \(i,attribute) ->
    check (label ++ " indexed attribute lookup") (attributeAt document i) (Just attribute)

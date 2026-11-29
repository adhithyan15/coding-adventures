{-# LANGUAGE BangPatterns #-}

-- | Pure implementations of the two HWEB00 profiles.  Parsing keeps its
-- output in a flat indexed arena so input nesting never dictates recursion.
module HistoricalWeb
  ( HistoricalWebErrorKind(..), HistoricalWebError(..)
  , HtmlNodeKind(..), HtmlNode(..), HtmlAttribute(..), HtmlDocument(..)
  , encodeHttp09Request, parseHttp09Request, decodeHttp09Response
  , parseHtmlTags1992, nodeAt, attributeAt
  ) where

import qualified Data.ByteString as B
import Data.ByteString (ByteString)
import Data.Char (ord, chr)
import qualified Data.IntMap.Strict as IM
import qualified Data.Map.Strict as M
import qualified Data.Sequence as S
import Data.Sequence (Seq, (|>), (><))
import Data.Array (Array, (!), bounds, elems, listArray)
import Data.List (foldl')

data HistoricalWebErrorKind = InvalidAddress | InvalidRequest | InvalidResponse | InvalidUnicode
  deriving (Eq, Show)
data HistoricalWebError = HistoricalWebError { errorKind :: !HistoricalWebErrorKind, errorOffset :: !(Maybe Int) }
  deriving (Eq, Show)
data HtmlNodeKind = HtmlText | HtmlElement deriving (Eq, Show)
data HtmlNode = HtmlNode
  { nodeKind :: !HtmlNodeKind, parentIndex :: !Int, firstChildIndex :: !Int
  , nextSiblingIndex :: !Int, nodeTag :: !(Maybe String), nodeText :: !(Maybe String)
  , firstAttributeIndex :: !Int, nodeAttributeCount :: !Int
  } deriving (Eq, Show)
data HtmlAttribute = HtmlAttribute { attributeName :: !String, attributeValue :: !(Maybe String) }
  deriving (Eq, Show)
data HtmlDocument = HtmlDocument
  { documentNodes :: !(Array Int HtmlNode), documentAttributes :: !(Array Int HtmlAttribute)
  , rootCount :: !Int, firstRoot :: !Int
  } deriving (Eq, Show)

nodeAt :: HtmlDocument -> Int -> Maybe HtmlNode
nodeAt d i | inBounds (documentNodes d) i = Just (documentNodes d ! i)
           | otherwise = Nothing
attributeAt :: HtmlDocument -> Int -> Maybe HtmlAttribute
attributeAt d i | inBounds (documentAttributes d) i = Just (documentAttributes d ! i)
                | otherwise = Nothing
inBounds :: Array Int a -> Int -> Bool
inBounds a i = let (lo,hi)=bounds a in i>=lo && i<=hi

err :: HistoricalWebErrorKind -> Maybe Int -> Either HistoricalWebError a
err k o = Left (HistoricalWebError k o)
encodeHttp09Request :: ByteString -> Either HistoricalWebError ByteString
encodeHttp09Request addr
  | B.null addr = err InvalidAddress Nothing
  | otherwise = case B.findIndex (\b -> b < 0x21 || b > 0x7e) addr of
      Just i -> err InvalidAddress (Just i)
      Nothing -> let !wire = B.concat [B.pack [71,69,84,32], addr, B.pack [13,10]] in Right wire
parseHttp09Request :: ByteString -> Either HistoricalWebError ByteString
parseHttp09Request wire
  | prefixBad = err InvalidRequest (Just prefixOffset)
  | B.length wire < 4 = err InvalidRequest (Just (B.length wire))
  | B.null wire || B.last wire /= 10 = err InvalidRequest (Just (B.length wire))
  | addressLen <= 0 = err InvalidRequest (Just 4)
  | otherwise = case B.findIndex (\b -> b < 0x21 || b > 0x7e) address of
      Just i -> err InvalidRequest (Just (i + 4))
      Nothing -> let !result = B.copy address in Right result
  where
    prefix = B.pack [71,69,84,32]
    mismatch = [i | i <- [0 .. min 3 (B.length wire - 1)], B.index wire i /= B.index prefix i]
    prefixBad = not (null mismatch)
    prefixOffset = case mismatch of (i:_) -> i; [] -> 0
    ending = if B.length wire >= 2 && B.index wire (B.length wire - 2) == 13 then 2 else 1
    addressLen = B.length wire - 4 - ending
    address = B.take (max 0 addressLen) (B.drop 4 wire)
decodeHttp09Response :: ByteString -> Either HistoricalWebError String
decodeHttp09Response body = case B.findIndex (> 0x7f) body of
  Just i -> err InvalidResponse (Just i)
  Nothing -> let !text = forceString (map (chr . fromIntegral) (B.unpack body)) in Right text

-- Internally a boxed array gives constant-time character access. Validation is done
-- over the original Haskell Char sequence before the CRLF normalization pass.
parseHtmlTags1992 :: String -> Either HistoricalWebError HtmlDocument
parseHtmlTags1992 input = case findBad 0 input of
  Just i -> err InvalidUnicode (Just i)
  Nothing ->
    let normalized = normalize input
        !document = parseArray (listArray (0, length normalized-1) normalized)
    in Right document
  where
    findBad !_ [] = Nothing
    findBad !i (c:cs) | let n = ord c, n >= 0xd800 && n <= 0xdfff = Just i
                      | otherwise = findBad (i+1) cs
    normalize ('\r':'\n':xs) = '\n' : normalize xs
    normalize (x:xs) = x : normalize xs
    normalize [] = []

data BuildNode = BuildNode !HtmlNode

-- Parser state uses append-only sequences; parent sibling links are patched by
-- index. Scope indexes avoid a stack-wide search for each closing/implied tag.
data P = P
  { src :: !(Array Int Char), pos :: !Int, nodes :: !(Seq BuildNode), attrs :: !(Seq HtmlAttribute)
  , stack :: !(Seq (String,Int)), positions :: !(M.Map String [Int]), lastChild :: !(IM.IntMap Int)
  , pending :: ![String], pendingParent :: !Int, roots :: !Int, firstR :: !Int, lastR :: !Int
  }
arrayLen :: Array Int a -> Int
arrayLen a = let (lo,hi)=bounds a in if hi<lo then 0 else hi-lo+1
initial :: Array Int Char -> P
initial s = P s 0 S.empty S.empty S.empty M.empty IM.empty [] (-2) 0 (-1) (-1)
parseArray :: Array Int Char -> HtmlDocument
parseArray s = finish (scan (initial s))
finish :: P -> HtmlDocument
finish p =
  let q = flush p
      rawNodes = listArray (0, S.length (nodes q)-1) [n | BuildNode n <- toListSeq (nodes q)]
      rawAttrs = listArray (0, S.length (attrs q)-1) (toListSeq (attrs q))
      !ns = forceArray forceNode rawNodes
      !as = forceArray forceAttribute rawAttrs
  in HtmlDocument ns as (roots q) (firstR q)

forceArray :: (a -> ()) -> Array Int a -> Array Int a
forceArray forceOne values = foldl' (\() value -> forceOne value) () (elems values) `seq` values

forceOptionalString :: Maybe String -> ()
forceOptionalString Nothing = ()
forceOptionalString (Just value) = forceString value `seq` ()

forceNode :: HtmlNode -> ()
forceNode (HtmlNode kind parentValue firstChild nextSibling tag txt firstAttribute count) =
  kind `seq` parentValue `seq` firstChild `seq` nextSibling `seq`
  forceOptionalString tag `seq` forceOptionalString txt `seq`
  firstAttribute `seq` count `seq` ()

forceAttribute :: HtmlAttribute -> ()
forceAttribute (HtmlAttribute name value) = forceString name `seq` forceOptionalString value
toListSeq :: Seq a -> [a]
toListSeq = foldr (:) []
ch :: P -> Int -> Char
ch p i = src p ! i
has :: P -> Int -> String -> Bool
has p i pat = i >= 0 && i + length pat <= arrayLen (src p) && and (zipWith (==) pat [ch p j | j <- [i..i+length pat-1]])
sub :: P -> Int -> Int -> String
sub p a b = [src p ! i | i <- [a .. min (arrayLen (src p)-1) (b-1)]]
parent :: P -> Int
parent p = case S.viewr (stack p) of S.EmptyR -> -1; _ S.:> (_,i) -> i
scan :: P -> P
scan p | pos p >= arrayLen (src p) = flush p
       | otherwise =
  let i = pos p; nextLt = findChar (src p) '<' i
      stop = maybe (arrayLen (src p)) id nextLt
      p1 = addText (decode (sub p i stop)) (p {pos=stop})
  in if stop >= arrayLen (src p) then flush p1
     else if has p1 stop "<!--" then case findString (src p1) "-->" (stop+4) of
       Nothing -> flush (p1 {pos=arrayLen (src p1)})
       Just e -> scan (p1 {pos=e+3})
     else case parseTag p1 stop of
       Nothing -> scan (addText "<" (p1 {pos=stop+1}))
       Just (closing,name,raw,end) ->
         let p2 = p1 {pos=end}
         in if not (known name) || (closing && name `elem` ["p","isindex"])
            then scan p2
            else let target = if closing then latest p2 [name] [] else if name=="li" then latest p2 ["li"] ["ul","menu","dir"] else if name=="dt" || name=="dd" then latest p2 ["dt","dd"] ["dl"] else if heading name then latest p2 headings [] else Nothing
                     p3 = if closing && target==Nothing then p2 else flush p2
                     p4 = maybe p3 (closeAt p3) target
                 in if closing then scan p4 else
                    let (p5,_) = addNode HtmlElement (Just name) Nothing (if name=="a" then parseAttrs raw else []) p4
                    in if name=="plaintext" then flush (addText (sub p5 end (arrayLen (src p5))) (p5 {pos=arrayLen (src p5)}))
                       else if name=="xmp" || name=="listing" then rawScan p5 name end
                       else scan p5

findChar :: Array Int Char -> Char -> Int -> Maybe Int
findChar v c i = go i where go !j | j >= arrayLen v = Nothing | v ! j == c = Just j | otherwise = go (j+1)
findString :: Array Int Char -> String -> Int -> Maybe Int
findString v pat = go where go !i | i+length pat > arrayLen v = Nothing | and (zipWith (==) pat [v ! j | j <- [i..i+length pat-1]]) = Just i | otherwise = go (i+1)
known :: String -> Bool
known n = n `elem` ["title","address","a","h1","h2","h3","h4","h5","h6","ul","menu","dir","li","dl","dt","dd","p","isindex","xmp","listing","plaintext"]
headings :: [String]
headings = ["h1","h2","h3","h4","h5","h6"]
heading :: String -> Bool
heading n = n `elem` headings
latest :: P -> [String] -> [String] -> Maybe Int
latest p names boundaries =
  let match = top names
      boundary = top boundaries
  in case match of
       Nothing -> Nothing
       Just x -> if maybe True (x >) boundary then Just x else Nothing
  where
    top tags = maximumMaybe [head is | tag <- tags, Just is <- [M.lookup tag (positions p)], not (null is)]

maximumMaybe :: [Int] -> Maybe Int
maximumMaybe []=Nothing
maximumMaybe xs=Just (maximum xs)
addText :: String -> P -> P
addText [] p=p
addText t p =
  let !strictText = forceString t
      par = parent p
  in if pending p == [] || pendingParent p == par
       then p{pending=strictText:pending p,pendingParent=par}
       else addText strictText (flush p)
flush :: P -> P
flush p | null (pending p)=p
        | otherwise =
            let !text = forceString (concat (reverse (pending p)))
                q = p{pending=[],pendingParent=(-2)}
            in fst (addNode HtmlText Nothing (Just text) [] q)
closeAt :: P -> Int -> P
closeAt p i = go p where
 go q | S.length (stack q) <= i = q
      | otherwise = case S.viewr (stack q) of
          S.EmptyR -> q
          rest S.:> (tag,_) -> closeAt (q{stack=rest,positions=M.update pop tag (positions q)}) i
 pop []=Nothing
 pop [_]=Nothing
 pop (_:xs)=Just xs
addNode :: HtmlNodeKind -> Maybe String -> Maybe String -> [HtmlAttribute] -> P -> (P,Int)
addNode kind tag txt as p =
 let i=S.length (nodes p); par=parent p; ai=if null as then -1 else S.length (attrs p)
     n=HtmlNode kind par (-1) (-1) tag txt ai (length as)
     q= p{nodes=nodes p |> BuildNode n,attrs=attrs p >< S.fromList as}
     q1=if par<0 then
          if roots q==0 then q{roots=1,firstR=i,lastR=i}
          else q{nodes=patch (lastR q) (\x->x{nextSiblingIndex=i}) (nodes q),roots=roots q+1,lastR=i}
        else case IM.lookup par (lastChild q) of
          Nothing -> q{nodes=patch par (\x->x{firstChildIndex=i}) (nodes q),lastChild=IM.insert par i (lastChild q)}
          Just prev -> q{nodes=patch prev (\x->x{nextSiblingIndex=i}) (nodes q),lastChild=IM.insert par i (lastChild q)}
     q2=if kind==HtmlElement && tag `notElem` [Just "p",Just "isindex"] then
           let t=maybe "" id tag; depth=S.length (stack q1)
           in q1{stack=stack q1 |> (t,i),positions=M.insertWith (++) t [depth] (positions q1)}
         else q1
 in (q2,i)
patch :: Int -> (HtmlNode -> HtmlNode) -> Seq BuildNode -> Seq BuildNode
patch i f xs = S.adjust (\(BuildNode n)->BuildNode (f n)) i xs

rawScan :: P -> String -> Int -> P
rawScan p name start = case rawEnd (src p) name start of
  Nothing -> flush (addText (sub p start (arrayLen (src p))) (p{pos=arrayLen (src p)}))
  Just (a,b) -> let q=flush (addText (sub p start a) (p{pos=b}))
                    target=max 0 (S.length (stack q)-1)
                in scan (closeAt q target)
rawEnd :: Array Int Char -> String -> Int -> Maybe (Int,Int)
rawEnd v name = go where
  n=length name
  go !i | i+n+3 > arrayLen v = Nothing
        | v ! i == '<' && v ! (i+1) == '/' && and [lowerAscii (v ! (i+2+j)) == c | (j,c)<-zip [0..] name] && v ! (i+2+n)== '>' = Just (i,i+n+3)
        | otherwise = go (i+1)
lowerAscii :: Char -> Char
lowerAscii c | c >= 'A' && c <= 'Z' = chr (ord c + 32)
             | otherwise = c
asciiLetter :: Char -> Bool
asciiLetter c = (c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z')
nameChar :: Char -> Bool
nameChar c = asciiLetter c || (c >= '0' && c <= '9') || c == '-'
space :: Char -> Bool
space c = c `elem` [' ','\t','\n','\r','\f']
parseTag :: P -> Int -> Maybe (Bool,String,String,Int)
parseTag p start = do
  let n=arrayLen (src p); closing=has p start "</"; ns=start+(if closing then 2 else 1)
  if ns>=n || not (asciiLetter (ch p ns)) then Nothing else do
    let ne=advance nameChar p (ns+1)
        nm=forceString (map lowerAscii (sub p ns ne))
    if ne<n && ch p ne=='>' then Just (closing,nm,"",ne+1)
    else if ne>=n || not (space (ch p ne)) then Nothing
    else do
      e <- tagClose p (ne+1) Nothing
      Just (closing,nm,sub p ne e,e+1)
advance :: (Char -> Bool) -> P -> Int -> Int
advance predicate p = go where go !i | i<arrayLen (src p) && predicate (ch p i)=go (i+1) | otherwise=i
tagClose :: P -> Int -> Maybe Char -> Maybe Int
tagClose p = go where
  go !i quote | i>=arrayLen (src p)=Nothing
              | otherwise=let c=ch p i in case quote of
                  Just q | c=='<' -> Nothing
                         | c==q -> go (i+1) Nothing
                         | otherwise -> go (i+1) quote
                  Nothing | c=='>' -> Just i
                          | c=='<' -> Nothing
                          | c=='\'' || c=='"' -> go (i+1) (Just c)
                          | otherwise -> go (i+1) Nothing

parseAttrs :: String -> [HtmlAttribute]
parseAttrs raw = attrsGo 0 [] []
  where
    chars = listArray (0, length raw-1) raw
    n = arrayLen chars
    at i = chars ! i
    skip i | i<n && space (at i) = skip (i+1)
           | otherwise = i
    scanName i | i<n && nameChar (at i) = scanName (i+1)
               | otherwise = i
    goValue fallback i
      | i>=n = (Nothing,fallback)
      | at i=='\'' || at i=='"' = let quote=at i; start=i+1; end=seekQuote quote start
        in if end>=n then (Nothing,fallback) else let !value = decode (slice start end) in (Just value,end+1)
      | otherwise = let end=scanValue i
        in if end==i then (Nothing,fallback) else let !value = decode (slice i end) in (Just value,end)
    seekQuote quote i | i>=n || at i=='<' = n
                      | at i==quote = i
                      | otherwise = seekQuote quote (i+1)
    scanValue i | i<n && not (space (at i) || at i `elem` ['\'','"','=','<','>']) = scanValue (i+1)
                | otherwise = i
    slice a b = [at i | i<-[a..b-1]]
    attrsGo i seen acc =
      let j=skip i
      in if j==i || j>=n || not (asciiLetter (at j)) then reverse acc else
         let k=scanName (j+1); !name=forceString (map lowerAscii (slice j k)); probe=skip k
         in if probe<n && at probe=='=' then
              let (value,end)=goValue k (skip (probe+1))
              in emit name value end seen acc
            else emit name Nothing k seen acc
    emit name value end seen acc
      | name `notElem` ["name","href","type"] = attrsGo end seen acc
      | name `elem` seen = attrsGo end seen acc
      | otherwise = attrsGo end (name:seen) (HtmlAttribute name value:acc)

decode :: String -> String
decode = forceString . decodeWalk
decodeWalk :: String -> String
decodeWalk []=[]
decodeWalk ('&':'l':'t':';':xs)='<' : decodeWalk xs
decodeWalk ('&':'g':'t':';':xs)='>' : decodeWalk xs
decodeWalk ('&':'a':'m':'p':';':xs)='&' : decodeWalk xs
decodeWalk (x:xs)=x:decodeWalk xs
forceString :: String -> String
forceString value = foldl' (\() c -> c `seq` ()) () value `seq` value

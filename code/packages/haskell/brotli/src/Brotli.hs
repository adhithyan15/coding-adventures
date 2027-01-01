module Brotli
  ( BrotliError (..)
  , compress
  , decompress
  , decompressBounded
  ) where

import Control.Monad (foldM)
import Control.Monad.ST (ST, runST)
import Data.Array.IArray ((!), bounds)
import Data.Array.ST (STUArray, freeze, newArray, readArray, writeArray)
import Data.Array.Unboxed (UArray)
import Data.Bits (shiftL, shiftR, testBit, (.&.), (.|.))
import Data.ByteString (ByteString)
import qualified Data.ByteString as BS
import Data.IntMap.Strict (IntMap)
import qualified Data.IntMap.Strict as IntMap
import qualified Data.List as L
import Data.Map.Strict (Map)
import qualified Data.Map.Strict as Map
import Data.Maybe (fromMaybe, listToMaybe)
import qualified Data.Set as Set
import Data.Word (Word8)

import Brotli.Constants
  ( DistEntry (..)
  , IccEntry (..)
  , bitsPerByte
  , ctxDigitHigh
  , ctxDigitLow
  , ctxLowerHigh
  , ctxLowerLow
  , ctxUpperHigh
  , ctxUpperLow
  , defaultMaxDecompressedBytes
  , distTable
  , emptyFrameBytes
  , headerBytes
  , iccEntryBytes
  , iccSentinel
  , iccTable
  , litEntryBytes
  , maxCodeLength
  , maxCompressInputBytes
  , maxDistCount
  , maxDistSymbol
  , maxIccCount
  , maxIccSymbol
  , maxInsertPerIcc
  , maxLitSymbol
  , maxMatch
  , maxTableEntriesByte
  , maxWindow
  , minIccCount
  , minMatch
  , numContexts
  )
import Brotli.Errors (BrotliError (..))

-- ---------------------------------------------------------------------------
-- Public API
-- ---------------------------------------------------------------------------

-- | Compress raw bytes into the bounded CMP06 Brotli wire format.
compress :: ByteString -> Either BrotliError ByteString
compress input
  | BS.length input > maxCompressInputBytes = Left InputTooLargeError
  | BS.null input = Right (BS.pack emptyFrameBytes)
  | otherwise = do
      let (cmds, flushLits) = buildCommands input
          (litFreqs, iccFreq, distFreq) = tallyFrequencies cmds flushLits
          litTables = map buildCanonicalTable litFreqs
          iccTableCodes = buildCanonicalTable iccFreq
          distTableCodes =
            if Map.null distFreq
              then Map.empty
              else buildCanonicalTable distFreq
          iccPairs = sortedLengths iccTableCodes
          distPairs = sortedLengths distTableCodes
          litPairs = map sortedLengths litTables
      mapM_ ensureCountFits (iccPairs : distPairs : litPairs)
      let bitBytes = packBitsLsb (encodeCommands cmds flushLits litTables iccTableCodes distTableCodes)
          hdr = encodeHeader (BS.length input) (length iccPairs) (length distPairs) (map length litPairs)
          iccBytes = concatMap encodeEntry1B iccPairs
          distBytes = concatMap encodeEntry1B distPairs
          litBytes = concatMap (concatMap encodeEntry2B) litPairs
      Right (BS.pack (hdr ++ iccBytes ++ distBytes ++ litBytes ++ bitBytes))

-- | Decompress CMP06 wire bytes using the default output limit (16 MiB).
decompress :: ByteString -> Either BrotliError ByteString
decompress = decompressBounded defaultMaxDecompressedBytes

-- | Decompress CMP06 wire bytes enforcing @maxBytes@ before allocating output.
decompressBounded :: Int -> ByteString -> Either BrotliError ByteString
decompressBounded maxBytes input
  | BS.length input < headerBytes = Left TruncatedInputError
  | otherwise = do
      let origLenI = readWord32BE input 0
          iccCount = fromIntegral (BS.index input 4)
          distCount = fromIntegral (BS.index input 5)
          ctxCounts =
            [ fromIntegral (BS.index input 6)
            , fromIntegral (BS.index input 7)
            , fromIntegral (BS.index input 8)
            , fromIntegral (BS.index input 9)
            ]
      if maxBytes < 0 || origLenI > fromIntegral maxBytes
        then Left OutputLimitExceededError
        else do
          let origLen = fromIntegral origLenI
          validateCountRange minIccCount maxIccCount iccCount
          validateCountRange 0 maxDistCount distCount
          (iccEntries, off1) <- parseTable1B input headerBytes iccCount maxIccSymbol
          (distEntries, off2) <- parseTable1B input off1 distCount maxDistSymbol
          (litEntriesList, off3) <- parseLitTables input off2 ctxCounts
          let iccTrie = buildDecodeTrie iccEntries
              distTrie = buildDecodeTrie distEntries
              litTries = map buildDecodeTrie litEntriesList
              bitData = BS.drop off3 input
          decodePayload origLen bitData iccTrie distTrie litTries

-- ---------------------------------------------------------------------------
-- Context & Table Helpers
-- ---------------------------------------------------------------------------

literalContext :: Maybe Word8 -> Int
literalContext Nothing = 0
literalContext (Just b)
  | b >= ctxLowerLow && b <= ctxLowerHigh = 3
  | b >= ctxUpperLow && b <= ctxUpperHigh = 2
  | b >= ctxDigitLow && b <= ctxDigitHigh = 1
  | otherwise = 0

findIccCode :: Int -> Int -> Int
findIccCode insertLen copyLen =
  fromMaybe 0 (L.find matches [0 .. maxIccSymbol - 1])
  where
    matches code =
      let IccEntry ib ie cb ce = iccTable ! code
          inOk = insertLen >= ib && insertLen <= ib + (1 `shiftL` ie) - 1
          coOk = copyLen >= cb && copyLen <= cb + (1 `shiftL` ce) - 1
       in inOk && coOk

findBestIccCopy :: Int -> Int -> Int
findBestIccCopy insertLen copyLen =
  let (exact, best) = L.foldl' step (Nothing, 0) [0 .. maxIccSymbol - 1]
   in case exact of
        Just c -> c
        Nothing -> max best minMatch
  where
    step acc@(Just _, _) _ = acc
    step (Nothing, curBest) code =
      let IccEntry ib ie cb ce = iccTable ! code
          inOk = insertLen >= ib && insertLen <= ib + (1 `shiftL` ie) - 1
          copyMax = cb + (1 `shiftL` ce) - 1
       in if not inOk
            then (Nothing, curBest)
            else
              if copyLen >= cb && copyLen <= copyMax
                then (Just copyLen, curBest)
                else
                  if copyMax <= copyLen && copyMax > curBest
                    then (Nothing, copyMax)
                    else (Nothing, curBest)

distCode :: Int -> Int
distCode dist =
  fromMaybe maxDistSymbol (L.find (\c -> let DistEntry b e = distTable ! c in dist <= b + (1 `shiftL` e) - 1) [0 .. maxDistSymbol])

-- ---------------------------------------------------------------------------
-- Deterministic Huffman Builder (Data.Set min-queue)
-- ---------------------------------------------------------------------------

data HNode
  = HLeaf !Int !Int
  | HInternal !Int !HNode !HNode !Int

data QItem = QItem !(Int, Int, Int, Int) !HNode

instance Eq QItem where
  QItem k1 _ == QItem k2 _ = k1 == k2

instance Ord QItem where
  compare (QItem k1 _) (QItem k2 _) = compare k1 k2

hPriority :: HNode -> (Int, Int, Int, Int)
hPriority (HLeaf sym freq) = (freq, 0, sym, -1)
hPriority (HInternal wt _ _ ord) = (wt, 1, -1, ord)

hWeight :: HNode -> Int
hWeight (HLeaf _ freq) = freq
hWeight (HInternal wt _ _ _) = wt

buildCanonicalTable :: Map Int Int -> Map Int [Bool]
buildCanonicalTable freqs
  | Map.null freqs = Map.empty
  | otherwise =
      let items = [let n = HLeaf sym freq in QItem (hPriority n) n | (sym, freq) <- Map.toList freqs]
          root = combine (Set.fromList items) 0
          lengths = L.sortOn (\(s, l) -> (l, s)) (collectLengths root 0)
       in case lengths of
            [] -> Map.empty
            [(sym, _)] -> Map.singleton sym [False]
            ((_, firstLen) : _) -> Map.fromList (assignCodes 0 firstLen lengths)
  where
    combine q ord =
      case Set.minView q of
        Nothing -> HLeaf 0 0
        Just (QItem _ n1, q1) -> combine1 n1 q1 ord

    combine1 n1 q1 ord =
      case Set.minView q1 of
        Nothing -> n1
        Just (QItem _ n2, q2) ->
          let parent = HInternal (hWeight n1 + hWeight n2) n1 n2 ord
           in combine (Set.insert (QItem (hPriority parent) parent) q2) (ord + 1)

    collectLengths (HLeaf sym _) d = [(sym, max 1 d)]
    collectLengths (HInternal _ l r _) d = collectLengths l (d + 1) ++ collectLengths r (d + 1)

    assignCodes :: Integer -> Int -> [(Int, Int)] -> [(Int, [Bool])]
    assignCodes _ _ [] = []
    assignCodes code prevLen ((sym, len) : rest) =
      let shifted = if len > prevLen then code `shiftL` (len - prevLen) else code
          bits = [testBit shifted i | i <- [len - 1, len - 2 .. 0]]
       in (sym, bits) : assignCodes (shifted + 1) len rest

sortedLengths :: Map Int [Bool] -> [(Int, Int)]
sortedLengths table =
  L.sortOn (\(s, l) -> (l, s)) [(s, length bits) | (s, bits) <- Map.toList table]

-- ---------------------------------------------------------------------------
-- Pass 1: LZ Matching (exact descending order via 4-byte prefix index)
-- ---------------------------------------------------------------------------

data Command = Command
  { cmdInsertLen :: !Int
  , cmdCopyLen :: !Int
  , cmdCopyDist :: !Int
  , cmdLiterals :: ![Word8]
  }

prefixKey :: ByteString -> Int -> Int
prefixKey bs pos =
  let b0 = fromIntegral (BS.index bs pos) :: Int
      b1 = fromIntegral (BS.index bs (pos + 1)) :: Int
      b2 = fromIntegral (BS.index bs (pos + 2)) :: Int
      b3 = fromIntegral (BS.index bs (pos + 3)) :: Int
   in (b0 `shiftL` 24) .|. (b1 `shiftL` 16) .|. (b2 `shiftL` 8) .|. b3

insertPositions :: ByteString -> Int -> Int -> IntMap [Int] -> IntMap [Int]
insertPositions bs startPos endPos idx0 =
  L.foldl' step idx0 [startPos .. endPos]
  where
    n = BS.length bs
    step m p
      | p + minMatch <= n = IntMap.insertWith (++) (prefixKey bs p) [p] m
      | otherwise = m

findLongestMatch :: ByteString -> Int -> Int -> IntMap [Int] -> (Int, Int)
findLongestMatch bs pos winStart idx
  | n - pos < minMatch = (0, 0)
  | otherwise =
      let cands = IntMap.findWithDefault [] (prefixKey bs pos) idx
          (bestDist, bestLen) = scan cands 0 0
       in if bestLen < minMatch then (0, 0) else (bestDist, bestLen)
  where
    n = BS.length bs
    maxLen = min maxMatch (n - pos)

    scan [] bDist bLen = (bDist, bLen)
    scan (start : rest) bDist bLen
      | start < winStart = (bDist, bLen)
      | otherwise =
          let l = matchLen start 0
           in if l == maxMatch
                then (pos - start, l)
                else
                  if l > bLen
                    then scan rest (pos - start) l
                    else scan rest bDist bLen

    matchLen start off
      | off >= maxLen = off
      | BS.index bs (start + off) == BS.index bs (pos + off) = matchLen start (off + 1)
      | otherwise = off

buildCommands :: ByteString -> ([Command], [Word8])
buildCommands bs = go 0 [] [] IntMap.empty
  where
    n = BS.length bs

    go pos insertRev cmdsRev idx
      | pos >= n = (reverse cmdsRev, reverse insertRev)
      | otherwise =
          let winStart = max 0 (pos - maxWindow)
              (dist, len) = findLongestMatch bs pos winStart idx
              insLen = length insertRev
           in if len >= minMatch && insLen <= maxInsertPerIcc
                then
                  let actualCopy = findBestIccCopy insLen len
                      cmd = Command insLen actualCopy dist (reverse insertRev)
                      nextIdx = insertPositions bs pos (pos + actualCopy - 1) idx
                   in go (pos + actualCopy) [] (cmd : cmdsRev) nextIdx
                else
                  let nextIdx = insertPositions bs pos pos idx
                   in go (pos + 1) (BS.index bs pos : insertRev) cmdsRev nextIdx

-- ---------------------------------------------------------------------------
-- Pass 2a & 2c: Frequency Tallying & Encoding (O(1) simulated history)
-- ---------------------------------------------------------------------------

tallyFrequencies :: [Command] -> [Word8] -> ([Map Int Int], Map Int Int, Map Int Int)
tallyFrequencies cmds flushLits =
  let (litArr, iccF, distF, hist) =
        L.foldl' stepCmd (replicate numContexts Map.empty, Map.empty, Map.empty, IntMap.empty) cmds
      lastB = lastHistoryByte hist
      litArr2 = tallyFlush litArr lastB flushLits
      iccF2 = Map.insertWith (+) iccSentinel 1 iccF
   in (litArr2, iccF2, distF)
  where
    stepCmd (litFs, iccF, distF, hist) cmd =
      let icc = findIccCode (cmdInsertLen cmd) (cmdCopyLen cmd)
          dc = distCode (cmdCopyDist cmd)
          (litFs1, hist1) = L.foldl' stepLit (litFs, hist) (cmdLiterals cmd)
          hist2 = appendCopy hist1 (cmdCopyDist cmd) (cmdCopyLen cmd)
       in ( litFs1
          , Map.insertWith (+) icc 1 iccF
          , Map.insertWith (+) dc 1 distF
          , hist2
          )

    stepLit (litFs, hist) byte =
      let ctx = literalContext (lastHistoryByte hist)
          litFs1 = bumpMapAt ctx (fromIntegral byte) litFs
       in (litFs1, appendByte hist byte)

    tallyFlush litFs _ [] = litFs
    tallyFlush litFs prev (b : bs) =
      let ctx = literalContext prev
       in tallyFlush (bumpMapAt ctx (fromIntegral b) litFs) (Just b) bs

bumpMapAt :: Int -> Int -> [Map Int Int] -> [Map Int Int]
bumpMapAt idx key = zipWith (\i m -> if i == idx then Map.insertWith (+) key 1 m else m) [0 ..]

lastHistoryByte :: IntMap Word8 -> Maybe Word8
lastHistoryByte m =
  case IntMap.lookupMax m of
    Nothing -> Nothing
    Just (_, b) -> Just b

appendByte :: IntMap Word8 -> Word8 -> IntMap Word8
appendByte m b = IntMap.insert (IntMap.size m) b m

appendCopy :: IntMap Word8 -> Int -> Int -> IntMap Word8
appendCopy hist dist len = go hist (IntMap.size hist - dist) len
  where
    go m _ 0 = m
    go m src k =
      let b = IntMap.findWithDefault 0 src m
       in go (appendByte m b) (src + 1) (k - 1)

encodeCommands
  :: [Command]
  -> [Word8]
  -> [Map Int [Bool]]
  -> Map Int [Bool]
  -> Map Int [Bool]
  -> [Bool]
encodeCommands cmds flushLits litTables iccTableCodes distTableCodes =
  let (chunksRev, hist) = L.foldl' stepCmd ([], IntMap.empty) cmds
      sentinelBits = Map.findWithDefault [] iccSentinel iccTableCodes
      flushBits = encodeFlush (lastHistoryByte hist) flushLits
   in concat (reverse (flushBits : sentinelBits : chunksRev))
  where
    stepCmd (acc, hist) cmd =
      let icc = findIccCode (cmdInsertLen cmd) (cmdCopyLen cmd)
          IccEntry ib ie cb ce = iccTable ! icc
          iccBits = Map.findWithDefault [] icc iccTableCodes
          insExtra = rawBitsLsb (cmdInsertLen cmd - ib) ie
          copyExtra = rawBitsLsb (cmdCopyLen cmd - cb) ce
          (litBitsRev, hist1) = L.foldl' stepLit ([], hist) (cmdLiterals cmd)
          dc = distCode (cmdCopyDist cmd)
          DistEntry db de = distTable ! dc
          distBits = Map.findWithDefault [] dc distTableCodes
          distExtraBits = rawBitsLsb (cmdCopyDist cmd - db) de
          hist2 = appendCopy hist1 (cmdCopyDist cmd) (cmdCopyLen cmd)
          cmdBits = iccBits ++ insExtra ++ copyExtra ++ concat (reverse litBitsRev) ++ distBits ++ distExtraBits
       in (cmdBits : acc, hist2)

    stepLit (acc, hist) byte =
      let ctx = literalContext (lastHistoryByte hist)
          bits = Map.findWithDefault [] (fromIntegral byte) (tableAt ctx litTables)
       in (bits : acc, appendByte hist byte)

    encodeFlush _ [] = []
    encodeFlush prev (b : bs) =
      let ctx = literalContext prev
          bits = Map.findWithDefault [] (fromIntegral b) (tableAt ctx litTables)
       in bits ++ encodeFlush (Just b) bs

tableAt :: Int -> [Map Int [Bool]] -> Map Int [Bool]
tableAt idx tables = fromMaybe Map.empty (listToMaybe (drop idx tables))

rawBitsLsb :: Int -> Int -> [Bool]
rawBitsLsb val width = [testBit val i | i <- [0 .. width - 1]]

packBitsLsb :: [Bool] -> [Word8]
packBitsLsb [] = []
packBitsLsb bits =
  let (chunk, rest) = splitAt bitsPerByte bits
      byte = L.foldl' (\acc (i, b) -> if b then acc .|. (1 `shiftL` i) else acc) (0 :: Word8) (zip [0 ..] chunk)
   in byte : packBitsLsb rest

-- ---------------------------------------------------------------------------
-- Wire Serialization
-- ---------------------------------------------------------------------------

ensureCountFits :: [(Int, Int)] -> Either BrotliError ()
ensureCountFits pairs
  | length pairs > maxTableEntriesByte = Left LiteralTableOverflowError
  | otherwise = Right ()

encodeHeader :: Int -> Int -> Int -> [Int] -> [Word8]
encodeHeader origLen iccN distN ctxNs =
  [ fromIntegral ((origLen `shiftR` 24) .&. 0xFF)
  , fromIntegral ((origLen `shiftR` 16) .&. 0xFF)
  , fromIntegral ((origLen `shiftR` 8) .&. 0xFF)
  , fromIntegral (origLen .&. 0xFF)
  , fromIntegral iccN
  , fromIntegral distN
  ]
    ++ map fromIntegral ctxNs

encodeEntry1B :: (Int, Int) -> [Word8]
encodeEntry1B (sym, len) = [fromIntegral sym, fromIntegral len]

encodeEntry2B :: (Int, Int) -> [Word8]
encodeEntry2B (sym, len) =
  [ fromIntegral ((sym `shiftR` 8) .&. 0xFF)
  , fromIntegral (sym .&. 0xFF)
  , fromIntegral len
  ]

readWord32BE :: ByteString -> Int -> Integer
readWord32BE bs off =
  let b0 = fromIntegral (BS.index bs off) :: Integer
      b1 = fromIntegral (BS.index bs (off + 1)) :: Integer
      b2 = fromIntegral (BS.index bs (off + 2)) :: Integer
      b3 = fromIntegral (BS.index bs (off + 3)) :: Integer
   in (b0 `shiftL` 24) .|. (b1 `shiftL` 16) .|. (b2 `shiftL` 8) .|. b3

-- ---------------------------------------------------------------------------
-- Wire Parsing & Strict Table Validation
-- ---------------------------------------------------------------------------

validateCountRange :: Int -> Int -> Int -> Either BrotliError ()
validateCountRange lo hi n
  | n < lo || n > hi = Left InvalidTableError
  | otherwise = Right ()

parseTable1B :: ByteString -> Int -> Int -> Int -> Either BrotliError ([(Int, Int)], Int)
parseTable1B bs off count maxSym
  | off + count * iccEntryBytes > BS.length bs = Left TruncatedInputError
  | otherwise = do
      let entries =
            [ ( fromIntegral (BS.index bs (off + i * iccEntryBytes))
              , fromIntegral (BS.index bs (off + i * iccEntryBytes + 1))
              )
            | i <- [0 .. count - 1]
            ]
      validateCanonicalTable maxSym entries
      Right (entries, off + count * iccEntryBytes)

parseLitTables :: ByteString -> Int -> [Int] -> Either BrotliError ([[(Int, Int)]], Int)
parseLitTables bs off0 counts = go off0 counts []
  where
    go off [] acc = Right (reverse acc, off)
    go off (c : cs) acc
      | off + c * litEntryBytes > BS.length bs = Left TruncatedInputError
      | otherwise = do
          let entries =
                [ ( fromIntegral (BS.index bs (off + i * litEntryBytes)) `shiftL` 8
                      .|. fromIntegral (BS.index bs (off + i * litEntryBytes + 1))
                  , fromIntegral (BS.index bs (off + i * litEntryBytes + 2))
                  )
                | i <- [0 .. c - 1]
                ]
          validateCanonicalTable maxLitSymbol entries
          go (off + c * litEntryBytes) cs (entries : acc)

validateCanonicalTable :: Int -> [(Int, Int)] -> Either BrotliError ()
validateCanonicalTable _ [] = Right ()
validateCanonicalTable maxSym entries = do
  mapM_ checkEntry entries
  checkStrictlySorted entries
  checkKraft entries
  where
    checkEntry (sym, len)
      | sym < 0 || sym > maxSym = Left InvalidTableError
      | len < 1 || len > maxCodeLength = Left InvalidTableError
      | otherwise = Right ()

    checkStrictlySorted ((s1, l1) : rest@((s2, l2) : _))
      | (l1, s1) >= (l2, s2) = Left InvalidTableError
      | otherwise = checkStrictlySorted rest
    checkStrictlySorted _ = Right ()

    checkKraft es =
      let maxLen = maximum (map snd es)
          limit = (1 :: Integer) `shiftL` maxLen
          total = L.foldl' (\acc (_, l) -> acc + ((1 :: Integer) `shiftL` (maxLen - l))) 0 es
       in if total > limit then Left InvalidTableError else Right ()

-- ---------------------------------------------------------------------------
-- Canonical Decode Trie & Bounded STUArray Decoder
-- ---------------------------------------------------------------------------

data DecodeTrie
  = TEmpty
  | TLeaf !Int
  | TBranch !DecodeTrie !DecodeTrie

buildDecodeTrie :: [(Int, Int)] -> DecodeTrie
buildDecodeTrie [] = TEmpty
buildDecodeTrie [(sym, _)] = TBranch (TLeaf sym) TEmpty
buildDecodeTrie entries@((_, firstLen) : _) =
  let (_, _, trie) = L.foldl' insert (0 :: Integer, firstLen, TEmpty) entries
   in trie
  where
    insert (code, prevLen, trie) (sym, len) =
      let shifted = if len > prevLen then code `shiftL` (len - prevLen) else code
          bits = [testBit shifted i | i <- [len - 1, len - 2 .. 0]]
       in (shifted + 1, len, insertPath bits sym trie)

    insertPath [] sym _ = TLeaf sym
    insertPath (False : bs) sym TEmpty = TBranch (insertPath bs sym TEmpty) TEmpty
    insertPath (True : bs) sym TEmpty = TBranch TEmpty (insertPath bs sym TEmpty)
    insertPath (False : bs) sym (TBranch l r) = TBranch (insertPath bs sym l) r
    insertPath (True : bs) sym (TBranch l r) = TBranch l (insertPath bs sym r)
    insertPath _ _ leaf@(TLeaf _) = leaf

isEmptyTrie :: DecodeTrie -> Bool
isEmptyTrie TEmpty = True
isEmptyTrie _ = False

readBitAt :: ByteString -> Int -> Int -> Either BrotliError Bool
readBitAt bs totalBits bitPos
  | bitPos >= totalBits = Left BitStreamExhaustedError
  | otherwise =
      let byteIdx = bitPos `div` bitsPerByte
          bitIdx = bitPos `mod` bitsPerByte
       in Right (testBit (BS.index bs byteIdx) bitIdx)

readBitsLsb :: ByteString -> Int -> Int -> Int -> Either BrotliError (Int, Int)
readBitsLsb bs totalBits bitPos width
  | bitPos + width > totalBits = Left BitStreamExhaustedError
  | otherwise = do
      val <- foldM step 0 [0 .. width - 1]
      Right (val, bitPos + width)
  where
    step acc i = do
      b <- readBitAt bs totalBits (bitPos + i)
      Right (if b then acc .|. (1 `shiftL` i) else acc)

nextSymbol :: ByteString -> Int -> DecodeTrie -> Int -> Either BrotliError (Int, Int)
nextSymbol bs totalBits trie0 pos0 = walk trie0 pos0
  where
    walk (TLeaf sym) pos = Right (sym, pos)
    walk TEmpty _ = Left InvalidStreamError
    walk (TBranch l r) pos = do
      bit <- readBitAt bs totalBits pos
      walk (if bit then r else l) (pos + 1)

trieAt :: Int -> [DecodeTrie] -> DecodeTrie
trieAt idx tries = fromMaybe TEmpty (listToMaybe (drop idx tries))

writeBuf :: STUArray s Int Word8 -> Int -> Word8 -> ST s ()
writeBuf = writeArray

readBuf :: STUArray s Int Word8 -> Int -> ST s Word8
readBuf = readArray

freezeBuf :: STUArray s Int Word8 -> ST s (UArray Int Word8)
freezeBuf = freeze

decodePayload
  :: Int
  -> ByteString
  -> DecodeTrie
  -> DecodeTrie
  -> [DecodeTrie]
  -> Either BrotliError ByteString
decodePayload origLen bitData iccTrie distTrie litTries = runST $ do
  let arrUpper = max 0 (origLen - 1)
  buf <- newArray (0, arrUpper) (0 :: Word8)
  let totalBits = BS.length bitData * bitsPerByte

      decodeLit pos prev = do
        let ctx = literalContext prev
            trie = trieAt ctx litTries
        if isEmptyTrie trie
          then pure (Left InvalidStreamError)
          else pure (nextSymbol bitData totalBits trie pos)

      decodeLiterals _ emitted pos prev 0 = pure (Right (emitted, pos, prev))
      decodeLiterals arr emitted pos prev count = do
        res <- decodeLit pos prev
        case res of
          Left err -> pure (Left err)
          Right (sym, pos1) -> do
            let b = fromIntegral sym :: Word8
            writeBuf arr emitted b
            decodeLiterals arr (emitted + 1) pos1 (Just b) (count - 1)

      copyBytes _ emitted prev _ 0 = pure (emitted, prev)
      copyBytes arr emitted _ dist count = do
        b <- readBuf arr (emitted - dist)
        writeBuf arr emitted b
        copyBytes arr (emitted + 1) (Just b) dist (count - 1)

      checkTrailing pos
        | totalBits - pos >= bitsPerByte = Left TrailingDataError
        | otherwise = checkZeroPad pos
        where
          checkZeroPad p
            | p >= totalBits = Right ()
            | testBit (BS.index bitData (p `div` bitsPerByte)) (p `mod` bitsPerByte) = Left TrailingDataError
            | otherwise = checkZeroPad (p + 1)

      loop emitted pos prev =
        case nextSymbol bitData totalBits iccTrie pos of
          Left err -> pure (Left err)
          Right (icc, pos1)
            | icc == iccSentinel -> do
                let remFlush = origLen - emitted
                flushRes <- decodeLiterals buf emitted pos1 prev remFlush
                case flushRes of
                  Left err -> pure (Left err)
                  Right (_, pos2, _) ->
                    case checkTrailing pos2 of
                      Left err -> pure (Left err)
                      Right () -> pure (Right ())
            | otherwise -> do
                let IccEntry ib ie cb ce = iccTable ! icc
                case readBitsLsb bitData totalBits pos1 ie of
                  Left err -> pure (Left err)
                  Right (insExtra, pos2) ->
                    case readBitsLsb bitData totalBits pos2 ce of
                      Left err -> pure (Left err)
                      Right (copyExtra, pos3) -> do
                        let insLen = ib + insExtra
                            copyLen = cb + copyExtra
                            remCap = origLen - emitted
                        if insLen > remCap || copyLen > remCap - insLen
                          then pure (Left LengthMismatchError)
                          else do
                            insRes <- decodeLiterals buf emitted pos3 prev insLen
                            case insRes of
                              Left err -> pure (Left err)
                              Right (emitted1, pos4, prev1) ->
                                if isEmptyTrie distTrie
                                  then pure (Left InvalidStreamError)
                                  else
                                    case nextSymbol bitData totalBits distTrie pos4 of
                                      Left err -> pure (Left err)
                                      Right (dc, pos5) -> do
                                        let DistEntry db de = distTable ! dc
                                        case readBitsLsb bitData totalBits pos5 de of
                                          Left err -> pure (Left err)
                                          Right (distExtraVal, pos6) -> do
                                            let dist = db + distExtraVal
                                            if dist <= 0 || dist > emitted1
                                              then pure (Left InvalidDistanceError)
                                              else do
                                                (emitted2, prev2) <- copyBytes buf emitted1 prev1 dist copyLen
                                                loop emitted2 pos6 prev2

  res <- loop 0 0 Nothing
  case res of
    Left err -> pure (Left err)
    Right ()
      | origLen == 0 -> pure (Right BS.empty)
      | otherwise -> do
          frozen <- freezeBuf buf
          let (_, hi) = bounds frozen
              count = hi + 1
          pure (Right (fst (BS.unfoldrN count (\i -> if i <= hi then Just (frozen ! i, i + 1) else Nothing) 0)))

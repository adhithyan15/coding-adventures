-- | Independent byte-list oracle shared by exhaustive tests and fuzz targets.
module HttpOracle (requestOracle, responseOracle) where

import Data.ByteString (ByteString)
import qualified Data.ByteString as B
import Data.Char (chr)

import HistoricalWeb (HistoricalWebError(..), HistoricalWebErrorKind(..))

requestOracle :: ByteString -> Either HistoricalWebError ByteString
requestOracle wire
  | Just i <- prefixDifference = invalid (Just i)
  | otherwise = case stripLineEnding (reverse bytes) of
      Nothing -> invalid (Just (length bytes))
      Just line ->
        let address = drop 4 line
        in case firstUnprintable 4 address of
          Just offset -> invalid (Just offset)
          Nothing | null address -> invalid (Just 4)
                  | otherwise -> Right (B.pack (map fromIntegral address))
  where
    invalid offset = Left (HistoricalWebError InvalidRequest offset)
    bytes = map fromIntegral (B.unpack wire) :: [Int]
    prefixDifference = comparePrefix [71,69,84,32] bytes 0
    comparePrefix [] _ _ = Nothing
    comparePrefix (_:_) [] offset = Just offset
    comparePrefix (want:wants) (got:gots) offset
      | want == got = comparePrefix wants gots (offset + 1)
      | otherwise = Just offset
    stripLineEnding reversed = case reversed of
      10:13:rest -> Just (reverse rest)
      10:rest -> Just (reverse rest)
      _ -> Nothing
    firstUnprintable _ [] = Nothing
    firstUnprintable offset (byte:rest)
      | byte >= 0x21 && byte <= 0x7e = firstUnprintable (offset + 1) rest
      | otherwise = Just offset

responseOracle :: ByteString -> Either HistoricalWebError String
responseOracle body = decodeAt 0 (map fromIntegral (B.unpack body))
  where
    decodeAt _ [] = Right []
    decodeAt offset (byte:rest)
      | byte > 0x7f = Left (HistoricalWebError InvalidResponse (Just offset))
      | otherwise = (chr byte :) <$> decodeAt (offset + 1) rest

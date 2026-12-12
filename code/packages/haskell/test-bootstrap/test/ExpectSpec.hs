-- | Unit tests for Level 1 matchers (@L0.Expect@) and @not_@ negation.
module ExpectSpec (tests) where

import Control.Concurrent (myThreadId, throwTo)
import Control.Exception (AsyncException (ThreadKilled), displayException, throwIO, try)
import qualified Data.ByteString as B
import Data.Function ((&))
import qualified Data.Map.Strict as M
import qualified Data.Sequence as Seq
import qualified Data.Set as Set
import qualified Data.Text as T

import CodingAdventures.TestBootstrap.Error (PbtError (..))
import CodingAdventures.TestBootstrap.L0.Expect
import CodingAdventures.TestBootstrap.Tfv (TfvValue (..), f64BitsToDouble)
import Harness

assertFails :: String -> IO () -> IO ()
assertFails label = assertThrows label (\(BootstrapAssertionError m) -> not (null m))

tests :: [Test]
tests =
  [ test "toBe and not_ toBe" $ do
      expect (42 :: Int) & toBe 42
      expect (42 :: Int) & not_ & toBe 43
      assertFails "toBe mismatch" (expect (42 :: Int) & toBe 43)
      assertFails "not_ toBe match" (expect (42 :: Int) & not_ & toBe 42)
  , test "toBeF64 preserves -0.0 /= +0.0 and NaN == NaN" $ do
      expect (-0.0 :: Double) & not_ & toBeF64 0.0
      expect (0.0 / 0.0 :: Double) & toBeF64 (f64BitsToDouble 0x7ff0000000000001)
      assertFails "toBeF64 -0 vs +0" (expect (-0.0 :: Double) & toBeF64 0.0)
      assertFails "not_ toBeF64 equal" (expect (1.0 :: Double) & not_ & toBeF64 1.0)
  , test "toEqual across ToTfv instances" $ do
      expect () & toEqual TfvNull
      expect True & toEqual True
      expect (7 :: Int) & toEqual (7 :: Integer)
      expect (1 :: Int) & not_ & toEqual (1.0 :: Double)
      expect (1.5 :: Float) & toEqual (1.5 :: Double)
      expect (-0.0 :: Double) & not_ & toEqual (0.0 :: Double)
      expect (B.pack [0x61]) & not_ & toEqual ("a" :: T.Text)
      expect ([1, 2] :: [Int]) & toEqual ([1, 2] :: [Integer])
      expect (Nothing :: Maybe Int) & toEqual ()
      expect (Just (5 :: Int)) & toEqual (5 :: Int)
      let me = MapEntries [("b" :: T.Text, 2 :: Int), ("a", 1)]
      assertEq "MapEntries Eq" me me
      assertTrue "MapEntries Show" (not (null (show me)))
      expect (M.fromList [("a" :: T.Text, 1 :: Int), ("b", 2)]) & toEqual me
      assertFails "toEqual mismatch" (expect (1 :: Int) & toEqual (2 :: Int))
      assertFails "not_ toEqual match" (expect (1 :: Int) & not_ & toEqual (1 :: Int))
  , test "boolean, Maybe, Either, and NaN matchers" $ do
      expect True & toBeTrue
      expect False & not_ & toBeTrue
      expect False & toBeFalse
      expect True & not_ & toBeFalse
      assertFails "toBeTrue fail" (expect False & toBeTrue)
      assertFails "not_ toBeTrue fail" (expect True & not_ & toBeTrue)
      assertFails "toBeFalse fail" (expect True & toBeFalse)
      assertFails "not_ toBeFalse fail" (expect False & not_ & toBeFalse)

      expect (Nothing :: Maybe Int) & toBeNothing
      expect (Nothing :: Maybe Int) & toBeNull
      expect (Just (1 :: Int)) & not_ & toBeNothing
      expect (Just (1 :: Int)) & toBeJust
      expect (Nothing :: Maybe Int) & not_ & toBeJust
      assertFails "toBeNothing fail" (expect (Just (1 :: Int)) & toBeNothing)
      assertFails "not_ toBeNothing fail" (expect (Nothing :: Maybe Int) & not_ & toBeNothing)
      assertFails "toBeJust fail" (expect (Nothing :: Maybe Int) & toBeJust)
      assertFails "not_ toBeJust fail" (expect (Just (1 :: Int)) & not_ & toBeJust)

      expect (Left "err" :: Either String Int) & toBeLeft
      expect (Right 1 :: Either String Int) & not_ & toBeLeft
      expect (Right 1 :: Either String Int) & toBeRight
      expect (Left "err" :: Either String Int) & not_ & toBeRight
      assertFails "toBeLeft fail" (expect (Right 1 :: Either String Int) & toBeLeft)
      assertFails "not_ toBeLeft fail" (expect (Left "err" :: Either String Int) & not_ & toBeLeft)
      assertFails "toBeRight fail" (expect (Left "err" :: Either String Int) & toBeRight)
      assertFails "not_ toBeRight fail" (expect (Right 1 :: Either String Int) & not_ & toBeRight)

      expect (0.0 / 0.0 :: Double) & toBeNaN
      expect (1.0 :: Double) & not_ & toBeNaN
      assertFails "toBeNaN fail" (expect (1.0 :: Double) & toBeNaN)
      assertFails "not_ toBeNaN fail" (expect (0.0 / 0.0 :: Double) & not_ & toBeNaN)
  , test "ordering and toBeCloseTo matchers" $ do
      expect (10 :: Int) & toBeGreaterThan 5
      expect (5 :: Int) & not_ & toBeGreaterThan 5
      expect (5 :: Int) & toBeGreaterThanOrEqual 5
      expect (3 :: Int) & toBeLessThan 5
      expect (5 :: Int) & not_ & toBeLessThan 5
      expect (5 :: Int) & toBeLessThanOrEqual 5
      assertFails "gt fail" (expect (1 :: Int) & toBeGreaterThan 5)
      assertFails "not_ gt fail" (expect (10 :: Int) & not_ & toBeGreaterThan 5)
      assertFails "gte fail" (expect (1 :: Int) & toBeGreaterThanOrEqual 5)
      assertFails "not_ gte fail" (expect (5 :: Int) & not_ & toBeGreaterThanOrEqual 5)
      assertFails "lt fail" (expect (5 :: Int) & toBeLessThan 1)
      assertFails "not_ lt fail" (expect (1 :: Int) & not_ & toBeLessThan 5)
      assertFails "lte fail" (expect (5 :: Int) & toBeLessThanOrEqual 1)
      assertFails "not_ lte fail" (expect (5 :: Int) & not_ & toBeLessThanOrEqual 5)

      expect (0.1 + 0.2 :: Double) & toBeCloseTo 0.3 2
      expect (0.31 :: Double) & not_ & toBeCloseTo 0.3 2
      assertFails "closeTo fail" (expect (0.31 :: Double) & toBeCloseTo 0.3 2)
      assertFails "not_ closeTo fail" (expect (0.3 :: Double) & not_ & toBeCloseTo 0.3 2)
  , test "toContain, toContainText, toContainBytes, and toHaveLength" $ do
      expect ([1, 2, 3] :: [Int]) & toContain 2
      expect ([1, 2, 3] :: [Int]) & not_ & toContain 4
      expect ("hello world" :: T.Text) & toContainText "world"
      expect ("hello" :: T.Text) & not_ & toContainText "xyz"
      expect (B.pack [1, 2, 3, 4]) & toContainBytes (B.pack [2, 3])
      expect (B.pack [1, 2]) & not_ & toContainBytes (B.pack [3])
      assertFails "toContain fail" (expect ([1, 2] :: [Int]) & toContain 9)
      assertFails "not_ toContain fail" (expect ([1, 2] :: [Int]) & not_ & toContain 1)
      assertFails "toContainText fail" (expect ("abc" :: T.Text) & toContainText "z")
      assertFails "not_ toContainText fail" (expect ("abc" :: T.Text) & not_ & toContainText "b")
      assertFails "toContainBytes fail" (expect (B.pack [1]) & toContainBytes (B.pack [2]))
      assertFails "not_ toContainBytes fail" (expect (B.pack [1, 2]) & not_ & toContainBytes (B.pack [1]))

      expect ([1, 2, 3] :: [Int]) & toHaveLength 3
      expect ("abcd" :: T.Text) & toHaveLength 4
      expect (B.pack [1, 2]) & toHaveLength 2
      expect (M.fromList [("k" :: T.Text, 1 :: Int)]) & toHaveLength 1
      expect (Set.fromList [1 :: Int, 2]) & toHaveLength 2
      expect (Seq.fromList [1 :: Int, 2, 3, 4, 5]) & toHaveLength 5
      expect ([1] :: [Int]) & not_ & toHaveLength 2
      assertFails "toHaveLength fail" (expect ([1] :: [Int]) & toHaveLength 2)
      assertFails "not_ toHaveLength fail" (expect ([1] :: [Int]) & not_ & toHaveLength 1)
  , test "toThrow, toThrowText, toThrowMatching, and async rethrow" $ do
      expect (throwIO (ArgumentError "bad arg") :: IO ()) & toThrow
      expect (pure () :: IO ()) & not_ & toThrow
      assertFails "toThrow when pure" (expect (pure () :: IO ()) & toThrow)
      assertFails "not_ toThrow when throws" (expect (error "boom" :: IO ()) & not_ & toThrow)

      expect (throwIO (ArgumentError "bad arg") :: IO ()) & toThrowText "bad"
      expect (throwIO (ArgumentError "bad arg") :: IO ()) & not_ & toThrowText "other"
      assertFails "toThrowText wrong msg" (expect (throwIO (ArgumentError "bad arg") :: IO ()) & toThrowText "missing")
      assertFails "not_ toThrowText match" (expect (throwIO (ArgumentError "bad arg") :: IO ()) & not_ & toThrowText "bad")
      assertFails "toThrowText no throw" (expect (pure () :: IO ()) & toThrowText "x")

      expect (throwIO (ArgumentError "bad arg") :: IO ()) & toThrowMatching (\case ArgumentError _ -> True; _ -> False)
      assertFails
        "toThrowMatching predicate false"
        (expect (throwIO (ArgumentError "bad") :: IO ()) & toThrowMatching (\case NotFalsifying -> True; _ -> False))
      assertFails
        "not_ toThrowMatching predicate true"
        (expect (throwIO (ArgumentError "bad") :: IO ()) & not_ & toThrowMatching (\case ArgumentError _ -> True; _ -> False))
      assertFails
        "toThrowMatching wrong type"
        (expect (throwIO (BootstrapAssertionError "x") :: IO ()) & toThrowMatching (\case ArgumentError _ -> True; _ -> False))
      assertFails
        "toThrowMatching no throw"
        (expect (pure () :: IO ()) & toThrowMatching (\case ArgumentError _ -> True; _ -> False))

      assertEq "BootstrapAssertionError Eq" (BootstrapAssertionError "a") (BootstrapAssertionError "a")
      assertTrue "displayException on BootstrapAssertionError" (displayException (BootstrapAssertionError "hi") == "hi")

      -- Asynchronous exceptions must never be swallowed by toThrow.
      r <- try (expect (myThreadId >>= \tid -> throwTo tid ThreadKilled) & toThrow) :: IO (Either Control.Exception.AsyncException ())
      assertEq "ThreadKilled rethrown by toThrow" (Left ThreadKilled) r
  ]

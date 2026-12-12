-- | Level 1 ergonomic matchers built on top of TF01 deep equality and
-- bit-exact IEEE-754 float64 semantics (TF01o section 7).
--
-- Usage with @(&)@ from "Data.Function":
--
-- > expect (2 + 2 :: Int) & toBe 4
-- > expect (-0.0 :: Double) & not_ & toEqual (0.0 :: Double)
-- > expect (error "boom" :: IO ()) & toThrow
module CodingAdventures.TestBootstrap.L0.Expect
  ( -- * Assertion error and expectation wrapper
    BootstrapAssertionError (..)
  , Expectation (..)
  , expect
  , not_
    -- * Type conversion for 'toEqual' and length checks
  , ToTfv (..)
  , MapEntries (..)
  , HasLength (..)
    -- * Equality and predicate matchers
  , toBe
  , toBeF64
  , toEqual
  , toBeTrue
  , toBeFalse
  , toBeNothing
  , toBeNull
  , toBeJust
  , toBeLeft
  , toBeRight
  , toBeNaN
    -- * Ordering and numeric tolerance matchers
  , toBeGreaterThan
  , toBeGreaterThanOrEqual
  , toBeLessThan
  , toBeLessThanOrEqual
  , toBeCloseTo
    -- * Membership and length matchers
  , toContain
  , toContainText
  , toContainBytes
  , toHaveLength
    -- * Exception matchers (rethrow asynchronous exceptions)
  , toThrow
  , toThrowText
  , toThrowMatching
  ) where

import Control.Exception (Exception (..), SomeException, evaluate, throwIO)
import Control.Monad (void)
import qualified Data.ByteString as B
import qualified Data.Map.Strict as M
import qualified Data.Sequence as Seq
import qualified Data.Set as Set
import Data.Text (Text)
import qualified Data.Text as T
import GHC.Float (float2Double)

import CodingAdventures.TestBootstrap.Pbt.Safe (tryRecoverable)
import CodingAdventures.TestBootstrap.Tfv
  ( TfvValue (..)
  , doubleToF64Bits
  , encodeValue
  , f64Equals
  , valuesEqual
  )

-- | Exception thrown when a Level 1 expectation fails.
newtype BootstrapAssertionError = BootstrapAssertionError String
  deriving (Eq, Show)

instance Exception BootstrapAssertionError where
  displayException (BootstrapAssertionError msg) = msg

-- | Wrapper holding the actual value and polarity (@expNegated@).
data Expectation a = Expectation
  { expActual :: a
  , expNegated :: !Bool
  }

-- | Begins an assertion chain on @actual@.
expect :: a -> Expectation a
expect actual = Expectation {expActual = actual, expNegated = False}

-- | Negates the expectation polarity.
not_ :: Expectation a -> Expectation a
not_ e = e {expNegated = not (expNegated e)}

check :: Bool -> Expectation a -> String -> String -> IO ()
check passed e posMsg negMsg =
  if expNegated e
    then if not passed then pure () else failMsg negMsg
    else if passed then pure () else failMsg posMsg
  where
    failMsg m = length m `seq` throwIO (BootstrapAssertionError m)

-- | Wrapper for association lists intended to convert to 'TfvMap' in 'toEqual'.
newtype MapEntries k v = MapEntries [(k, v)]
  deriving (Eq, Show)

-- | Conversion into 'TfvValue' for 'toEqual'.
class ToTfv a where
  toTfv :: a -> TfvValue

instance ToTfv TfvValue where
  toTfv = id

instance ToTfv () where
  toTfv () = TfvNull

instance ToTfv Bool where
  toTfv = TfvBool

instance ToTfv Int where
  toTfv = TfvInt . toInteger

instance ToTfv Integer where
  toTfv = TfvInt

instance ToTfv Double where
  toTfv = TfvF64 . doubleToF64Bits

instance ToTfv Float where
  toTfv = TfvF64 . doubleToF64Bits . float2Double

instance ToTfv B.ByteString where
  toTfv = TfvBytes

instance ToTfv Text where
  toTfv = TfvText

instance ToTfv a => ToTfv [a] where
  toTfv = TfvList . map toTfv

instance ToTfv a => ToTfv (Maybe a) where
  toTfv Nothing = TfvNull
  toTfv (Just x) = toTfv x

instance (ToTfv k, ToTfv v) => ToTfv (M.Map k v) where
  toTfv = TfvMap . map (\(k, v) -> (toTfv k, toTfv v)) . M.toList

instance (ToTfv k, ToTfv v) => ToTfv (MapEntries k v) where
  toTfv (MapEntries kvs) = TfvMap (map (\(k, v) -> (toTfv k, toTfv v)) kvs)

-- | Containers with a length for 'toHaveLength'.
class HasLength a where
  lengthOf :: a -> Int

instance HasLength [a] where
  lengthOf = length

instance HasLength Text where
  lengthOf = T.length

instance HasLength B.ByteString where
  lengthOf = B.length

instance HasLength (M.Map k v) where
  lengthOf = M.size

instance HasLength (Set.Set a) where
  lengthOf = Set.size

instance HasLength (Seq.Seq a) where
  lengthOf = Seq.length

-- | Standard Haskell 'Eq' comparison.
toBe :: (Eq a, Show a) => a -> Expectation a -> IO ()
toBe expected e =
  check
    (expActual e == expected)
    e
    ("expected " ++ show expected ++ ", got " ++ show (expActual e))
    ("expected value not to be " ++ show expected)

-- | Bit-exact TF01 IEEE-754 float64 equality (all NaNs equal; @-0.0 /= +0.0@).
toBeF64 :: Double -> Expectation Double -> IO ()
toBeF64 expected e =
  check
    (f64Equals (expActual e) expected)
    e
    ("expected f64 " ++ show expected ++ ", got " ++ show (expActual e))
    ("expected f64 not to be " ++ show expected)

-- | Deep TF01 equality via 'toTfv' and 'valuesEqual'.
toEqual :: (ToTfv a, ToTfv b) => b -> Expectation a -> IO ()
toEqual expected e =
  let aVal = toTfv (expActual e)
      eVal = toTfv expected
   in check
        (valuesEqual aVal eVal)
        e
        ("expected " ++ T.unpack (encodeValue eVal) ++ ", got " ++ T.unpack (encodeValue aVal))
        ("expected values not to be deep-equal to " ++ T.unpack (encodeValue eVal))

toBeTrue :: Expectation Bool -> IO ()
toBeTrue e =
  check
    (expActual e)
    e
    "expected True, got False"
    "expected not True, got True"

toBeFalse :: Expectation Bool -> IO ()
toBeFalse e =
  check
    (not (expActual e))
    e
    "expected False, got True"
    "expected not False, got False"

toBeNothing :: Show a => Expectation (Maybe a) -> IO ()
toBeNothing e = case expActual e of
  Nothing -> check True e "" "expected Just ..., got Nothing"
  Just v -> check False e ("expected Nothing, got Just " ++ show v) ""

-- | Alias for 'toBeNothing'.
toBeNull :: Show a => Expectation (Maybe a) -> IO ()
toBeNull = toBeNothing

toBeJust :: Show a => Expectation (Maybe a) -> IO ()
toBeJust e = case expActual e of
  Just _ -> check True e "" "expected Nothing, got Just"
  Nothing -> check False e "expected Just ..., got Nothing" ""

toBeLeft :: (Show a, Show b) => Expectation (Either a b) -> IO ()
toBeLeft e = case expActual e of
  Left _ -> check True e "" "expected Right ..., got Left"
  Right r -> check False e ("expected Left ..., got Right " ++ show r) ""

toBeRight :: (Show a, Show b) => Expectation (Either a b) -> IO ()
toBeRight e = case expActual e of
  Right _ -> check True e "" "expected Left ..., got Right"
  Left l -> check False e ("expected Right ..., got Left " ++ show l) ""

toBeNaN :: (RealFloat a, Show a) => Expectation a -> IO ()
toBeNaN e =
  check
    (isNaN (expActual e))
    e
    ("expected NaN, got " ++ show (expActual e))
    "expected value not to be NaN"

toBeGreaterThan :: (Ord a, Show a) => a -> Expectation a -> IO ()
toBeGreaterThan bound e =
  check
    (expActual e > bound)
    e
    ("expected " ++ show (expActual e) ++ " > " ++ show bound)
    ("expected " ++ show (expActual e) ++ " not > " ++ show bound)

toBeGreaterThanOrEqual :: (Ord a, Show a) => a -> Expectation a -> IO ()
toBeGreaterThanOrEqual bound e =
  check
    (expActual e >= bound)
    e
    ("expected " ++ show (expActual e) ++ " >= " ++ show bound)
    ("expected " ++ show (expActual e) ++ " not >= " ++ show bound)

toBeLessThan :: (Ord a, Show a) => a -> Expectation a -> IO ()
toBeLessThan bound e =
  check
    (expActual e < bound)
    e
    ("expected " ++ show (expActual e) ++ " < " ++ show bound)
    ("expected " ++ show (expActual e) ++ " not < " ++ show bound)

toBeLessThanOrEqual :: (Ord a, Show a) => a -> Expectation a -> IO ()
toBeLessThanOrEqual bound e =
  check
    (expActual e <= bound)
    e
    ("expected " ++ show (expActual e) ++ " <= " ++ show bound)
    ("expected " ++ show (expActual e) ++ " not <= " ++ show bound)

-- | Checks @abs (actual - expected) < (10 ** (-precision)) / 2@.
toBeCloseTo :: Double -> Int -> Expectation Double -> IO ()
toBeCloseTo expected precision e =
  let tol = (10.0 ** negate (fromIntegral precision)) / 2.0
      ok = abs (expActual e - expected) < tol
   in check
        ok
        e
        ("expected " ++ show (expActual e) ++ " to be close to " ++ show expected ++ " (precision " ++ show precision ++ ")")
        ("expected " ++ show (expActual e) ++ " not to be close to " ++ show expected)

toContain :: (Eq a, Show a, Foldable f, Show (f a)) => a -> Expectation (f a) -> IO ()
toContain item e =
  check
    (elem item (expActual e))
    e
    ("expected " ++ show (expActual e) ++ " to contain " ++ show item)
    ("expected " ++ show (expActual e) ++ " not to contain " ++ show item)

toContainText :: Text -> Expectation Text -> IO ()
toContainText needle e =
  check
    (T.isInfixOf needle (expActual e))
    e
    ("expected text " ++ show (expActual e) ++ " to contain " ++ show needle)
    ("expected text " ++ show (expActual e) ++ " not to contain " ++ show needle)

toContainBytes :: B.ByteString -> Expectation B.ByteString -> IO ()
toContainBytes needle e =
  check
    (B.isInfixOf needle (expActual e))
    e
    ("expected bytes to contain " ++ show needle)
    ("expected bytes not to contain " ++ show needle)

toHaveLength :: (HasLength a, Show a) => Int -> Expectation a -> IO ()
toHaveLength expectedLen e =
  let actualLen = lengthOf (expActual e)
   in check
        (actualLen == expectedLen)
        e
        ("expected length " ++ show expectedLen ++ ", got " ++ show actualLen ++ " on " ++ show (expActual e))
        ("expected length not to be " ++ show expectedLen)

-- | Asserts that an 'IO' action throws a synchronous exception (rethrows async exceptions).
toThrow :: Expectation (IO a) -> IO ()
toThrow e = do
  r <- tryRecoverable (void (expActual e) >>= evaluate)
  case r of
    Left _ -> check True e "" "expected action not to throw"
    Right () -> check False e "expected action to throw, but it succeeded" ""

-- | Asserts that an 'IO' action throws a synchronous exception whose
-- 'displayException' contains @needle@.
toThrowText :: Text -> Expectation (IO a) -> IO ()
toThrowText needle e = do
  r <- tryRecoverable (void (expActual e) >>= evaluate)
  case r of
    Left (se :: SomeException) ->
      let msg = T.pack (displayException se)
       in check
            (T.isInfixOf needle msg)
            e
            ("expected exception containing " ++ show needle ++ ", got " ++ show msg)
            ("expected exception not containing " ++ show needle)
    Right () ->
      check False e ("expected exception containing " ++ show needle ++ ", but action succeeded") ""

-- | Asserts that an 'IO' action throws a synchronous exception of type @e@
-- satisfying @predicate@.
toThrowMatching :: forall e a. Exception e => (e -> Bool) -> Expectation (IO a) -> IO ()
toThrowMatching predicate ex = do
  r <- tryRecoverable (void (expActual ex) >>= evaluate)
  case r of
    Left (se :: SomeException) -> case fromException se of
      Just typed ->
        check
          (predicate typed)
          ex
          ("thrown exception did not match predicate: " ++ displayException typed)
          "expected thrown exception not to match predicate"
      Nothing ->
        check
          False
          ex
          ("thrown exception had unexpected type: " ++ displayException se)
          ""
    Right () -> check False ex "expected action to throw, but it succeeded" ""

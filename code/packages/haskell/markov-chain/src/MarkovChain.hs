module MarkovChain
  ( State
  , Context
  , MarkovChain
  , MarkovError(..)
  , newMarkovChain
  , order
  , smoothing
  , states
  , train
  , trainString
  , probability
  , transitionMatrix
  , nextStateWithDraw
  , generateWithDraws
  , generateStringWithDraws
  , stationaryContextDistribution
  , stationaryDistribution
  ) where

import qualified Data.Foldable as Foldable
import qualified Data.List as L
import Data.Map.Strict (Map)
import qualified Data.Map.Strict as Map
import qualified Data.Sequence as Seq
import Data.Set (Set)
import qualified Data.Set as Set

import MarkovChain.Constants
  ( aperiodicPeriod
  , convergenceTolerance
  , maxContexts
  , maxDrawExclusive
  , maxGenerateLength
  , maxOrder
  , maxPowerIterations
  , maxSequenceLength
  , maxSmoothing
  , maxStates
  , minDraw
  , minLength
  , minOrder
  , minSmoothing
  , rowSumTolerance
  )
import MarkovChain.Errors (MarkovError(..))

type State = String
type Context = [State]

data MarkovChain = MarkovChain
  { mcOrder :: Int
  , mcSmoothing :: Double
  , mcStates :: Set State
  , mcStateOrder :: Seq.Seq State
  , mcCounts :: Map Context (Map State Double)
  } deriving (Eq, Show)

order :: MarkovChain -> Int
order = mcOrder

smoothing :: MarkovChain -> Double
smoothing = mcSmoothing

states :: MarkovChain -> [State]
states = Foldable.toList . mcStateOrder

newMarkovChain :: Int -> Double -> [State] -> Either MarkovError MarkovChain
newMarkovChain k alpha initialStates
  | k < minOrder || k > maxOrder = Left InvalidOrderError
  | isNaN alpha || isInfinite alpha || alpha < minSmoothing || alpha > maxSmoothing =
      Left InvalidSmoothingError
  | otherwise = do
      (stateSet, stateSeq) <- buildBoundedStates maxStates Set.empty Seq.empty initialStates
      Right MarkovChain
        { mcOrder = k
        , mcSmoothing = alpha
        , mcStates = stateSet
        , mcStateOrder = stateSeq
        , mcCounts = Map.empty
        }

buildBoundedStates
  :: Int
  -> Set State
  -> Seq.Seq State
  -> [State]
  -> Either MarkovError (Set State, Seq.Seq State)
buildBoundedStates _ accSet accSeq [] = Right (accSet, accSeq)
buildBoundedStates limit accSet accSeq (s : rest)
  | Set.member s accSet = buildBoundedStates limit accSet accSeq rest
  | Set.size accSet >= limit = Left ResourceLimitExceededError
  | otherwise = buildBoundedStates limit (Set.insert s accSet) (accSeq Seq.|> s) rest

boundedLength :: Int -> [a] -> Maybe Int
boundedLength limit = go 0
  where
    go n [] = Just n
    go n (_ : xs)
      | n >= limit = Nothing
      | otherwise = go (n + 1) xs

train :: [State] -> MarkovChain -> Either MarkovError MarkovChain
train tokens mc =
  case boundedLength maxSequenceLength tokens of
    Nothing -> Left ResourceLimitExceededError
    Just len
      | len < mcOrder mc + 1 -> Left SeedTooShortError
      | otherwise -> do
          (allStates, allStateOrder) <-
            buildBoundedStates maxStates (mcStates mc) (mcStateOrder mc) tokens
          counts' <- slideWindows (mcOrder mc) (mcCounts mc) tokens
          Right mc
            { mcStates = allStates
            , mcStateOrder = allStateOrder
            , mcCounts = counts'
            }

slideWindows :: Int -> Map Context (Map State Double) -> [State] -> Either MarkovError (Map Context (Map State Double))
slideWindows k counts xs =
  case drop k xs of
    [] -> Right counts
    (target : _) ->
      let ctx = take k xs
          row = Map.findWithDefault Map.empty ctx counts
          row' = Map.insertWith (+) target 1.0 row
          isNewCtx = Map.notMember ctx counts
       in if isNewCtx && Map.size counts >= maxContexts
            then Left ResourceLimitExceededError
            else slideWindows k (Map.insert ctx row' counts) (drop 1 xs)

trainString :: String -> MarkovChain -> Either MarkovError MarkovChain
trainString text = train [[c] | c <- text]

rowDistribution :: Context -> MarkovChain -> Map State Double
rowDistribution ctx mc =
  case Map.lookup ctx (mcCounts mc) of
    Just rawRow ->
      let rawSum = sum (Map.elems rawRow)
          alpha = mcSmoothing mc
       in if alpha == 0.0
            then Map.map (/ rawSum) rawRow
            else
              let stateList = Set.toAscList (mcStates mc)
                  total = rawSum + alpha * fromIntegral (length stateList)
               in Map.fromDistinctAscList
                    [(s, (Map.findWithDefault 0.0 s rawRow + alpha) / total) | s <- stateList]
    Nothing ->
      let alpha = mcSmoothing mc
          stateList = Set.toAscList (mcStates mc)
       in if alpha > 0.0 && mcOrder mc == 1 && all (`Set.member` mcStates mc) ctx && not (null stateList)
            then
              let p = 1.0 / fromIntegral (length stateList)
               in Map.fromDistinctAscList [(s, p) | s <- stateList]
            else Map.empty

activeContexts :: MarkovChain -> [Context]
activeContexts mc
  | mcOrder mc == 1 = [[s] | s <- Set.toAscList (mcStates mc)]
  | otherwise = Map.keys (mcCounts mc)

transitionMatrix :: MarkovChain -> Map Context (Map State Double)
transitionMatrix mc =
  Map.fromList
    [ (ctx, row)
    | ctx <- activeContexts mc
    , let row = rowDistribution ctx mc
    , not (Map.null row)
    ]

validateContextLen :: Int -> Context -> Either MarkovError ()
validateContextLen k ctx =
  case boundedLength (k + 1) ctx of
    Just len
      | len < k -> Left SeedTooShortError
      | len == k -> Right ()
    _ -> Left UnknownStateError

probability :: Context -> State -> MarkovChain -> Either MarkovError Double
probability ctx target mc = do
  validateContextLen (mcOrder mc) ctx
  Right (Map.findWithDefault 0.0 target (rowDistribution ctx mc))

nextStateWithDraw :: Context -> Double -> MarkovChain -> Either MarkovError State
nextStateWithDraw ctx draw mc
  | isNaN draw || isInfinite draw || draw < minDraw || draw >= maxDrawExclusive =
      Left InvalidDrawError
  | otherwise = do
      validateContextLen (mcOrder mc) ctx
      pickState draw 0.0 Nothing (Map.toAscList (rowDistribution ctx mc))

pickState :: Double -> Double -> Maybe State -> [(State, Double)] -> Either MarkovError State
pickState _ _ Nothing [] = Left UnknownStateError
pickState _ _ (Just fallback) [] = Right fallback
pickState draw cum _ ((s, p) : rest)
  | draw < cum + p = Right s
  | otherwise = pickState draw (cum + p) (Just s) rest

generateWithDraws :: Context -> Int -> [Double] -> MarkovChain -> Either MarkovError [State]
generateWithDraws seed targetLen draws mc
  | targetLen < minLength = Left InvalidLengthError
  | targetLen > maxGenerateLength = Left ResourceLimitExceededError
  | otherwise =
      case boundedLength maxSequenceLength seed of
        Nothing -> Left ResourceLimitExceededError
        Just seedLen
          | seedLen < mcOrder mc -> Left SeedTooShortError
          | targetLen == minLength -> Right []
          | otherwise ->
              let initCtx = drop (seedLen - mcOrder mc) seed
               in if Map.null (rowDistribution initCtx mc)
                    then Left UnknownStateError
                    else if targetLen <= seedLen
                      then Right (take targetLen seed)
                      else do
                        generated <- stepGen (targetLen - seedLen) initCtx draws []
                        Right (seed ++ generated)
  where
    stepGen 0 _ _ revAcc = Right (reverse revAcc)
    stepGen _ _ [] _ = Left InvalidDrawError
    stepGen remaining ctx (d : ds) revAcc = do
      nxt <- nextStateWithDraw ctx d mc
      let nextCtx = drop 1 ctx ++ [nxt]
      stepGen (remaining - 1) nextCtx ds (nxt : revAcc)

generateStringWithDraws :: String -> Int -> [Double] -> MarkovChain -> Either MarkovError String
generateStringWithDraws seed targetLen draws mc =
  concat <$> generateWithDraws [[c] | c <- seed] targetLen draws mc

stationaryContextDistribution :: MarkovChain -> Either MarkovError (Map Context Double)
stationaryContextDistribution mc =
  let verts = activeContexts mc
      vertSet = Set.fromList verts
      nVerts = length verts
   in case verts of
        [] -> Left NotErgodicError
        root : _ ->
          let rowPairs = [(u, rowDistribution u mc) | u <- verts]
              rowMap = Map.fromList rowPairs
           in if not (all (rowClosed vertSet) rowPairs)
                then Left NotErgodicError
                else
                  let fwd = Map.fromList
                        [ (u, [drop 1 u ++ [t] | (t, p) <- Map.toAscList (rowMap Map.! u), p > 0.0])
                        | u <- verts
                        ]
                      rev = buildReverse verts fwd
                      fwdLevels = bfsLevels root fwd
                      revLevels = bfsLevels root rev
                   in if Map.size fwdLevels /= nVerts || Map.size revLevels /= nVerts
                        then Left NotErgodicError
                        else
                          let period = computePeriod verts fwd fwdLevels
                           in if period /= aperiodicPeriod
                                then Left NotErgodicError
                                else
                                  let initDist = Map.fromList [(u, 1.0 / fromIntegral nVerts) | u <- verts]
                                   in powerIterate 0 verts rowMap initDist

stationaryDistribution :: MarkovChain -> Either MarkovError (Map State Double)
stationaryDistribution mc
  | mcOrder mc /= 1 = Left InvalidOrderError
  | otherwise = do
      dist <- stationaryContextDistribution mc
      Right (Map.fromList [(s, p) | ([s], p) <- Map.toAscList dist])

rowClosed :: Set Context -> (Context, Map State Double) -> Bool
rowClosed vertSet (u, row) =
  let total = sum (Map.elems row)
      okSum = abs (total - 1.0) <= rowSumTolerance
      okTargets = all (\(t, p) -> p <= 0.0 || Set.member (drop 1 u ++ [t]) vertSet) (Map.toAscList row)
   in not (Map.null row) && okSum && okTargets

buildReverse :: [Context] -> Map Context [Context] -> Map Context [Context]
buildReverse verts fwd =
  let emptyRev = Map.fromList [(u, []) | u <- verts]
   in L.foldl' addFrom emptyRev verts
  where
    addFrom acc u =
      L.foldl' (\m v -> Map.adjust (u :) v m) acc (Map.findWithDefault [] u fwd)

bfsLevels :: Context -> Map Context [Context] -> Map Context Int
bfsLevels root adj = go (Seq.singleton root) (Map.singleton root 0)
  where
    go queue levels =
      case Seq.viewl queue of
        Seq.EmptyL -> levels
        u Seq.:< rest ->
          let lvl = levels Map.! u
              neighbors = Map.findWithDefault [] u adj
              (nextQ, nextL) = L.foldl' (visit (lvl + 1)) (rest, levels) neighbors
           in go nextQ nextL
    visit nextLvl (q, lvls) v
      | Map.member v lvls = (q, lvls)
      | otherwise = (q Seq.|> v, Map.insert v nextLvl lvls)

computePeriod :: [Context] -> Map Context [Context] -> Map Context Int -> Int
computePeriod verts fwd levels =
  L.foldl' gcd 0
    [ abs (levels Map.! u + 1 - levels Map.! v)
    | u <- verts
    , v <- Map.findWithDefault [] u fwd
    ]

powerIterate
  :: Int
  -> [Context]
  -> Map Context (Map State Double)
  -> Map Context Double
  -> Either MarkovError (Map Context Double)
powerIterate iter verts rowMap dist
  | iter >= maxPowerIterations = Left NotErgodicError
  | otherwise =
      let zero = Map.fromList [(u, 0.0) | u <- verts]
          nextDist = L.foldl' stepFrom zero verts
          delta = maximum [abs (nextDist Map.! u - dist Map.! u) | u <- verts]
       in if delta < convergenceTolerance
            then Right nextDist
            else powerIterate (iter + 1) verts rowMap nextDist
  where
    stepFrom acc u =
      let pu = dist Map.! u
          row = rowMap Map.! u
       in L.foldl'
            (\m (t, pt) -> Map.insertWith (+) (drop 1 u ++ [t]) (pu * pt) m)
            acc
            (Map.toAscList row)

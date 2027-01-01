module MarkovChain.Constants
  ( minOrder
  , maxOrder
  , maxStates
  , maxContexts
  , maxSequenceLength
  , maxGenerateLength
  , maxSmoothing
  , maxPowerIterations
  , convergenceTolerance
  , rowSumTolerance
  , minLength
  , minDraw
  , maxDrawExclusive
  , minSmoothing
  , aperiodicPeriod
  ) where

minOrder :: Int
minOrder = 1

maxOrder :: Int
maxOrder = 32

maxStates :: Int
maxStates = 4096

maxContexts :: Int
maxContexts = 65536

maxSequenceLength :: Int
maxSequenceLength = 100000

maxGenerateLength :: Int
maxGenerateLength = 100000

maxSmoothing :: Double
maxSmoothing = 1.0e6

maxPowerIterations :: Int
maxPowerIterations = 10000

convergenceTolerance :: Double
convergenceTolerance = 1.0e-10

rowSumTolerance :: Double
rowSumTolerance = 1.0e-9

minLength :: Int
minLength = 0

minDraw :: Double
minDraw = 0.0

maxDrawExclusive :: Double
maxDrawExclusive = 1.0

minSmoothing :: Double
minSmoothing = 0.0

aperiodicPeriod :: Int
aperiodicPeriod = 1

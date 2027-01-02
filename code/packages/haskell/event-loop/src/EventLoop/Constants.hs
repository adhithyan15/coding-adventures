module EventLoop.Constants
  ( maxSources
  , maxHandlers
  , maxQueueEvents
  , defaultMaxIterations
  , maxIterationsLimit
  , minIterations
  ) where

maxSources :: Int
maxSources = 1024

maxHandlers :: Int
maxHandlers = 1024

maxQueueEvents :: Int
maxQueueEvents = 65536

defaultMaxIterations :: Int
defaultMaxIterations = 100000

maxIterationsLimit :: Int
maxIterationsLimit = 1000000

minIterations :: Int
minIterations = 1

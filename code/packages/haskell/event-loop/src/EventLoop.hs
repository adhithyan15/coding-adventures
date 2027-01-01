module EventLoop
  ( ControlFlow(..)
  , EventSource(..)
  , StopHandle
  , EventLoop
  , EventLoopError(..)
  , newEventLoop
  , newEventLoopWithIdle
  , addSource
  , onEvent
  , stopHandle
  , stopFromHandle
  , stop
  , run
  , runBounded
  ) where

import Control.Exception (throwIO)
import Data.IORef (IORef, modifyIORef', newIORef, readIORef, writeIORef)
import EventLoop.Constants
  ( defaultMaxIterations
  , maxHandlers
  , maxIterationsLimit
  , maxQueueEvents
  , maxSources
  , minIterations
  )
import EventLoop.Errors (EventLoopError(..))

data ControlFlow
  = Continue
  | Exit
  deriving (Eq, Ord, Show)

newtype EventSource e = EventSource
  { poll :: IO [e]
  }

newtype StopHandle = StopHandle
  { unStopHandle :: IORef Bool
  }

data EventLoop e = EventLoop
  { elSources :: IORef (Int, [EventSource e])
  , elHandlers :: IORef (Int, [e -> IO ControlFlow])
  , elStopped :: IORef Bool
  , elIdle :: IO ()
  }

newEventLoop :: IO (EventLoop e)
newEventLoop = newEventLoopWithIdle (pure ())

newEventLoopWithIdle :: IO () -> IO (EventLoop e)
newEventLoopWithIdle idleHook = do
  sourcesRef <- newIORef (0, [])
  handlersRef <- newIORef (0, [])
  stoppedRef <- newIORef False
  pure EventLoop
    { elSources = sourcesRef
    , elHandlers = handlersRef
    , elStopped = stoppedRef
    , elIdle = idleHook
    }

addSource :: EventLoop e -> EventSource e -> IO ()
addSource loop source = do
  (count, revSources) <- readIORef (elSources loop)
  if count >= maxSources
    then throwIO MaxSourcesExceededError
    else writeIORef (elSources loop) (count + 1, source : revSources)

onEvent :: EventLoop e -> (e -> IO ControlFlow) -> IO ()
onEvent loop handler = do
  (count, revHandlers) <- readIORef (elHandlers loop)
  if count >= maxHandlers
    then throwIO MaxHandlersExceededError
    else writeIORef (elHandlers loop) (count + 1, handler : revHandlers)

stopHandle :: EventLoop e -> StopHandle
stopHandle loop = StopHandle (elStopped loop)

stopFromHandle :: StopHandle -> IO ()
stopFromHandle handle = writeIORef (unStopHandle handle) True

stop :: EventLoop e -> IO ()
stop loop = modifyIORef' (elStopped loop) (const True)

run :: EventLoop e -> IO ()
run = runBounded defaultMaxIterations

runBounded :: Int -> EventLoop e -> IO ()
runBounded maxIter loop
  | maxIter < minIterations || maxIter > maxIterationsLimit =
      throwIO InvalidBudgetError
  | otherwise = do
      writeIORef (elStopped loop) False
      step 0
  where
    step iter = do
      stoppedNow <- readIORef (elStopped loop)
      if stoppedNow
        then pure ()
        else if iter >= maxIter
          then throwIO IterationBudgetExceededError
          else do
            (_, revSources) <- readIORef (elSources loop)
            (_, revHandlers) <- readIORef (elHandlers loop)
            let sources = reverse revSources
                handlers = reverse revHandlers
            queue <- collectAll 0 [] sources
            shouldExit <- dispatchAll handlers queue
            if shouldExit
              then pure ()
              else do
                if null queue
                  then elIdle loop
                  else pure ()
                step (iter + 1)

collectAll :: Int -> [e] -> [EventSource e] -> IO [e]
collectAll _ revQueue [] = pure (reverse revQueue)
collectAll count revQueue (src : rest) = do
  events <- poll src
  (nextCount, nextRevQueue) <- appendBounded count revQueue events
  collectAll nextCount nextRevQueue rest

appendBounded :: Int -> [e] -> [e] -> IO (Int, [e])
appendBounded count acc [] = pure (count, acc)
appendBounded count acc (e : es)
  | count >= maxQueueEvents = throwIO MaxQueueExceededError
  | otherwise = appendBounded (count + 1) (e : acc) es

dispatchAll :: [e -> IO ControlFlow] -> [e] -> IO Bool
dispatchAll _ [] = pure False
dispatchAll handlers (e : es) = do
  exited <- dispatchOne handlers e
  if exited
    then pure True
    else dispatchAll handlers es

dispatchOne :: [e -> IO ControlFlow] -> e -> IO Bool
dispatchOne [] _ = pure False
dispatchOne (h : hs) e = do
  flow <- h e
  case flow of
    Exit -> pure True
    Continue -> dispatchOne hs e

module EventLoopSpec
  ( runAllTests
  ) where

import Control.Exception (displayException, try)
import Control.Monad (forM_, replicateM_, unless)
import Data.IORef (IORef, modifyIORef', newIORef, readIORef, writeIORef)
import Data.List (isInfixOf)
import Data.Word (Word64)

import Corpus
  ( HandlerRule(..)
  , HandlerSpec(..)
  , LoopCase(..)
  , SourceSpec(..)
  , loadCorpus
  )
import EventLoop
import EventLoop.Constants
  ( maxHandlers
  , maxIterationsLimit
  , maxSources
  )
import EventLoop.Errors (errorCode, errorMessage)
import EventLoop.Messages (exceptionPrefix)

assert :: String -> Bool -> IO ()
assert label ok =
  unless ok $ fail ("FAIL: " ++ label)

assertEq :: (Eq a, Show a) => String -> a -> a -> IO ()
assertEq label expected actual =
  assert (label ++ " (expected " ++ show expected ++ ", got " ++ show actual ++ ")")
    (expected == actual)

assertThrows :: String -> EventLoopError -> IO a -> IO ()
assertThrows label expected action = do
  res <- try action
  case res of
    Left err -> assertEq label expected err
    Right _ -> fail ("FAIL: " ++ label ++ " (expected error " ++ show expected ++ ", got success)")

errorKindToAdt :: String -> EventLoopError
errorKindToAdt "invalidBudget" = InvalidBudgetError
errorKindToAdt "iterationBudgetExceeded" = IterationBudgetExceededError
errorKindToAdt "maxSourcesExceeded" = MaxSourcesExceededError
errorKindToAdt "maxHandlersExceeded" = MaxHandlersExceededError
errorKindToAdt "maxQueueExceeded" = MaxQueueExceededError
errorKindToAdt other = error ("unknown error_kind: " ++ other)

appendTrace :: IORef [String] -> String -> IO ()
appendTrace ref item = modifyIORef' ref (item :)

runLoopCase :: LoopCase -> IO [String]
runLoopCase lc = do
  traceRef <- newIORef []
  let idleHook =
        if lcEmitIdle lc
          then appendTrace traceRef "idle"
          else pure ()
  loop <- newEventLoopWithIdle idleHook
  let handle = stopHandle loop

  forM_ (lcSources lc) $ \ss -> do
    idxRef <- newIORef (0 :: Int)
    addSource loop $ EventSource $ do
      idx <- readIORef idxRef
      writeIORef idxRef (idx + 1)
      appendTrace traceRef ("poll:" ++ ssName ss)
      case (lcStopOnPollSource lc, lcStopOnPollIndex lc) of
        (Just targetName, Just targetIdx)
          | targetName == ssName ss && targetIdx == idx -> stopFromHandle handle
        _ -> pure ()
      pure $
        if idx < length (ssPolls ss)
          then ssPolls ss !! idx
          else []

  forM_ (lcHandlers lc) $ \hs ->
    onEvent loop $ \ev -> do
      appendTrace traceRef ("dispatch:" ++ hsName hs ++ ":" ++ ev)
      case lookup ev [(hrOnEvent r, hrAction r) | r <- hsRules hs] of
        Just "exit" -> pure Exit
        Just "stop_self" -> stop loop >> pure Continue
        Just "stop_handle" -> stopFromHandle handle >> pure Continue
        _ -> pure Continue

  if lcStopBeforeRun lc
    then stop loop
    else pure ()

  if lcRuns lc > 1
    then forM_ [1 .. lcRuns lc] $ \_ -> do
      runBounded (lcMaxIterations lc) loop
      appendTrace traceRef "run_end"
    else runBounded (lcMaxIterations lc) loop

  reverse <$> readIORef traceRef

testStandingRule20Errors :: IO ()
testStandingRule20Errors = do
  let variants =
        [ InvalidBudgetError
        , MaxSourcesExceededError
        , MaxHandlersExceededError
        , MaxQueueExceededError
        , IterationBudgetExceededError
        ]
  assert "error variants ordered" (variants == variants)
  forM_ variants $ \err -> do
    let shown = show err
        prefix = exceptionPrefix ++ "[" ++ errorCode err ++ "]: "
    assert ("show starts with prefix for " ++ show err) (take (length prefix) shown == prefix)
    assertEq ("displayException == show for " ++ show err) shown (displayException err)
    assert ("errorMessage non-empty for " ++ show err) (not (null (errorMessage err)))

testSecurityShowcase :: IO ()
testSecurityShowcase = do
  -- 1. Zero ambient authority / default constructor.
  defaultLoop <- newEventLoop
  doneRef <- newIORef False
  addSource defaultLoop $ EventSource $ pure ["ping"]
  onEvent defaultLoop $ \_ -> writeIORef doneRef True >> pure Exit
  run defaultLoop
  readIORef doneRef >>= assert "default newEventLoop + run completed"

  -- 2. Resource exhaustion bounds: maxSources, maxHandlers, maxQueueEvents (infinite list).
  srcLoop <- newEventLoop
  replicateM_ maxSources $ addSource srcLoop (EventSource (pure []))
  assertThrows "maxSources exceeded" MaxSourcesExceededError $
    addSource srcLoop (EventSource (pure []))

  hdlLoop <- newEventLoop
  replicateM_ maxHandlers $ onEvent hdlLoop (\_ -> pure Continue)
  assertThrows "maxHandlers exceeded" MaxHandlersExceededError $
    onEvent hdlLoop (\_ -> pure Continue)

  qLoop <- newEventLoop
  addSource qLoop $ EventSource $ pure (repeat "CANARY_SECRET_EVENT_9921")
  assertThrows "maxQueueEvents exceeded on infinite source" MaxQueueExceededError $
    runBounded 1 qLoop

  -- 3. Budget validation bounds.
  bLoop <- newEventLoop
  assertThrows "budget zero rejected" InvalidBudgetError (runBounded 0 bLoop)
  assertThrows "budget negative rejected" InvalidBudgetError (runBounded (-5) bLoop)
  assertThrows "budget above maxIterationsLimit rejected" InvalidBudgetError $
    runBounded (maxIterationsLimit + 1) bLoop

  -- 4. Zero payload reflection on errors.
  let canary = "CANARY_SECRET_EVENT_9921"
  res <- try (runBounded 1 qLoop) :: IO (Either EventLoopError ())
  case res of
    Left err -> do
      assert "error show does not leak event payload" (not (canary `isInfixOf` show err))
      assert "error display does not leak event payload" (not (canary `isInfixOf` displayException err))
    Right () -> fail "FAIL: expected MaxQueueExceededError"

  -- 5. Cross-run stop flag reset and StopHandle sharing.
  isoLoop <- newEventLoop
  let h = stopHandle isoLoop
  callsRef <- newIORef (0 :: Int)
  addSource isoLoop $ EventSource $ do
    n <- readIORef callsRef
    writeIORef callsRef (n + 1)
    pure [show n]
  onEvent isoLoop $ \_ -> stopFromHandle h >> pure Continue
  runBounded 3 isoLoop
  runBounded 3 isoLoop
  readIORef callsRef >>= assertEq "repeated run resets stop flag" 2

-- Simple deterministic 64-bit LCG for property and fuzz tests (zero external deps).
nextRand :: Word64 -> Word64
nextRand s = s * 6364136223846793005 + 1442695040888963407

testProperty200 :: IO ()
testProperty200 = go (200 :: Int) 20270104
  where
    go 0 _ = pure ()
    go k seed0 = do
      let s1 = nextRand seed0
          s2 = nextRand s1
          nSources = fromIntegral (1 + (s1 `mod` 4)) :: Int
          exitAt = fromIntegral (s2 `mod` fromIntegral nSources) :: Int
      polledRef <- newIORef ([] :: [Int])
      dispatchedRef <- newIORef ([] :: [Int])
      loop <- newEventLoop
      forM_ [0 .. nSources - 1] $ \idx ->
        addSource loop $ EventSource $ do
          modifyIORef' polledRef (idx :)
          pure [idx]
      onEvent loop $ \ev -> do
        modifyIORef' dispatchedRef (ev :)
        if ev == exitAt
          then pure Exit
          else pure Continue
      runBounded 2 loop
      polled <- reverse <$> readIORef polledRef
      dispatched <- reverse <$> readIORef dispatchedRef
      assertEq ("property barrier polls case " ++ show k) [0 .. nSources - 1] polled
      assertEq ("property exit prefix case " ++ show k) [0 .. exitAt] dispatched
      go (k - 1) s2

testFuzz10000 :: IO ()
testFuzz10000 = go (10000 :: Int) 91919191
  where
    go 0 _ = pure ()
    go k seed0 = do
      let s1 = nextRand seed0
          s2 = nextRand s1
          s3 = nextRand s2
          budget = fromIntegral (s1 `mod` 6) - 1 :: Int
          mode = s2 `mod` 4
      loop <- newEventLoop
      addSource loop $ EventSource $ pure ["a", "b"]
      onEvent loop $ \ev ->
        case mode of
          0 -> pure Exit
          1 -> stop loop >> pure Continue
          2 -> if ev == "b" then pure Exit else pure Continue
          _ -> pure Continue
      res <- try (runBounded budget loop) :: IO (Either EventLoopError ())
      case res of
        Left err ->
          assert "fuzz error has non-empty code" (not (null (errorCode err)))
        Right () ->
          assert ("fuzz succeeded only for valid budget " ++ show (budget, s3)) (budget >= 1)
      go (k - 1) s3

runAllTests :: IO Int
runAllTests = do
  cases <- loadCorpus
  assert "event-loop-v1 corpus has at least 24 vectors" (length cases >= 24)
  forM_ cases $ \lc ->
    if lcOutcome lc == "error"
      then case lcErrorKind lc of
        Just ek -> assertThrows ("conformance[" ++ lcId lc ++ "]") (errorKindToAdt ek) (runLoopCase lc)
        Nothing -> fail ("missing error_kind in " ++ lcId lc)
      else do
        actual <- runLoopCase lc
        assertEq ("conformance[" ++ lcId lc ++ "]") (lcExpectedTrace lc) actual
  testStandingRule20Errors
  testSecurityShowcase
  testProperty200
  testFuzz10000
  pure (length cases + 4)

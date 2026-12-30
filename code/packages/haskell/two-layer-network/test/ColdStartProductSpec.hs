module Main (main) where

import System.Environment (getArgs)
import System.Exit (die)
import Text.Read (readMaybe)
import MultiplicationTraining (checkpointAt, holdoutPredictions, proof)

main :: IO ()
main = do
    args <- getArgs
    output <- case args of
        [] -> pure proof
        ["--checkpoint", argument]
            | Just step <- readMaybe argument -> pure (checkpointAt step)
        ["--predictions"] -> pure holdoutPredictions
        _ -> die "usage: two-layer-network-cold-start [--checkpoint STEP | --predictions]"
    either die putStrLn output

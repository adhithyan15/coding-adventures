-- | Standalone CLI runner for the TF01 @test-bootstrap-v1@ self-corpus
-- (TF01o section 8).  Supports @--seed \<u64\>@, @--sabotage always-pass@, and
-- @--nocapture@, printing TAP v14 to stdout and exiting 0 on pass, 1 on failure
-- or bail-out, and 2 on CLI usage errors.
module Main (main) where

import qualified Data.ByteString as B
import System.Directory (canonicalizePath, doesFileExist)
import System.Environment (getArgs)
import System.Exit (ExitCode (..), exitSuccess, exitWith)
import System.FilePath (takeDirectory, (</>))
import System.IO (hPutStrLn, stderr, stdout)

import CodingAdventures.TestBootstrap.L0.Harness (parseArgs, runMainWithArgs)
import CodingAdventures.TestBootstrap.L0.SelfCorpus (buildSelfCorpusSuite)
import CodingAdventures.TestBootstrap.Tfv (parseFile)

findCorpusTfv :: IO (Either String FilePath)
findCorpusTfv = do
  start <- canonicalizePath "."
  go (12 :: Int) start
  where
    go 0 _ = pure (Left "test-bootstrap-v1/cases.tfv not found")
    go n dir = do
      let candidate = dir </> "code" </> "specs" </> "fixtures" </> "test-bootstrap-v1" </> "cases.tfv"
      ok <- doesFileExist candidate
      if ok
        then pure (Right candidate)
        else
          let parent = takeDirectory dir
           in if parent == dir
                then pure (Left "test-bootstrap-v1/cases.tfv not found")
                else go (n - 1) parent

main :: IO ()
main = do
  args <- getArgs
  case parseArgs args of
    Left usageErr -> do
      hPutStrLn stderr usageErr
      exitWith (ExitFailure 2)
    Right _ -> do
      loc <- findCorpusTfv
      case loc of
        Left err -> do
          hPutStrLn stderr err
          exitWith (ExitFailure 1)
        Right path -> do
          raw <- B.readFile path
          case parseFile raw of
            Left err -> do
              hPutStrLn stderr ("failed to parse cases.tfv: " ++ err)
              exitWith (ExitFailure 1)
            Right recs -> do
              code <- runMainWithArgs stdout stderr args (buildSelfCorpusSuite recs)
              if code == 0 then exitSuccess else exitWith (ExitFailure code)

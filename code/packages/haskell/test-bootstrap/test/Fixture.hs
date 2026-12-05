-- | Finds and reads the committed pbt-v1 fixture by walking up from the working
-- directory to the repository root (never a copy).
module Fixture
  ( readCorpus
  , corpusPath
  , readTfv
  , readBootstrapTfv
  ) where

import qualified Data.ByteString as B
import System.Directory (canonicalizePath, doesFileExist)
import System.FilePath (takeDirectory, (</>))

-- | Walks up until @code/specs/fixtures/<suite>/<name>@ exists.
findSuiteFixture :: FilePath -> FilePath -> IO FilePath
findSuiteFixture suite name = canonicalizePath "." >>= go (12 :: Int)
  where
    go 0 _ = ioError (userError (suite ++ " fixture not found: " ++ name))
    go n dir = do
      let candidate = dir </> "code" </> "specs" </> "fixtures" </> suite </> name
      ok <- doesFileExist candidate
      if ok
        then pure candidate
        else
          let parent = takeDirectory dir
           in if parent == dir then ioError (userError (suite ++ " fixture not found: " ++ name)) else go (n - 1) parent

corpusPath :: IO FilePath
corpusPath = findSuiteFixture "pbt-v1" "cases.json"

readCorpus :: IO B.ByteString
readCorpus = corpusPath >>= B.readFile

readTfv :: IO B.ByteString
readTfv = findSuiteFixture "pbt-v1" "cases.tfv" >>= B.readFile

readBootstrapTfv :: IO B.ByteString
readBootstrapTfv = findSuiteFixture "test-bootstrap-v1" "cases.tfv" >>= B.readFile

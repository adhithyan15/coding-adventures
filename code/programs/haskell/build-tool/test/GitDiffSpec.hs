-- | Change detection must see path bytes exactly as git stores them
-- (issue #20999).
--
-- The repository is described as a @git fast-import@ stream. The odd paths are
-- C-quoted inside the stream, so they live only in git's object database and
-- never have to exist on disk (NTFS cannot hold a newline or a double quote).
--
-- > commit 1:  mover-src/src/moved.py
-- > commit 2:  + umlaut/src/<u-umlaut>.py
-- >            + newline/src/line<LF>break.py
-- >            + quoted/src/q"u\o.py
-- >            mover-src/src/moved.py  ->  mover-dst/src/moved.py
module GitDiffSpec (gitDiffSpec) where

import Control.Exception (bracket)
import Control.Monad (forM_)
import qualified Data.ByteString.Char8 as BS8
import qualified Data.Set as Set
import System.Directory
    ( createDirectoryIfMissing
    , getTemporaryDirectory
    , removePathForcibly
    )
import System.Exit (ExitCode(..))
import System.FilePath ((</>))
import System.IO (hClose)
import System.Process
    ( CreateProcess(cwd, std_in)
    , StdStream(CreatePipe)
    , createProcess
    , proc
    , waitForProcess
    )

import Test.Hspec

import BuildTool
import qualified DirectedGraph as DG

oddPathsStream :: String
oddPathsStream =
    unlines
        [ "commit refs/heads/main"
        , "committer t <t@example.invalid> 0 +0000"
        , "data 4"
        , "base"
        , "M 100644 inline code/packages/python/mover-src/src/moved.py"
        , "data 2"
        , "x"
        , ""
        , "commit refs/heads/main"
        , "committer t <t@example.invalid> 1 +0000"
        , "data 6"
        , "change"
        , "M 100644 inline \"code/packages/python/umlaut/src/\\303\\274.py\""
        , "data 2"
        , "x"
        , ""
        , "M 100644 inline \"code/packages/python/newline/src/line\\nbreak.py\""
        , "data 2"
        , "x"
        , ""
        , "M 100644 inline \"code/packages/python/quoted/src/q\\\"u\\\\o.py\""
        , "data 2"
        , "x"
        , ""
        , "D code/packages/python/mover-src/src/moved.py"
        , "M 100644 inline code/packages/python/mover-dst/src/moved.py"
        , "data 2"
        , "x"
        , ""
        ]

changedNames :: [String]
changedNames = ["umlaut", "newline", "quoted", "mover-src", "mover-dst"]

-- | Run git, optionally feeding bytes to its standard input.
git :: FilePath -> [String] -> Maybe String -> IO ()
git root arguments input = do
    (stdinHandle, _, _, processHandle) <-
        createProcess (proc "git" arguments){cwd = Just root, std_in = CreatePipe}
    forM_ stdinHandle $ \handle -> do
        -- Bytes, not text: no newline translation on Windows.
        forM_ input (BS8.hPut handle . BS8.pack)
        hClose handle
    exitCode <- waitForProcess processHandle
    exitCode `shouldBe` ExitSuccess

withOddPathsRepo :: (FilePath -> IO a) -> IO a
withOddPathsRepo = bracket create removePathForcibly
  where
    create = do
        temporary <- getTemporaryDirectory
        let root = temporary </> "build-tool-haskell-odd-paths"
        removePathForcibly root
        createDirectoryIfMissing True root
        git root ["init", "-q"] Nothing
        git root ["symbolic-ref", "HEAD", "refs/heads/main"] Nothing
        -- Let git store names Windows could not check out.
        git root ["config", "core.protectNTFS", "false"] Nothing
        -- Git's default, pinned so a developer's config cannot hide the bug.
        git root ["config", "core.quotePath", "true"] Nothing
        git root ["fast-import", "--quiet"] (Just oddPathsStream)
        -- Files named like the revisions must not make git refuse to answer.
        forM_ ["HEAD~1", "HEAD~1...HEAD", "HEAD~1..HEAD"] $ \decoy ->
            writeFile (root </> decoy) ""
        pure root

gitDiffSpec :: Spec
gitDiffSpec =
    describe "git change detection" $ do
        it "selects the packages that own unusual and renamed paths" $
            withOddPathsRepo $ \root -> do
                let names = "untouched" : changedNames
                    package name =
                        let path = root </> "code" </> "packages" </> "python" </> name
                         in Package name path (path </> "BUILD") [] "python"
                    graph = foldr DG.addNode DG.empty names

                affected <- detectAffectedPackages root "HEAD~1" (map package names) graph

                affected `shouldBe` Just (Set.fromList changedNames)

        it "reports an unknown base as unavailable" $
            withOddPathsRepo $ \root -> do
                affected <- detectAffectedPackages root "no-such-ref" [] DG.empty

                affected `shouldBe` Nothing

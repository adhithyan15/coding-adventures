module BuildTool
    ( BuildResult(..)
    , Config(..)
    , DependencySelfEdgeError(..)
    , MetadataEncodingError(..)
    , OrphanBuildFile(..)
    , OrphanDiagnostic(..)
    , OrphanDiagnosticDetails(..)
    , OrphanExemption(..)
    , OrphanManifest(..)
    , OrphanSnapshot(..)
    , OrphanValidationResult(..)
    , Package(..)
    , ParsedArgs(..)
    , TrackedArtifactDiagnostic(..)
    , TrackedArtifactDiagnosticDetails(..)
    , TrackedArtifactEntry(..)
    , defaultConfig
    , detectAffectedPackages
    , discoverPackages
    , findRepoRoot
    , hashPackage
    , hashSourceSnapshot
    , inferLanguage
    , parseArgs
    , renderDependencySelfEdgeError
    , renderMetadataEncodingError
    , resolveDependencies
    , rustDependencyTokens
    , runWithArgs
    , trackedArtifactUnicodeVersion
    , validateOrphanCrateSnapshot
    , validateTrackedArtifactSnapshot
    ) where

import Control.Exception (Exception, IOException, catch, evaluate, throwIO)
import Control.Monad (filterM, foldM, forM, when)
import Data.Aeson (Value(..), eitherDecodeStrict')
import Data.Bits (shiftR)
import qualified Data.Aeson.Key as Key
import qualified Data.Aeson.KeyMap as KeyMap
import qualified Data.ByteString as BS
import Data.Char (isAlpha, isAlphaNum, isAsciiLower, isAsciiUpper, isSpace, ord, toLower)
import Data.List (foldl', intercalate, isInfixOf, isPrefixOf, nub, sort, sortOn, tails)
import qualified Data.Map.Strict as Map
import Data.Map.Strict (Map)
import Data.Maybe (fromMaybe, isJust, listToMaybe, mapMaybe, maybeToList)
import qualified Data.Set as Set
import Data.Set (Set)
import qualified Data.Text as Text
import qualified Data.Text.Encoding as TextEncoding
import Data.Text.Encoding.Error (lenientDecode)
import Data.Time.Clock (UTCTime, diffUTCTime, getCurrentTime)
import Data.Time.Format (defaultTimeLocale, formatTime)
import Data.Word (Word64)
import qualified DirectedGraph as DG
import GHC.Conc (getNumCapabilities)
import qualified GHC.Foreign
import GHC.IO.Encoding (getFileSystemEncoding)
import Numeric (showHex)
import System.Directory
    ( canonicalizePath
    , createDirectoryIfMissing
    , doesDirectoryExist
    , doesFileExist
    , getFileSize
    , getModificationTime
    , getCurrentDirectory
    , listDirectory
    , pathIsSymbolicLink
    )
import System.Exit (ExitCode(..))
import System.FilePath
    ( (</>)
    , addTrailingPathSeparator
    , isAbsolute
    , isPathSeparator
    , joinPath
    , makeRelative
    , normalise
    , pathSeparator
    , splitDirectories
    , takeDirectory
    , takeExtension
    , takeFileName
    )
import System.IO (Handle, IOMode(ReadMode), hFileSize, hPutStrLn, stderr, withBinaryFile)
import qualified System.Info as SystemInfo
import System.Process
    ( CreateProcess(cwd, std_out)
    , StdStream(CreatePipe)
    , createProcess
    , proc
    , readCreateProcessWithExitCode
    , waitForProcess
    )
import Text.Read (readMaybe)
import LanguageSourceInputRegistry
    ( LanguageRegistry(registryLanguages)
    , LanguageRule(ruleLanguage)
    , generatedDirectoryComponents
    , languageSourceInputRegistry
    , registeredPackageExactRoot
    , selectLanguageSourceInput
    )
import Sha256 (Sha256Context, sha256FinalizeHex, sha256Init, sha256Update)
import qualified TrackedArtifactUnicode17 as TrackedUnicode

versionString :: String
versionString = "0.2.0"

data Config = Config
    { configRoot :: Maybe FilePath
    , configDiffBase :: String
    , configForce :: Bool
    , configDryRun :: Bool
    , configJobs :: Maybe Int
    , configLanguage :: String
    , configCacheFile :: FilePath
    , configEmitPlan :: Bool
    , configPlanFile :: FilePath
    , configValidateBuildFiles :: Bool
    }
    deriving (Eq, Show)

data ParsedArgs
    = ParsedHelp
    | ParsedVersion
    | ParsedRun Config
    deriving (Eq, Show)

data MetadataEncodingError = MetadataEncodingError
    { metadataErrorCode :: String
    , metadataErrorPackage :: String
    , metadataErrorManifest :: FilePath
    , metadataErrorEncoding :: String
    }
    deriving (Eq)

instance Show MetadataEncodingError where
    show = renderMetadataEncodingError

instance Exception MetadataEncodingError

-- | A package whose own manifest resolves the package itself as a
-- dependency. The conformance contract rejects it as @DEPENDENCY_SELF_EDGE@
-- (never dropped, never drawn); the manifest path is repository-relative so
-- the diagnostic does not disclose the checkout root.
data DependencySelfEdgeError = DependencySelfEdgeError
    { selfEdgeErrorCode :: String
    , selfEdgeErrorPackage :: String
    , selfEdgeErrorManifest :: FilePath
    , selfEdgeErrorDependency :: String
    }
    deriving (Eq)

instance Show DependencySelfEdgeError where
    show = renderDependencySelfEdgeError

instance Exception DependencySelfEdgeError

newtype PackageHashError = PackageHashError String
    deriving (Eq)

instance Show PackageHashError where
    show (PackageHashError packageIdentity) =
        "HASH_PACKAGE_FAILED: package=" ++ jsonAsciiString packageIdentity

instance Exception PackageHashError

data TrackedArtifactEntry = TrackedArtifactEntry
    { trackedEntryOrdinal :: Int
    , trackedEntryPath :: String
    , trackedEntryKind :: String
    }
    deriving (Eq, Show)

data TrackedArtifactDiagnosticDetails = TrackedArtifactDiagnosticDetails
    { trackedDiagnosticOrdinal :: Int
    , trackedDiagnosticEntryKind :: String
    , trackedDiagnosticProblem :: Maybe String
    }
    deriving (Eq, Show)

data TrackedArtifactDiagnostic = TrackedArtifactDiagnostic
    { trackedDiagnosticCode :: String
    , trackedDiagnosticSeverity :: String
    , trackedDiagnosticPath :: String
    , trackedDiagnosticDetails :: TrackedArtifactDiagnosticDetails
    }
    deriving (Eq, Show)

data OrphanManifest = OrphanManifest
    { orphanManifestPath :: String
    , orphanManifestKind :: String
    }
    deriving (Eq, Show)

data OrphanBuildFile = OrphanBuildFile
    { orphanBuildFilePath :: String
    , orphanBuildFileState :: String
    }
    deriving (Eq, Show)

data OrphanExemption = OrphanExemption
    { orphanExemptionLine :: Int
    , orphanExemptionKind :: String
    , orphanExemptionPath :: String
    , orphanExemptionReason :: Maybe String
    }
    deriving (Eq, Show)

data OrphanSnapshot = OrphanSnapshot
    { orphanSnapshotDirectories :: [String]
    , orphanSnapshotManifests :: [OrphanManifest]
    , orphanSnapshotBuildFiles :: [OrphanBuildFile]
    , orphanSnapshotExemptions :: [OrphanExemption]
    }
    deriving (Eq, Show)

data OrphanDiagnosticDetails
    = OrphanCrateDiagnosticDetails
        { orphanDetailBuildPath :: Maybe String
        , orphanDetailManifestKind :: String
        }
    | OrphanInvalidExemptionDetails
        { orphanInvalidLine :: Int
        , orphanInvalidProblem :: String
        }
    | OrphanStaleExemptionDetails
        { orphanStaleEntryPath :: String
        , orphanStaleKind :: String
        , orphanStaleLine :: Int
        , orphanStaleProblem :: String
        }
    deriving (Eq, Show)

data OrphanDiagnostic = OrphanDiagnostic
    { orphanDiagnosticCode :: String
    , orphanDiagnosticSeverity :: String
    , orphanDiagnosticPath :: String
    , orphanDiagnosticDetails :: OrphanDiagnosticDetails
    }
    deriving (Eq, Show)

data OrphanValidationResult = OrphanValidationResult
    { orphanResultValid :: Bool
    , orphanResultDiagnosticCodes :: [String]
    , orphanResultPendingExemptionCount :: Int
    , orphanResultDiagnostics :: [OrphanDiagnostic]
    }
    deriving (Eq, Show)

trackedArtifactUnicodeVersion :: String
trackedArtifactUnicodeVersion = TrackedUnicode.unicodeVersion

trackedArtifactComponentIdentity :: String
trackedArtifactComponentIdentity = "node_modules"

trackedArtifactRedactedPath :: String
trackedArtifactRedactedPath = "repository"

windowsReservedBasenames :: Set String
windowsReservedBasenames =
    Set.fromList
        ( ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$", "CLOCK$"]
            ++ [prefix ++ suffix | prefix <- ["COM", "LPT"], suffix <- map show [1 :: Int .. 9]]
            ++ [prefix ++ suffix | prefix <- ["COM", "LPT"], suffix <- ["¹", "²", "³"]]
        )

validateTrackedArtifactSnapshot
    :: String
    -> [TrackedArtifactEntry]
    -> Either String [TrackedArtifactDiagnostic]
validateTrackedArtifactSnapshot unicodeVersion entries
    | unicodeVersion /= trackedArtifactUnicodeVersion =
        Left
            ( "tracked artifact Unicode version must be "
                ++ trackedArtifactUnicodeVersion
            )
    | otherwise = Right (sortOn trackedArtifactDiagnosticSortKey (mapMaybe validate entries))
  where
    validate entry =
        case normalizeTrackedArtifactPath (trackedEntryPath entry) of
            Left problem ->
                Just
                    TrackedArtifactDiagnostic
                        { trackedDiagnosticCode = "TRACKED_ARTIFACT_PATH_INVALID"
                        , trackedDiagnosticSeverity = "error"
                        , trackedDiagnosticPath = trackedArtifactRedactedPath
                        , trackedDiagnosticDetails = details entry (Just problem)
                        }
            Right normalizedPath
                | any
                    ((== trackedArtifactComponentIdentity) . TrackedUnicode.nfkcCasefold)
                    (splitTrackedPath normalizedPath) ->
                    Just
                        TrackedArtifactDiagnostic
                            { trackedDiagnosticCode = "TRACKED_ARTIFACT_FORBIDDEN"
                            , trackedDiagnosticSeverity = "error"
                            , trackedDiagnosticPath = normalizedPath
                            , trackedDiagnosticDetails = details entry Nothing
                            }
                | otherwise -> Nothing
    details entry problem =
        TrackedArtifactDiagnosticDetails
            { trackedDiagnosticOrdinal = trackedEntryOrdinal entry
            , trackedDiagnosticEntryKind = trackedEntryKind entry
            , trackedDiagnosticProblem = problem
            }

normalizeTrackedArtifactPath :: String -> Either String String
normalizeTrackedArtifactPath path
    | null path = Left "EMPTY"
    | not (null (drop 512 path)) = Left "TOO_LONG"
    | TrackedUnicode.nfc normalized /= normalized = Left "NON_NFC"
    | head normalized == '/' = Left "ABSOLUTE"
    | driveQualified normalized = Left "DRIVE_QUALIFIED"
    | any null segments = Left "EMPTY_SEGMENT"
    | any unsafeTrackedArtifactCharacter normalized = Left "UNSAFE_CHARACTER"
    | otherwise =
        case listToMaybe (mapMaybe trackedArtifactSegmentProblem segments) of
            Just problem -> Left problem
            Nothing -> Right normalized
  where
    normalized = map (\character -> if character == '\\' then '/' else character) path
    segments = splitTrackedPath normalized

driveQualified :: String -> Bool
driveQualified (drive : ':' : _) = asciiAlpha drive
driveQualified _ = False

asciiAlpha :: Char -> Bool
asciiAlpha character =
    isAsciiUpper character || isAsciiLower character

unsafeTrackedArtifactCharacter :: Char -> Bool
unsafeTrackedArtifactCharacter character =
    ord character < 0x20 || character `elem` ("<>:\"|?*" :: String)

trackedArtifactSegmentProblem :: String -> Maybe String
trackedArtifactSegmentProblem segment
    | segment == "." || segment == ".." = Just "DOT_SEGMENT"
    | last segment == '.' || last segment == ' ' = Just "TRAILING_DOT_OR_SPACE"
    | Set.member (TrackedUnicode.fullUppercase (takeWhile (/= '.') segment)) windowsReservedBasenames =
        Just "RESERVED_BASENAME"
    | otherwise = Nothing

splitTrackedPath :: String -> [String]
splitTrackedPath value =
    case break (== '/') value of
        (segment, []) -> [segment]
        (segment, _ : rest) -> segment : splitTrackedPath rest

trackedArtifactDiagnosticSortKey
    :: TrackedArtifactDiagnostic
    -> (String, String, String)
trackedArtifactDiagnosticSortKey diagnostic =
    ( trackedDiagnosticCode diagnostic
    , trackedDiagnosticPath diagnostic
    , intercalate
        "\0"
        [ trackedDiagnosticEntryKind details
        , show (trackedDiagnosticOrdinal details)
        , fromMaybe "" (trackedDiagnosticProblem details)
        ]
    )
  where
    details = trackedDiagnosticDetails diagnostic

orphanScanRoot :: String
orphanScanRoot = "code"

orphanLedgerPath :: String
orphanLedgerPath = "code/BUILD-EXEMPTIONS"

orphanBuildRanks :: Map String Int
orphanBuildRanks =
    Map.fromList
        ( zip
            ["BUILD", "BUILD_windows", "BUILD_mac", "BUILD_linux", "BUILD_mac_and_linux"]
            [0 ..]
        )

orphanSkipComponents :: Set String
orphanSkipComponents =
    Set.fromList
        [ ".git"
        , "target"
        , "node_modules"
        , "vendor"
        , ".venv"
        , "_build"
        , "deps"
        , ".build"
        , "dist-newstyle"
        , ".cargo"
        ]

pythonBlankCodepoints :: Set Int
pythonBlankCodepoints =
    Set.fromList
        ( [0x0009 .. 0x000D]
            ++ [0x001C .. 0x0020]
            ++ [0x0085, 0x00A0, 0x1680]
            ++ [0x2000 .. 0x200A]
            ++ [0x2028, 0x2029, 0x202F, 0x205F, 0x3000]
        )

-- Validate a caller-supplied Cargo/BUILD/ledger snapshot without consulting
-- the checkout, Git, processes, environment, network, credentials, or links.
validateOrphanCrateSnapshot :: OrphanSnapshot -> OrphanValidationResult
validateOrphanCrateSnapshot snapshot =
    OrphanValidationResult
        { orphanResultValid = null diagnostics
        , orphanResultDiagnosticCodes = sort (nub (map orphanDiagnosticCode diagnostics))
        , orphanResultPendingExemptionCount = pendingCount
        , orphanResultDiagnostics = diagnostics
        }
  where
    manifests =
        filter
            (not . orphanArtifactPath . orphanManifestPath)
            (orphanSnapshotManifests snapshot)
    directorySet = Set.fromList (orphanSnapshotDirectories snapshot)
    manifestPathSet = Set.fromList (map orphanManifestPath manifests)
    buildFiles = orphanSnapshotBuildFiles snapshot
    coverageFor manifest =
        coveringOrphanBuild "runnable" (orphanManifestPath manifest) buildFiles
    emptyBuildFor manifest =
        coveringOrphanBuild "empty" (orphanManifestPath manifest) buildFiles
    (invalidDiagnostics, validExemptions) =
        validateOrphanExemptions (orphanSnapshotExemptions snapshot)
    (staleDiagnostics, activePaths, pendingCount) =
        activateOrphanExemptions
            directorySet
            manifestPathSet
            (\path -> coveringOrphanBuild "runnable" path buildFiles)
            validExemptions
    manifestDiagnostics = mapMaybe manifestDiagnostic manifests
    manifestDiagnostic manifest
        | isJust (coverageFor manifest) = Nothing
        | Set.member (orphanManifestPath manifest) activePaths = Nothing
        | otherwise =
            case emptyBuildFor manifest of
                Just buildFile ->
                    Just
                        OrphanDiagnostic
                            { orphanDiagnosticCode = "ORPHAN_CRATE_EMPTY_BUILD"
                            , orphanDiagnosticSeverity = "error"
                            , orphanDiagnosticPath = orphanManifestPath manifest
                            , orphanDiagnosticDetails =
                                OrphanCrateDiagnosticDetails
                                    (Just (orphanBuildFilePath buildFile))
                                    (orphanManifestKind manifest)
                            }
                Nothing ->
                    Just
                        OrphanDiagnostic
                            { orphanDiagnosticCode = "ORPHAN_CRATE_UNLISTED"
                            , orphanDiagnosticSeverity = "error"
                            , orphanDiagnosticPath = orphanManifestPath manifest
                            , orphanDiagnosticDetails =
                                OrphanCrateDiagnosticDetails
                                    Nothing
                                    (orphanManifestKind manifest)
                            }
    diagnostics =
        sortOn orphanDiagnosticSortKey
            (invalidDiagnostics ++ staleDiagnostics ++ manifestDiagnostics)

validateOrphanExemptions
    :: [OrphanExemption]
    -> ([OrphanDiagnostic], [OrphanExemption])
validateOrphanExemptions = go Set.empty [] []
  where
    go _ diagnostics valid [] = (reverse diagnostics, reverse valid)
    go seen diagnostics valid (exemption : remaining) =
        let path = orphanExemptionPath exemption
            portable = portableOrphanPath path
            identity =
                if portable
                    then Just (TrackedUnicode.casefold (TrackedUnicode.nfc path))
                    else Nothing
            duplicate = maybe False (`Set.member` seen) identity
            nextSeen = maybe seen (`Set.insert` seen) identity
            pathProblem
                | not portable = Just "PATH_UNSAFE"
                | not (underOrphanScanRoot path) = Just "PATH_OUTSIDE_SCAN"
                | orphanArtifactPath path = Just "PATH_ARTIFACT"
                | otherwise = Nothing
            problem
                | orphanExemptionKind exemption `notElem` ["EXCLUDED", "PENDING"] =
                    Just "UNKNOWN_KIND"
                | not (validOrphanReason (orphanExemptionReason exemption)) =
                    Just "REASON_MISSING"
                | duplicate = Just "DUPLICATE_PATH"
                | otherwise = pathProblem
         in case problem of
                Just invalidProblem ->
                    go
                        nextSeen
                        ( invalidExemptionDiagnostic
                            (orphanExemptionLine exemption)
                            invalidProblem
                            : diagnostics
                        )
                        valid
                        remaining
                Nothing -> go nextSeen diagnostics (exemption : valid) remaining

activateOrphanExemptions
    :: Set String
    -> Set String
    -> (String -> Maybe OrphanBuildFile)
    -> [OrphanExemption]
    -> ([OrphanDiagnostic], Set String, Int)
activateOrphanExemptions directories manifests coverageFor = go [] Set.empty 0
  where
    go diagnostics active pending [] = (reverse diagnostics, active, pending)
    go diagnostics active pending (exemption : remaining) =
        let path = orphanExemptionPath exemption
            staleProblem
                | not (Set.member path directories) = Just "MISSING_DIRECTORY"
                | not (Set.member path manifests) = Just "NO_MANIFEST"
                | isJust (coverageFor path) = Just "COVERED"
                | otherwise = Nothing
         in case staleProblem of
                Just problem ->
                    go
                        ( staleExemptionDiagnostic exemption problem
                            : diagnostics
                        )
                        active
                        pending
                        remaining
                Nothing ->
                    go
                        diagnostics
                        (Set.insert path active)
                        ( pending
                            + if orphanExemptionKind exemption == "PENDING"
                                then 1
                                else 0
                        )
                        remaining

invalidExemptionDiagnostic :: Int -> String -> OrphanDiagnostic
invalidExemptionDiagnostic line problem =
    OrphanDiagnostic
        { orphanDiagnosticCode = "ORPHAN_EXEMPTION_INVALID"
        , orphanDiagnosticSeverity = "error"
        , orphanDiagnosticPath = orphanLedgerPath
        , orphanDiagnosticDetails = OrphanInvalidExemptionDetails line problem
        }

staleExemptionDiagnostic :: OrphanExemption -> String -> OrphanDiagnostic
staleExemptionDiagnostic exemption problem =
    OrphanDiagnostic
        { orphanDiagnosticCode = "ORPHAN_EXEMPTION_STALE"
        , orphanDiagnosticSeverity = "error"
        , orphanDiagnosticPath = orphanLedgerPath
        , orphanDiagnosticDetails =
            OrphanStaleExemptionDetails
                (orphanExemptionPath exemption)
                (orphanExemptionKind exemption)
                (orphanExemptionLine exemption)
                problem
        }

coveringOrphanBuild
    :: String
    -> String
    -> [OrphanBuildFile]
    -> Maybe OrphanBuildFile
coveringOrphanBuild wantedState manifestPath buildFiles =
    listToMaybe (sortOn candidateKey candidates)
  where
    candidates =
        [ buildFile
        | buildFile <- buildFiles
        , orphanBuildFileState buildFile == wantedState
        , Just (parent, name) <- [splitOrphanBuildPath (orphanBuildFilePath buildFile)]
        , Map.member name orphanBuildRanks
        , underOrphanScanRoot parent
        , manifestPath == parent || (parent ++ "/") `isPrefixOf` manifestPath
        ]
    candidateKey buildFile =
        case splitOrphanBuildPath (orphanBuildFilePath buildFile) of
            Just (parent, name) ->
                ( negate (orphanPathDepth parent)
                , fromMaybe (length orphanBuildRanks) (Map.lookup name orphanBuildRanks)
                , orphanBuildFilePath buildFile
                )
            Nothing -> (0, length orphanBuildRanks, orphanBuildFilePath buildFile)

splitOrphanBuildPath :: String -> Maybe (String, String)
splitOrphanBuildPath path =
    case break (== '/') (reverse path) of
        (_, []) -> Nothing
        (reversedName, _ : reversedParent) ->
            Just (reverse reversedParent, reverse reversedName)

portableOrphanPath :: String -> Bool
portableOrphanPath path =
    not (null path)
        && null (drop 512 path)
        && validUnicodeScalarText path
        && TrackedUnicode.nfc path == path
        && head path /= '/'
        && not (driveQualified path)
        && '\\' `notElem` path
        && "//" `notElemIn` path
        && not (any unsafeTrackedArtifactCharacter path)
        && all portableComponent (splitTrackedPath path)
  where
    portableComponent component =
        not (null component)
            && component `notElem` [".", ".."]
            && last component `notElem` ['.', ' ']
            && not
                ( Set.member
                    (TrackedUnicode.fullUppercase (takeWhile (/= '.') component))
                    windowsReservedBasenames
                )

notElemIn :: Eq a => [a] -> [a] -> Bool
notElemIn needle haystack = not (needle `isInfixOf` haystack)

validOrphanReason :: Maybe String -> Bool
validOrphanReason Nothing = False
validOrphanReason (Just reason) =
    null (drop 4096 reason)
        && validUnicodeScalarText reason
        && not (all (\character -> Set.member (ord character) pythonBlankCodepoints) reason)

validUnicodeScalarText :: String -> Bool
validUnicodeScalarText =
    all
        (\character ->
            let scalar = ord character
             in scalar < 0xD800 || scalar > 0xDFFF
        )

underOrphanScanRoot :: String -> Bool
underOrphanScanRoot path =
    path == orphanScanRoot || (orphanScanRoot ++ "/") `isPrefixOf` path

orphanArtifactPath :: String -> Bool
orphanArtifactPath = any (`Set.member` orphanSkipComponents) . splitTrackedPath

orphanPathDepth :: String -> Int
orphanPathDepth = length . splitTrackedPath

orphanDiagnosticSortKey :: OrphanDiagnostic -> (String, String, String)
orphanDiagnosticSortKey diagnostic =
    ( orphanDiagnosticCode diagnostic
    , orphanDiagnosticPath diagnostic
    , canonicalOrphanDetails (orphanDiagnosticDetails diagnostic)
    )

canonicalOrphanDetails :: OrphanDiagnosticDetails -> String
canonicalOrphanDetails details =
    case details of
        OrphanCrateDiagnosticDetails maybeBuildPath manifestKind ->
            "{"
                ++ maybe
                    ""
                    (\buildPath -> "\"build_path\":" ++ jsonAsciiString buildPath ++ ",")
                    maybeBuildPath
                ++ "\"manifest_kind\":"
                ++ jsonAsciiString manifestKind
                ++ "}"
        OrphanInvalidExemptionDetails line problem ->
            "{\"line\":"
                ++ show line
                ++ ",\"problem\":"
                ++ jsonAsciiString problem
                ++ "}"
        OrphanStaleExemptionDetails entryPath kind line problem ->
            "{\"entry_path\":"
                ++ jsonAsciiString entryPath
                ++ ",\"kind\":"
                ++ jsonAsciiString kind
                ++ ",\"line\":"
                ++ show line
                ++ ",\"problem\":"
                ++ jsonAsciiString problem
                ++ "}"

jsonAsciiString :: String -> String
jsonAsciiString value = "\"" ++ concatMap escape value ++ "\""
  where
    escape character =
        case character of
            '\"' -> "\\\""
            '\\' -> "\\\\"
            '\b' -> "\\b"
            '\f' -> "\\f"
            '\n' -> "\\n"
            '\r' -> "\\r"
            '\t' -> "\\t"
            _
                | scalar < 0x20 -> unicodeEscape scalar
                | scalar < 0x7F -> [character]
                | scalar <= 0xFFFF -> unicodeEscape scalar
                | otherwise ->
                    let adjusted = scalar - 0x10000
                        high = 0xD800 + adjusted `div` 0x400
                        low = 0xDC00 + adjusted `mod` 0x400
                     in unicodeEscape high ++ unicodeEscape low
              where
                scalar = ord character
    unicodeEscape scalar = "\\u" ++ padHex 4 scalar
    padHex width scalar =
        let encoded = showHex scalar ""
         in replicate (width - length encoded) '0' ++ encoded

renderMetadataEncodingError :: MetadataEncodingError -> String
renderMetadataEncodingError metadataError =
    intercalate
        " "
        [ metadataErrorCode metadataError ++ ":"
        , "package=" ++ metadataErrorPackage metadataError
        , "manifest=" ++ metadataErrorManifest metadataError
        , "encoding=" ++ metadataErrorEncoding metadataError
        ]

renderDependencySelfEdgeError :: DependencySelfEdgeError -> String
renderDependencySelfEdgeError selfEdgeError =
    intercalate
        " "
        [ selfEdgeErrorCode selfEdgeError ++ ":"
        , "package=" ++ selfEdgeErrorPackage selfEdgeError
        , "manifest=" ++ selfEdgeErrorManifest selfEdgeError
        , "dependency=" ++ selfEdgeErrorDependency selfEdgeError
        ]

data Package = Package
    { packageName :: String
    , packagePath :: FilePath
    , packageBuildFile :: FilePath
    , packageBuildCommands :: [String]
    , packageLanguage :: String
    }
    deriving (Eq, Show)

data BuildResult = BuildResult
    { resultPackageName :: String
    , resultStatus :: String
    , resultDurationSeconds :: Double
    , resultStdout :: String
    , resultStderr :: String
    , resultReturnCode :: Int
    }
    deriving (Eq, Read, Show)

data CacheEntry = CacheEntry
    { cachePackageHash :: String
    , cacheDependencyHash :: String
    }
    deriving (Eq, Read, Show)

newtype BuildCache = BuildCache
    { cacheEntries :: Map String CacheEntry
    }
    deriving (Eq, Read, Show)

data PlanItem = PlanItem
    { planPackageName :: String
    , planLanguage :: String
    , planPath :: FilePath
    , planBuildFile :: FilePath
    , planCommands :: [String]
    , planReason :: String
    }
    deriving (Eq, Read, Show)

data PlanDocument = PlanDocument
    { planGeneratedAt :: String
    , planRepoRoot :: FilePath
    , planPackages :: [PlanItem]
    }
    deriving (Eq, Read, Show)

defaultConfig :: Config
defaultConfig =
    Config
        { configRoot = Nothing
        , configDiffBase = "origin/main"
        , configForce = False
        , configDryRun = False
        , configJobs = Nothing
        , configLanguage = "all"
        , configCacheFile = ".build-cache.json"
        , configEmitPlan = False
        , configPlanFile = "build-plan.json"
        , configValidateBuildFiles = False
        }

usageText :: String
usageText =
    unlines
        [ "build-tool -- Incremental, dependency-aware monorepo build runner"
        , ""
        , "USAGE:"
        , "    build-tool [OPTIONS]"
        , ""
        , "OPTIONS:"
        , "        --root <PATH>              Repo root (auto-detects .git if omitted)"
        , "        --diff-base <REF>          Git ref for change detection (default: origin/main)"
        , "        --force                    Rebuild everything regardless of cache"
        , "        --dry-run                  Show what would build without executing"
        , "        --jobs <N>                 Max parallel jobs per dependency level"
        , "        --language <LANG>          Filter to a single language or all"
        , "        --cache-file <PATH>        Cache file path (default: .build-cache.json)"
        , "        --emit-plan                Emit a JSON build plan"
        , "        --plan-file <PATH>         Plan file path (default: build-plan.json)"
        , "        --validate-build-files     Fail fast on empty BUILD files or unknown languages"
        , "    -h, --help                     Show this help"
        , "    -V, --version                  Show version"
        ]

parseArgs :: [String] -> Either String ParsedArgs
parseArgs = go defaultConfig
  where
    go cfg [] = Right (ParsedRun cfg)
    go _ ["--root"] = Left "--root requires a value"
    go _ ["--diff-base"] = Left "--diff-base requires a value"
    go _ ["--jobs"] = Left "--jobs requires a value"
    go _ ["--language"] = Left "--language requires a value"
    go _ ["--cache-file"] = Left "--cache-file requires a value"
    go _ ["--plan-file"] = Left "--plan-file requires a value"
    go _ ("-h" : _) = Right ParsedHelp
    go _ ("--help" : _) = Right ParsedHelp
    go _ ("-V" : _) = Right ParsedVersion
    go _ ("--version" : _) = Right ParsedVersion
    go cfg ("--root" : value : rest) = go cfg{configRoot = Just value} rest
    go cfg ("--diff-base" : value : rest) = go cfg{configDiffBase = value} rest
    go cfg ("--force" : rest) = go cfg{configForce = True} rest
    go cfg ("--dry-run" : rest) = go cfg{configDryRun = True} rest
    go cfg ("--jobs" : value : rest) =
        case reads value of
            [(jobs, "")] | jobs > 0 -> go cfg{configJobs = Just jobs} rest
            _ -> Left ("invalid value for --jobs: " ++ value)
    go cfg ("--language" : value : rest) =
        go cfg{configLanguage = map toLower value} rest
    go cfg ("--cache-file" : value : rest) = go cfg{configCacheFile = value} rest
    go cfg ("--emit-plan" : rest) = go cfg{configEmitPlan = True} rest
    go cfg ("--plan-file" : value : rest) = go cfg{configPlanFile = value} rest
    go cfg ("--validate-build-files" : rest) =
        go cfg{configValidateBuildFiles = True} rest
    go _ [flag]
        | "--" `isPrefixOf` flag = Left ("unknown flag: " ++ flag)
    go _ (flag : _)
        | "--" `isPrefixOf` flag = Left ("unknown flag: " ++ flag)
    go _ (value : _)
        = Left ("unexpected positional argument: " ++ value)

runWithArgs :: [String] -> IO Int
runWithArgs rawArgs =
    case parseArgs rawArgs of
        Left err -> do
            putStrLn err
            putStrLn ""
            putStrLn usageText
            pure 1
        Right ParsedHelp -> do
            putStrLn usageText
            pure 0
        Right ParsedVersion -> do
            putStrLn versionString
            pure 0
        Right (ParsedRun cfg) ->
            ((runBuild cfg `catch` handleMetadataEncodingError)
                `catch` handleDependencySelfEdgeError)
                `catch` handlePackageHashError

handleMetadataEncodingError :: MetadataEncodingError -> IO Int
handleMetadataEncodingError metadataError = do
    hPutStrLn stderr (renderMetadataEncodingError metadataError)
    pure 2

handleDependencySelfEdgeError :: DependencySelfEdgeError -> IO Int
handleDependencySelfEdgeError selfEdgeError = do
    hPutStrLn stderr (renderDependencySelfEdgeError selfEdgeError)
    pure 2

handlePackageHashError :: PackageHashError -> IO Int
handlePackageHashError packageHashError = do
    hPutStrLn stderr (show packageHashError)
    pure 2

runBuild :: Config -> IO Int
runBuild cfg = do
    repoRootResult <- resolveRepoRoot cfg
    case repoRootResult of
        Left err -> do
            putStrLn err
            pure 1
        Right repoRoot -> do
            let codeRoot = repoRoot </> "code"
            codeRootExists <- doesDirectoryExist codeRoot
            if not codeRootExists
                then do
                    putStrLn ("code directory not found at " ++ codeRoot)
                    pure 1
                else do
                    packages <- discoverPackages codeRoot
                    let filteredPackages = filterByLanguage (configLanguage cfg) packages
                    validationErrors <-
                        if configValidateBuildFiles cfg
                            then validatePackages filteredPackages
                            else pure []
                    if not (null validationErrors)
                        then do
                            mapM_ putStrLn validationErrors
                            pure 1
                        else do
                            graph <- resolveDependencies filteredPackages
                            packageHashes <- hashPackages filteredPackages
                            let dependencyHashes =
                                    Map.fromList
                                        [ (packageName pkg, hashDependencyClosure graph packageHashes (packageName pkg))
                                        | pkg <- filteredPackages
                                        ]
                            let cachePath = absolutizeWithin repoRoot (configCacheFile cfg)
                            cache <- loadCache cachePath
                            affectedSet <- detectAffectedPackages repoRoot (configDiffBase cfg) filteredPackages graph
                            timestamp <- currentTimestamp
                            when (configEmitPlan cfg) $
                                writePlan
                                    (absolutizeWithin repoRoot (configPlanFile cfg))
                                    timestamp
                                    repoRoot
                                    filteredPackages
                                    cache
                                    packageHashes
                                    dependencyHashes
                                    graph
                                    cfg
                                    affectedSet
                            results <-
                                executeBuilds
                                    filteredPackages
                                    graph
                                    cache
                                    packageHashes
                                    dependencyHashes
                                    cfg
                                    affectedSet
                            let updatedCache =
                                    foldl
                                        (\acc result ->
                                            if resultStatus result == "built"
                                                then
                                                    putCacheEntry
                                                        acc
                                                        (resultPackageName result)
                                                        (Map.findWithDefault "" (resultPackageName result) packageHashes)
                                                        (Map.findWithDefault "" (resultPackageName result) dependencyHashes)
                                                else acc
                                        )
                                        cache
                                        results
                            saveCache cachePath updatedCache
                            renderResults results
                            pure $
                                if any (\result -> resultStatus result == "failed") results
                                    then 1
                                    else 0

resolveRepoRoot :: Config -> IO (Either String FilePath)
resolveRepoRoot cfg =
    case configRoot cfg of
        Just root -> Right <$> canonicalizePath root
        Nothing -> do
            found <- findRepoRoot Nothing
            pure $
                case found of
                    Nothing -> Left "could not locate repo root (.git directory)"
                    Just root -> Right root

findRepoRoot :: Maybe FilePath -> IO (Maybe FilePath)
findRepoRoot maybeStart = do
    start <- maybe getCurrentDirectory pure maybeStart
    absolute <- canonicalizePath start
    walk absolute
  where
    walk current = do
        let gitPath = current </> ".git"
        hasGitDir <- doesDirectoryExist gitPath
        hasGitFile <- doesFileExist gitPath
        let hasGit = hasGitDir || hasGitFile
        if hasGit
            then pure (Just current)
            else
                let parent = takeDirectory current
                 in if parent == current
                        then pure Nothing
                        else walk parent

discoverPackages :: FilePath -> IO [Package]
discoverPackages codeRoot = do
    canonicalRoot <- canonicalizePath codeRoot
    found <- walk canonicalRoot canonicalRoot
    pure (sortOnPackageName found)
  where
    walk canonicalRoot current = do
        skipCurrent <- shouldSkipDirectory current
        let relative = makeRelative canonicalRoot current
            components = splitDirectories (normalise relative)
            isSpecification = case components of
                "specs" : _ -> True
                _ -> False
        -- Specification BUILD records are inert examples. Prune them before
        -- reading commands, just as generated output is pruned before a root
        -- can claim package membership.
        if skipCurrent || isSpecification
            then pure []
            else do
                maybeBuildFile <- getBuildFile current
                case maybeBuildFile of
                    Just buildFile -> do
                        commands <- readBuildCommands buildFile
                        pure
                            [ Package
                                { packageName = inferRelativePackageName relative current
                                , packagePath = current
                                , packageBuildFile = buildFile
                                , packageBuildCommands = commands
                                , packageLanguage = inferRelativeLanguage relative
                                }
                            ]
                    Nothing -> do
                        entries <- listDirectory current
                        directories <-
                            filterM
                                (doesDirectoryExist . (current </>))
                                entries
                        nested <- mapM (walk canonicalRoot . (current </>)) directories
                        pure (concat nested)

sortOnPackageName :: [Package] -> [Package]
sortOnPackageName = sortOn packageName

shouldSkipDirectory :: FilePath -> IO Bool
shouldSkipDirectory path =
    -- The embedded checked registry is shared with source hashing. Exact
    -- component equality preserves _Build and dist-newstyle-example source
    -- roots; neither case folding nor substring matching belongs here.
    pure (takeFileName path `elem` generatedDirectoryComponents)

inferLanguage :: FilePath -> String
inferLanguage path =
    let components = splitDirectories (normalise path)
        anchors = [remaining
                  | "code" : remaining@(origin : _) <- tails components
                  , origin `elem` ["packages", "programs"]]
        relative = case reverse anchors of
            innermost : _ -> joinPath innermost
            [] -> path
     in inferRelativeLanguage relative

-- Production classification starts at a supplied code root. A checkout named
-- rust, or a package whose later path contains programs/rust, cannot steal
-- the leading Kotlin bucket's language or turn a library into a program.
inferRelativeLanguage :: FilePath -> String
inferRelativeLanguage path =
    case splitDirectories (normalise path) of
        origin : bucket : _
            | origin `elem` ["packages", "programs"]
                && bucket `elem` supportedLanguages -> bucket
        _ -> "unknown"

supportedLanguages :: [String]
supportedLanguages = map ruleLanguage (registryLanguages languageSourceInputRegistry)

inferRelativePackageName :: FilePath -> FilePath -> String
inferRelativePackageName path current =
    let language = inferRelativeLanguage path
        isProgram = case splitDirectories (normalise path) of
            "programs" : _ : _ -> True
            _ -> False
        identityPrefix = if isProgram then language ++ "/programs/" else language ++ "/"
        -- makeRelative returns "." for membership at the configured root
        -- itself. Classification stays relative, but the identity's basename
        -- always comes from the actual directory, including that root case.
        -- ADJ rulebook packages (specs/ADJ-PACKAGES.md) are named by their
        -- whole path below packages/adj.
        below = drop 2 (splitDirectories (normalise path))
     in if language == "adj" && not isProgram && not (null below)
            then "adj/" ++ intercalate "/" below
            else identityPrefix ++ takeFileName current

getBuildFile :: FilePath -> IO (Maybe FilePath)
getBuildFile directory = do
    let platformCandidates =
            case hostOS of
                "darwin" -> ["BUILD_mac", "BUILD_mac_and_linux", "BUILD"]
                "linux" -> ["BUILD_linux", "BUILD_mac_and_linux", "BUILD"]
                "mingw32" -> ["BUILD_windows", "BUILD"]
                _ -> ["BUILD"]
    existing <- filterM (doesFileExist . (directory </>)) platformCandidates
    pure (listToMaybe (map (directory </>) existing))

hostOS :: String
hostOS = map toLower osName
  where
    osName = SystemInfo.os

readBuildCommands :: FilePath -> IO [String]
readBuildCommands path = do
    contents <- readFileStrict path
    pure
        [ trim line
        | line <- lines contents
        , let stripped = trim line
        , not (null stripped)
        , not ("#" `isPrefixOf` stripped)
        ]

-- Prelude.readFile is lazy and can retain a Windows file handle after package
-- discovery has returned. Force the complete text before handing it to a
-- parser so the handle reaches EOF and closes deterministically.
readFileStrict :: FilePath -> IO String
readFileStrict path = do
    contents <- readFile path
    _ <- evaluate (length contents)
    pure contents

validatePackages :: [Package] -> IO [String]
validatePackages packages =
    pure $
        concatMap
            (\pkg ->
                [ "unknown language for " ++ packagePath pkg
                | packageLanguage pkg == "unknown"
                ]
                    ++ [ "BUILD file has no executable lines for " ++ packagePath pkg
                       | null (packageBuildCommands pkg)
                       ]
            )
            packages

filterByLanguage :: String -> [Package] -> [Package]
filterByLanguage requested
    | requested == "all" = id
    | otherwise = filter (\pkg -> packageLanguage pkg == requested)

resolveDependencies :: [Package] -> IO DG.DirectedGraph
resolveDependencies packages = do
    aliasScopes <- buildAliasScopes packages
    let knownPackageNames = Set.fromList (map packageName packages)
    dependencyPairs <-
        forM packages $ \pkg -> do
            manifestDeps <- resolvePackageDeps aliasScopes pkg
            buildDeps <- readBuildToolDeps knownPackageNames pkg
            pure (pkg, sort (nub (manifestDeps ++ buildDeps)))
    pure $
        foldl
            (\graph (pkg, deps) ->
                foldl
                    (\inner dep -> DG.addEdge dep (packageName pkg) inner)
                    (DG.addNode (packageName pkg) graph)
                    deps
            )
            DG.empty
            dependencyPairs

buildAliasScopes :: [Package] -> IO (Map String (Map String String))
buildAliasScopes packages = do
    registrations <- foldM registerAlias Map.empty packages
    pure (Map.map (Map.mapMaybe selectIdentity) registrations)
  where
    registerAlias scopes pkg = do
        aliases <- packageAliases pkg
        let scope = dependencyScope (packageLanguage pkg)
        let scopeMap = Map.findWithDefault Map.empty scope scopes
        let updatedScope =
                foldl
                    (\aliasMap alias ->
                        Map.insertWith (++) alias [packageName pkg] aliasMap
                    )
                    scopeMap
                    aliases
        pure (Map.insert scope updatedScope scopes)

    selectIdentity identities =
        case (nub (filter (not . isProgramIdentity) identities), nub (filter isProgramIdentity identities)) of
            ([packageIdentity], _) -> Just packageIdentity
            ([], [programIdentity]) -> Just programIdentity
            _ -> Nothing

    isProgramIdentity identity =
        case wordsBy (== '/') identity of
            _language : "programs" : _name -> True
            _ -> False

dependencyScope :: String -> String
dependencyScope language
    | language `elem` ["csharp", "fsharp", "dotnet"] = "dotnet"
    | otherwise = language

packageAliases :: Package -> IO [String]
packageAliases pkg = do
    let dirName = map toLower (takeFileName (packagePath pkg))
    let kebab = map (\char -> if char == '_' then '-' else char) dirName
    let snake = map (\char -> if char == '-' then '_' else char) dirName
    let perlDistributionAliases = if packageLanguage pkg == "perl" then ["coding-adventures-" ++ dirName] else []
    let conventionalAliases =
            if packageLanguage pkg == "typescript"
                then [dirName, "@coding-adventures/" ++ dirName]
                else
                    [ dirName
                    , kebab
                    , snake
                    , "coding-adventures-" ++ kebab
                    , "coding_adventures_" ++ snake
                    ]
    let gradlePathAliases =
            if packageLanguage pkg `elem` ["java", "kotlin"]
                then [normalizeGradlePackagePath (packagePath pkg)]
                else []
    dotnetProjectAliases <-
        if packageLanguage pkg `elem` ["csharp", "fsharp", "dotnet"]
            then readDotnetProjectAliases pkg
            else pure []
    manifestNames <- exactManifestNames pkg
    pure
        (nub
            ( filter
                (not . null)
                ( map (map toLower)
                    ( conventionalAliases
                        ++ perlDistributionAliases
                        ++ gradlePathAliases
                        ++ dotnetProjectAliases
                        ++ manifestNames
                    )
                )
            )
        )

exactManifestNames :: Package -> IO [String]
exactManifestNames pkg = do
    let root = packagePath pkg
    let cabalNames = if packageLanguage pkg == "haskell" then readCabalPackageNames root else pure []
    let cargoNames = if packageLanguage pkg == "rust" then readCargoNames root else pure []
    let pythonNames = if packageLanguage pkg == "python" then readPyprojectNames root else pure []
    let goNames = if packageLanguage pkg == "go" then readGoModuleNames root else pure []
    let dartNames = if packageLanguage pkg == "dart" then readPubspecNames root else pure []
    let packageJsonNames = if packageLanguage pkg == "typescript" then readPackageJsonNames root else pure []
    let gemNames = if packageLanguage pkg == "ruby" then readGemspecNames root else pure []
    let perlNames = if packageLanguage pkg == "perl" then readPerlPackageNames root else pure []
    sequenceToList [cabalNames, cargoNames, pythonNames, goNames, dartNames, packageJsonNames, gemNames, perlNames]

sequenceToList :: [IO [String]] -> IO [String]
sequenceToList actions = fmap concat (sequence actions)

readDotnetProjectAliases :: Package -> IO [String]
readDotnetProjectAliases pkg =
    map normalizeDotnetProjectPath <$> rootDotnetProjectFiles pkg

readCabalPackageNames :: FilePath -> IO [String]
readCabalPackageNames root = do
    entries <- listDirectory root
    let cabalFiles = [root </> entry | entry <- entries, takeExtension entry == ".cabal"]
    case cabalFiles of
        [path] -> maybeToList <$> readSimpleFieldName path
        _ -> pure []

readCargoNames :: FilePath -> IO [String]
readCargoNames root = do
    let cargoPath = root </> "Cargo.toml"
    exists <- doesFileExist cargoPath
    if not exists
        then pure []
        else do
            contents <- readFileStrict cargoPath
            pure (parseQuotedField "name" contents)

readPyprojectNames :: FilePath -> IO [String]
readPyprojectNames root = do
    let pyprojectPath = root </> "pyproject.toml"
    exists <- doesFileExist pyprojectPath
    if not exists
        then pure []
        else do
            contents <- readFileStrict pyprojectPath
            pure (parseAssignmentField "name" contents)

readGoModuleNames :: FilePath -> IO [String]
readGoModuleNames root = do
    let goModPath = root </> "go.mod"
    exists <- doesFileExist goModPath
    if not exists
        then pure []
        else do
            contents <- readFileStrict goModPath
            pure
                [ map toLower (trim (drop (length ("module" :: String)) stripped))
                | line <- lines contents
                , let stripped = trim line
                , "module " `isPrefixOf` stripped
                ]

readPubspecNames :: FilePath -> IO [String]
readPubspecNames root = do
    let pubspecPath = root </> "pubspec.yaml"
    exists <- doesFileExist pubspecPath
    if not exists
        then pure []
        else do
            contents <- readFileStrict pubspecPath
            pure (mapMaybe dartRootName (lines contents))

dartRootName :: String -> Maybe String
dartRootName rawLine
    | length rawLine /= length (dropWhile (== ' ') rawLine) = Nothing
    | otherwise =
        case break (== ':') rawLine of
            (field, ':' : value)
                | map toLower (trim field) == "name"
                , let candidate = map toLower (trim (takeWhile (/= '#') value))
                , isDartPackageIdentifier candidate -> Just candidate
            _ -> Nothing

readPackageJsonNames :: FilePath -> IO [String]
readPackageJsonNames root = do
    let packageJson = root </> "package.json"
    manifest <- readPackageJsonObject packageJson
    pure
        ( case manifest >>= KeyMap.lookup (Key.fromString "name") of
            Just (String name) -> [map toLower (Text.unpack (Text.strip name))]
            _ -> []
        )

readGemspecNames :: FilePath -> IO [String]
readGemspecNames root = do
    entries <- listDirectory root
    let gemspecs = [root </> entry | entry <- entries, takeExtension entry == ".gemspec"]
    fmap concat $
        forM gemspecs $ \path -> do
            contents <- readFileStrict path
            pure
                [ map toLower (takeWhile (\char -> char /= '"' && char /= '\'') after)
                | line <- lines contents
                , let stripped = trim line
                , "spec.name" `isPrefixOf` stripped
                , quote <- ['"', '\'']
                , let suffix = dropWhile (/= quote) stripped
                , not (null suffix)
                , let after = drop 1 suffix
                ]

readPerlPackageNames :: FilePath -> IO [String]
readPerlPackageNames root = do
    let makefilePath = root </> "Makefile.PL"
    exists <- doesFileExist makefilePath
    if not exists
        then pure []
        else do
            contents <- readFileStrict makefilePath
            pure (perlPackageNames contents)

perlPackageNames :: String -> [String]
perlPackageNames = nub . mapMaybe (perlNamedFieldValue "NAME" . stripPerlComment) . lines

perlNamedFieldValue :: String -> String -> Maybe String
perlNamedFieldValue fieldName = search Nothing
  where
    search _ [] = Nothing
    search previous remaining@(character : rest)
        | fieldName `isPrefixOf` remaining
        , maybe True (not . isPerlIdentifierCharacter) previous
        , let afterField = drop (length fieldName) remaining
        , null afterField || not (isPerlIdentifierCharacter (head afterField)) =
            case trim afterField of
                '=' : '>' : rhs -> map toLower <$> listToMaybe (extractQuotedValues rhs)
                _ -> search (Just character) rest
        | otherwise = search (Just character) rest

isPerlIdentifierCharacter :: Char -> Bool
isPerlIdentifierCharacter character = isAlphaNum character || character == '_'

readSimpleFieldName :: FilePath -> IO (Maybe String)
readSimpleFieldName path = do
    contents <- readFileStrict path
    pure $
        listToMaybe
            [ map toLower (trim (drop 1 rest))
            | line <- lines contents
            , let stripped = trim line
            , "name" `isPrefixOf` map toLower stripped
            , let (field, rest) = break (== ':') stripped
            , map toLower field == "name"
            , not (null rest)
            ]

parseQuotedField :: String -> String -> [String]
parseQuotedField fieldName contents =
    nub
        [ map toLower value
        | line <- lines contents
        , let stripped = trim line
        , let (field, rest) = break (== '=') stripped
        , trim field == fieldName
        , not (null rest)
        , quote <- ['"', '\'']
        , let rhs = trim (drop 1 rest)
        , not (null rhs)
        , take 1 rhs == [quote]
        , let value = takeWhile (/= quote) (drop 1 rhs)
        , not (null value)
        ]

parseAssignmentField :: String -> String -> [String]
parseAssignmentField = parseQuotedField

resolvePackageDeps :: Map String (Map String String) -> Package -> IO [String]
resolvePackageDeps aliasScopes pkg = do
    tokens <- readManifestTokens pkg
    let scope = dependencyScope (packageLanguage pkg)
    let aliases = Map.findWithDefault Map.empty scope aliasScopes
    let resolved = [dependency | token <- tokens, Just dependency <- [Map.lookup token aliases]]
    -- A Cargo manifest that names its own crate (by directory alias or by
    -- [package] name) is the contract's DEPENDENCY_SELF_EDGE: reject it
    -- rather than drop it. (Other ecosystems still drop a self-reference
    -- here; the Rust paragraph of build-tool-conformance.md is the one this
    -- reader was brought in line with.)
    when (packageLanguage pkg == "rust" && packageName pkg `elem` resolved) $
        throwIO
            DependencySelfEdgeError
                { selfEdgeErrorCode = "DEPENDENCY_SELF_EDGE"
                , selfEdgeErrorPackage = packageName pkg
                , selfEdgeErrorManifest = repositoryManifestPath (packagePath pkg </> "Cargo.toml")
                , selfEdgeErrorDependency = packageName pkg
                }
    pure (nub [dependency | dependency <- resolved, dependency /= packageName pkg])

-- | The repository-relative spelling of a manifest path: everything from the
-- last @code/packages@ or @code/programs@ pair of components on, or just the
-- file name when there is none — the same rule as the Go and Rust tools, so
-- a diagnostic never discloses the checkout root.
repositoryManifestPath :: FilePath -> FilePath
repositoryManifestPath path =
    let parts = splitDirectories (normalise path)
        starts =
            [ index
            | (index, part : next : _) <- zip [0 :: Int ..] (tails parts)
            , part == "code"
            , next `elem` ["packages", "programs"]
            ]
     in case starts of
            [] -> takeFileName path
            _ -> intercalate "/" (drop (last starts) parts)

readBuildToolDeps :: Set String -> Package -> IO [String]
readBuildToolDeps knownPackageNames pkg = do
    contents <- readFileStrict (packageBuildFile pkg)
    pure
        ( sort
            ( nub
                [ dependency
                | line <- lines contents
                , dependency <- parseBuildToolDependencyLine line
                , dependency /= packageName pkg
                , dependency `Set.member` knownPackageNames
                ]
            )
        )

parseBuildToolDependencyLine :: String -> [String]
parseBuildToolDependencyLine line =
    case trim line of
        '#' : comment ->
            let directive = trim comment
                marker = "build-tool:"
                lowered = map toLower directive
             in if marker `isPrefixOf` lowered
                    then
                        let assignment = drop (length marker) directive
                            (field, rest) = break (== '=') assignment
                         in if map toLower (trim field) == "deps" && not (null rest)
                                then wordsBy (`elem` ", \t") (drop 1 rest)
                                else []
                    else []
        _ -> []

readManifestTokens :: Package -> IO [String]
readManifestTokens pkg
    | packageLanguage pkg == "lua" = readLuaDependencyTokens pkg
    | packageLanguage pkg == "elixir" = readElixirDependencyTokens pkg
    | packageLanguage pkg == "dart" = readDartDependencyTokens pkg
    | packageLanguage pkg == "go" = readGoDependencyTokens pkg
    | packageLanguage pkg == "haskell" = readCabalDependencyTokens pkg
    | packageLanguage pkg == "perl" = readPerlDependencyTokens pkg
    | packageLanguage pkg == "python" = readPythonDependencyTokens pkg
    | packageLanguage pkg == "ruby" = readRubyDependencyTokens pkg
    | packageLanguage pkg == "rust" = readRustDependencyTokens pkg
    | packageLanguage pkg == "swift" = readSwiftDependencyTokens pkg
    | packageLanguage pkg == "typescript" = readTypescriptDependencyTokens pkg
    | packageLanguage pkg `elem` ["java", "kotlin"] = readGradleDependencyTokens pkg
    | packageLanguage pkg `elem` ["csharp", "fsharp", "dotnet"] = readDotnetDependencyTokens pkg
    | otherwise = readGenericManifestTokens pkg

readPackageJsonObject :: FilePath -> IO (Maybe (KeyMap.KeyMap Value))
readPackageJsonObject path = do
    exists <- doesFileExist path
    if not exists
        then pure Nothing
        else do
            bytes <- BS.readFile path
            pure
                ( case eitherDecodeStrict' bytes of
                    Right (Object manifest) -> Just manifest
                    _ -> Nothing
                )

readTypescriptDependencyTokens :: Package -> IO [String]
readTypescriptDependencyTokens pkg = do
    manifest <- readPackageJsonObject (packagePath pkg </> "package.json")
    pure
        ( nub
            ( concatMap
                (typescriptDependencyNames manifest)
                ["dependencies", "devDependencies"]
            )
        )

typescriptDependencyNames :: Maybe (KeyMap.KeyMap Value) -> String -> [String]
typescriptDependencyNames manifest fieldName =
    case manifest >>= KeyMap.lookup (Key.fromString fieldName) of
        Just (Object dependencies) ->
            sort
                ( map
                    (map toLower . Text.unpack . Text.strip . Key.toText)
                    (KeyMap.keys dependencies)
                )
        _ -> []

readDartDependencyTokens :: Package -> IO [String]
readDartDependencyTokens pkg = do
    let manifestPath = packagePath pkg </> "pubspec.yaml"
    exists <- doesFileExist manifestPath
    if not exists
        then pure []
        else do
            contents <- readFileStrict manifestPath
            pure (dartDependencyTokens contents)

dartDependencyTokens :: String -> [String]
dartDependencyTokens = nub . collect False Nothing . lines
  where
    collect _ _ [] = []
    collect inBlock directIndent (rawLine : rest)
        | null stripped || "#" `isPrefixOf` stripped = collect inBlock directIndent rest
        | indentation == 0 =
            collect
                (stripped `elem` ["dependencies:", "dev_dependencies:"])
                Nothing
                rest
        | not inBlock = collect False Nothing rest
        | otherwise =
            let expectedIndent = fromMaybe indentation directIndent
                candidate = if indentation == expectedIndent then dartDependencyKey stripped else Nothing
             in maybeToList candidate ++ collect True (Just expectedIndent) rest
      where
        stripped = trim rawLine
        indentation = length (takeWhile (== ' ') rawLine)

dartDependencyKey :: String -> Maybe String
dartDependencyKey line =
    case break (== ':') line of
        (field, ':' : _)
            | let candidate = map toLower (trim field)
            , isDartPackageIdentifier candidate -> Just candidate
        _ -> Nothing

isDartPackageIdentifier :: String -> Bool
isDartPackageIdentifier [] = False
isDartPackageIdentifier (first : rest) =
    first >= 'a'
        && first <= 'z'
        && all
            (\character ->
                (character >= 'a' && character <= 'z')
                    || (character >= '0' && character <= '9')
                    || character == '_'
            )
            rest

readElixirDependencyTokens :: Package -> IO [String]
readElixirDependencyTokens pkg = do
    let manifestPath = packagePath pkg </> "mix.exs"
    exists <- doesFileExist manifestPath
    if not exists
        then pure []
        else do
            contents <- readFileStrict manifestPath
            pure (elixirDependencyTokens contents)

elixirDependencyTokens :: String -> [String]
elixirDependencyTokens contents =
    let uncommented = unlines (map stripElixirComment (lines contents))
     in nub
            ( mapMaybe elixirPathDependencyAtom
                (concatMap elixirTupleBodies (elixirDependencyBodies uncommented))
            )

elixirDependencyBodies :: String -> [String]
elixirDependencyBodies contents =
    elixirDirectDepsBodies contents
        ++ [functionBody | let functionBody = elixirDepsBody contents, not (null (trim functionBody))]

elixirDirectDepsBodies :: String -> [String]
elixirDirectDepsBodies = collect . lines
  where
    collect [] = []
    collect (line : rest) =
        case elixirFieldRemainder "deps:" line of
            Just remainder
                | "[" `isPrefixOf` trim remainder ->
                    let value = trim remainder
                        (bodyLines, remainingLines) = collectBracketed (elixirBracketDelta value) [value] rest
                     in unlines (reverse bodyLines) : collect remainingLines
            _ -> collect rest

    collectBracketed depth body remaining
        | depth <= 0 = (body, remaining)
    collectBracketed _ body [] = (body, [])
    collectBracketed depth body (line : rest) =
        collectBracketed (depth + elixirBracketDelta line) (line : body) rest

elixirFieldRemainder :: String -> String -> Maybe String
elixirFieldRemainder target = go False False
  where
    go _ _ [] = Nothing
    go insideString escaped remaining@(character : rest)
        | escaped = go insideString False rest
        | insideString && character == '\\' = go True True rest
        | character == '"' = go (not insideString) False rest
        | not insideString && target `isPrefixOf` remaining = Just (drop (length target) remaining)
        | otherwise = go insideString False rest

elixirBracketDelta :: String -> Int
elixirBracketDelta = go False False 0
  where
    go _ _ total [] = total
    go insideString escaped total (character : rest)
        | escaped = go insideString False total rest
        | insideString && character == '\\' = go True True total rest
        | character == '"' = go (not insideString) False total rest
        | not insideString && character == '[' = go False False (total + 1) rest
        | not insideString && character == ']' = go False False (total - 1) rest
        | otherwise = go insideString False total rest

elixirDepsBody :: String -> String
elixirDepsBody = unlines . collect False . lines
  where
    collect _ [] = []
    collect False (line : rest) =
        case elixirDepsShorthand line of
            Just body -> [body]
            Nothing ->
                if trim line `elem` ["defp deps do", "def deps do"]
                    then collect True rest
                    else collect False rest
    collect True (line : rest)
        | trim line == "end" = []
        | otherwise = line : collect True rest

elixirDepsShorthand :: String -> Maybe String
elixirDepsShorthand line =
    let stripped = trim line
        (_function, afterComma) = break (== ',') stripped
        shorthand = trim (drop 1 afterComma)
     in if ("defp deps," `isPrefixOf` stripped || "def deps," `isPrefixOf` stripped)
            && "do:" `isPrefixOf` shorthand
            then Just (drop 3 shorthand)
            else Nothing

stripElixirComment :: String -> String
stripElixirComment = go False False
  where
    go _ _ [] = []
    go insideString escaped (character : rest)
        | escaped = character : go insideString False rest
        | insideString && character == '\\' = character : go True True rest
        | character == '"' = character : go (not insideString) False rest
        | character == '#' && not insideString = []
        | otherwise = character : go insideString False rest

elixirTupleBodies :: String -> [String]
elixirTupleBodies text =
    case dropWhile (/= '{') text of
        [] -> []
        _openingBrace : afterOpening ->
            let (tupleBody, remainder) = break (== '}') afterOpening
             in tupleBody : elixirTupleBodies (drop 1 remainder)

elixirPathDependencyAtom :: String -> Maybe String
elixirPathDependencyAtom tupleBody =
    let (atomField, options) = break (== ',') tupleBody
        strippedAtom = trim atomField
        atom = takeWhile (\character -> isAlphaNum character || character == '_') (dropWhile (== ':') strippedAtom)
     in if null options
            || null atom
            || take 1 strippedAtom /= ":"
            || not (any isElixirPathField (splitCargoInlineFields (drop 1 options)))
            then Nothing
            else Just (map toLower atom)

isElixirPathField :: String -> Bool
isElixirPathField field =
    let (key, assignment) = break (== ':') field
        value = dropWhile (`elem` [' ', '\t']) (drop 1 assignment)
     in map toLower (trim key) == "path"
            && not (null assignment)
            && take 1 value == "\""
            && not (null (takeWhile (/= '"') (drop 1 value)))

readGoDependencyTokens :: Package -> IO [String]
readGoDependencyTokens pkg = do
    let manifestPath = packagePath pkg </> "go.mod"
    exists <- doesFileExist manifestPath
    if not exists
        then pure []
        else do
            contents <- readFileStrict manifestPath
            pure (goDependencyTokens contents)

goDependencyTokens :: String -> [String]
goDependencyTokens = nub . collect False . lines
  where
    collect _ [] = []
    collect inside (rawLine : rest) =
        let fields = words (trim (stripGoComment rawLine))
         in if inside
                then
                    case fields of
                        [")"] -> collect False rest
                        modulePath : _ -> map toLower modulePath : collect True rest
                        [] -> collect True rest
                else
                    case fields of
                        "require" : "(" : _ -> collect True rest
                        "require" : modulePath : _ -> map toLower modulePath : collect False rest
                        _ -> collect False rest

stripGoComment :: String -> String
stripGoComment [] = []
stripGoComment ('/' : '/' : _) = []
stripGoComment (character : rest) = character : stripGoComment rest

readCabalDependencyTokens :: Package -> IO [String]
readCabalDependencyTokens pkg = do
    entries <- listDirectory (packagePath pkg)
    let cabalPaths =
            sort
                [ packagePath pkg </> entry
                | entry <- entries
                , map toLower (takeExtension entry) == ".cabal"
                ]
    case cabalPaths of
        [path] -> do
            contents <- readFileStrict path
            pure (cabalDependencyTokens contents)
        _ -> pure []

cabalDependencyTokens :: String -> [String]
cabalDependencyTokens = collect False . lines
  where
    collect _ [] = []
    collect inside (rawLine : rest) =
        let stripped = trim (stripCabalComment rawLine)
            (field, assignment) = break (== ':') stripped
            fieldName = map toLower (trim field)
            startsField = not (null assignment) && isCabalFieldName fieldName
            indented =
                case rawLine of
                    first : _ -> first `elem` [' ', '\t']
                    [] -> False
         in if startsField && fieldName == "build-depends"
                then tokenize (drop 1 assignment) ++ collect True rest
                else
                    if inside
                        then
                            if null stripped || startsField || not indented
                                then collect False rest
                                else tokenize stripped ++ collect True rest
                        else collect False rest

isCabalFieldName :: String -> Bool
isCabalFieldName fieldName =
    not (null fieldName)
        && isAlpha (head fieldName)
        && all (\character -> isAlphaNum character || character == '-') fieldName

stripCabalComment :: String -> String
stripCabalComment [] = []
stripCabalComment ('-' : '-' : _) = []
stripCabalComment (character : rest) = character : stripCabalComment rest

readPythonDependencyTokens :: Package -> IO [String]
readPythonDependencyTokens pkg = do
    let pyprojectPath = packagePath pkg </> "pyproject.toml"
    exists <- doesFileExist pyprojectPath
    if not exists
        then pure []
        else do
            contents <- readFileStrict pyprojectPath
            pure (pythonDependencyTokens contents)

pythonDependencyTokens :: String -> [String]
pythonDependencyTokens = nub . mapMaybe pythonDistributionToken . pythonDependencyValues

pythonDependencyValues :: String -> [String]
pythonDependencyValues = collect False False . lines
  where
    collect _ _ [] = []
    collect inProject inDependencies (rawLine : rest) =
        let uncommented = stripTomlComment rawLine
            stripped = trim uncommented
         in case tomlSectionName stripped of
                Just sectionName -> collect (sectionName == "project") False rest
                Nothing
                    | inDependencies ->
                        extractQuotedValues uncommented
                            ++ collect inProject (not (hasUnquotedCharacter ']' uncommented)) rest
                    | inProject ->
                        case pythonDependencyArrayRemainder stripped of
                            Nothing -> collect True False rest
                            Just remainder ->
                                extractQuotedValues remainder
                                    ++ collect True (not (hasUnquotedCharacter ']' remainder)) rest
                    | otherwise -> collect False False rest

tomlSectionName :: String -> Maybe String
tomlSectionName stripped
    | length stripped >= 3
        && head stripped == '['
        && last stripped == ']'
        && take 2 stripped /= "[[" =
        Just (map toLower (trim (init (tail stripped))))
    | otherwise = Nothing

pythonDependencyArrayRemainder :: String -> Maybe String
pythonDependencyArrayRemainder stripped =
    let (field, assignment) = break (== '=') stripped
        afterAssignment = drop 1 assignment
        arrayRemainder = dropWhile (/= '[') afterAssignment
     in if map toLower (trim field) == "dependencies"
            && not (null assignment)
            && not (null arrayRemainder)
            then Just arrayRemainder
            else Nothing

pythonDistributionToken :: String -> Maybe String
pythonDistributionToken value =
    let name = takeWhile isPythonDistributionCharacter (dropWhile (`elem` [' ', '\t']) value)
     in if null name then Nothing else Just (normalizePythonDistributionName name)

isPythonDistributionCharacter :: Char -> Bool
isPythonDistributionCharacter character =
    isAlphaNum character || character `elem` ['-', '_', '.']

normalizePythonDistributionName :: String -> String
normalizePythonDistributionName = collapseSeparators False
  where
    collapseSeparators _ [] = []
    collapseSeparators previousWasSeparator (character : rest)
        | character `elem` ['-', '_', '.'] =
            if previousWasSeparator
                then collapseSeparators True rest
                else '-' : collapseSeparators True rest
        | otherwise = toLower character : collapseSeparators False rest

stripTomlComment :: String -> String
stripTomlComment = go Nothing
  where
    go _ [] = []
    go Nothing ('#' : _) = []
    go Nothing (character : rest)
        | character `elem` ['"', '\''] = character : go (Just character) rest
        | otherwise = character : go Nothing rest
    go (Just quote) ('\\' : escaped : rest)
        | quote == '"' = '\\' : escaped : go (Just quote) rest
    go (Just quote) (character : rest)
        | character == quote = character : go Nothing rest
        | otherwise = character : go (Just quote) rest

hasUnquotedCharacter :: Char -> String -> Bool
hasUnquotedCharacter target = go Nothing
  where
    go _ [] = False
    go Nothing (character : rest)
        | character == target = True
        | character `elem` ['"', '\''] = go (Just character) rest
        | otherwise = go Nothing rest
    go (Just quote) ('\\' : _escaped : rest)
        | quote == '"' = go (Just quote) rest
    go (Just quote) (character : rest)
        | character == quote = go Nothing rest
        | otherwise = go (Just quote) rest

readRustDependencyTokens :: Package -> IO [String]
readRustDependencyTokens pkg = do
    let cargoPath = packagePath pkg </> "Cargo.toml"
    exists <- doesFileExist cargoPath
    if not exists
        then pure []
        else do
            contents <- readFileStrict cargoPath
            pure (rustDependencyTokens contents)

-- | The Cargo package names a @Cargo.toml@ declares as path dependencies in
-- the tables Cargo compiles into the crate, lowercased and de-duplicated.
--
-- This is the Rust paragraph of @code/specs/build-tool-conformance.md@,
-- pinned by the shared @resolution/rust-field-aware@ case:
--
-- > table                                edge?  why
-- > -----------------------------------  -----  ------------------------------
-- > [dependencies]                       yes    linked into the library
-- > [build-dependencies]                 yes    compiled into build.rs
-- > [build_dependencies]                 yes    legacy spelling of the above
-- > [target.<cfg>.<one of the above>]    yes    union over every cfg: CI
-- >                                             builds on several hosts
-- > [dev-dependencies] (every form)      no     tests only; Cargo allows dev
-- >                                             cycles
-- > [patch], [replace], [workspace], ..  no     not a dependency of the crate
--
-- Both spellings of an entry are read:
--
-- > [dependencies]
-- > gates = { package = "logic-gates", path = "../logic-gates" }   -- inline
-- >
-- > [dependencies.logic-gates]                                     -- sub-table
-- > path = "../logic-gates"
--
-- The reader is one pass over comment-stripped, trimmed lines with a
-- three-state machine ('CargoLinkTable'). Every header line ends the current
-- table (that is when a sub-table's entry is complete, since its @path@ and
-- @package@ keys may come in either order), and an inline value whose
-- brackets are still open at the end of its line swallows the following
-- lines until they close — TOML 1.0 lets an array inside an inline table
-- span lines, and the repository relies on it.
--
-- The result is de-duplicated with a set, keeping first occurrences in
-- order: @nub@ is quadratic in the number of candidates, and a crafted
-- manifest can hold tens of thousands.
rustDependencyTokens :: String -> [String]
rustDependencyTokens contents =
    distinct Set.empty (scan CargoIgnoredTable (map cleanCargoLine (lines (dropByteOrderMark contents))))
  where
    distinct _ [] = []
    distinct seen (name : rest)
        | name `Set.member` seen = distinct seen rest
        | otherwise = name : distinct (Set.insert name seen) rest

    dropByteOrderMark ('\xFEFF' : rest) = rest
    dropByteOrderMark text = text

    scan table [] = finishCargoTable table
    scan table (line : rest)
        | isCargoHeaderLine line = finishCargoTable table ++ scan (classifyCargoLinkHeader line) rest
    scan CargoIgnoredTable (_ : rest) = scan CargoIgnoredTable rest
    scan CargoInlineTable (line : rest) =
        case breakTomlOutsideStrings '=' line of
            Just (key, rawValue)
                | let value = trimSpacesAndTabs rawValue
                , "{" `isPrefixOf` value ->
                    case joinCargoContinuation value rest of
                        Nothing -> [] -- the file ended inside the value
                        Just (fullValue, remaining) ->
                            maybeToList (cargoPathDependencyName key fullValue)
                                ++ scan CargoInlineTable remaining
            _ -> scan CargoInlineTable rest
    scan table@(CargoSubTable key path package) (line : rest) =
        case breakTomlOutsideStrings '=' line of
            Just (field, rawValue)
                | Just value <- tomlSingleString rawValue ->
                    -- The key is decoded, so @"path"@ and @'path'@ are the
                    -- key @path@; @Path@ is not (TOML keys are
                    -- case-sensitive). The first occurrence of each wins.
                    case tomlKeySegment field of
                        Just "path" -> scan (CargoSubTable key (firstJust path value) package) rest
                        Just "package" -> scan (CargoSubTable key path (firstJust package value)) rest
                        _ -> scan table rest
            _ -> scan table rest

    firstJust existing value = maybe (Just value) Just existing

    -- Join the continuation lines of an inline value in linear time: the
    -- scanner state is carried from piece to piece (never rescanning the
    -- growing value, which is quadratic in a long entry), the pieces are
    -- collected newest-first, and they are joined once at the end.
    joinCargoContinuation value = go (scanTomlBrackets tomlBracketScanStart value) [value]
      where
        go scanState pieces remaining
            | tomlBracketScanDepth scanState <= 0 = Just (intercalate " " (reverse pieces), remaining)
            | otherwise =
                case remaining of
                    [] -> Nothing
                    next : more ->
                        go (scanTomlBrackets (scanTomlBrackets scanState " ") next) (next : pieces) more

-- | How the lines under the current header are read.
data CargoLinkTable
    = CargoIgnoredTable
      -- ^ not a link table; its lines are skipped
    | CargoInlineTable
      -- ^ @[D]@ or @[target.C.D]@: one inline entry per line
    | CargoSubTable String (Maybe String) (Maybe String)
      -- ^ @[D.N]@ or @[target.C.D.N]@: the key N, and @path@ / @package@ so far

finishCargoTable :: CargoLinkTable -> [String]
finishCargoTable (CargoSubTable key (Just _) package) = [map toLower (fromMaybe key package)]
finishCargoTable _ = []

-- | Step 1 of the contract: drop one trailing CR, remove the comment (the
-- first @#@ outside a string), trim spaces and tabs.
cleanCargoLine :: String -> String
cleanCargoLine rawLine =
    let withoutCarriageReturn
            | not (null rawLine) && last rawLine == '\r' = init rawLine
            | otherwise = rawLine
     in trimSpacesAndTabs (stripTomlComment withoutCarriageReturn)

isCargoHeaderLine :: String -> Bool
isCargoHeaderLine line = "[" `isPrefixOf` line && "]" `isSuffixOfString` line
  where
    isSuffixOfString suffix text = reverse suffix `isPrefixOf` reverse text

-- | Classify a header line. It is split into dotted-key segments at every
-- @.@ outside a string and each segment is decoded, so a quoted cfg stays one
-- segment however much punctuation it holds:
--
-- > [target.'cfg(any(target_os = "linux", windows))'.dependencies]
-- >  target  C (one quoted segment)                    D
--
-- Exactly @[D]@, @[D.N]@, @[target.C.D]@ and @[target.C.D.N]@ are read;
-- arrays of tables, malformed headers and every other segment list are not.
classifyCargoLinkHeader :: String -> CargoLinkTable
classifyCargoLinkHeader line
    | "[[" `isPrefixOf` line = CargoIgnoredTable
    | otherwise =
        case mapM tomlKeySegment (splitTomlOutsideStrings '.' False (init (drop 1 line))) of
            Nothing -> CargoIgnoredTable
            Just segments ->
                case withoutTarget segments of
                    [table] | isCargoLinkTableName table -> CargoInlineTable
                    [table, key] | isCargoLinkTableName table -> CargoSubTable key Nothing Nothing
                    _ -> CargoIgnoredTable
  where
    withoutTarget ("target" : _cfg : rest@(_ : _)) = rest
    withoutTarget segments = segments

-- | Compared exactly: TOML keys are case-sensitive.
isCargoLinkTableName :: String -> Bool
isCargoLinkTableName name = name `elem` ["dependencies", "build-dependencies", "build_dependencies"]

-- | The crate a complete inline entry @key = { ... }@ names, if it is a path
-- dependency. Fields are split at commas outside strings and outside nested
-- @[...]@ / @{...}@, so a @features@ array cannot leak a fake field and a
-- nested table's @path@ is not the entry's. A field key is decoded like an
-- entry key, so @"path"@ and @'path'@ are the key @path@; the decoded key
-- must then be exactly @path@ or @package@ (Cargo ignores @Package@).
--
-- > logic-gates = { path = "../logic-gates" }                    -> logic-gates
-- > gates = { package = "logic-gates", path = "../logic-gates" } -> logic-gates
-- > x = { version = "1", features = ["path"] }                   -> none
-- > a = { "path" = "../a" }                                      -> a
cargoPathDependencyName :: String -> String -> Maybe String
cargoPathDependencyName rawKey rawValue = do
    key <- tomlKeySegment rawKey
    let value = trimSpacesAndTabs rawValue
    if length value >= 2 && head value == '{' && last value == '}'
        then Just ()
        else Nothing
    let fields =
            [ (fieldKey, fieldValue)
            | field <- splitTomlOutsideStrings ',' True (init (drop 1 value))
            , Just (rawFieldKey, rawFieldValue) <- [breakTomlOutsideStrings '=' field]
            , Just fieldValue <- [tomlSingleString rawFieldValue]
            , Just fieldKey <- [tomlKeySegment rawFieldKey]
            ]
    _ <- lookup "path" fields
    pure (map toLower (fromMaybe key (lookup "package" fields)))

-- | Split a string token off the front of the text: @Just (token, rest)@
-- when the text starts with a closed @"..."@ or @'...'@ string. In a basic
-- string a backslash makes the next character part of it, so @\\"@ does not
-- end it; literal strings have no escapes.
takeTomlString :: String -> Maybe (String, String)
takeTomlString (quote : body)
    | quote == '"' || quote == '\'' = go [quote] body
  where
    go accumulated ('\\' : escaped : rest)
        | quote == '"' = go (escaped : '\\' : accumulated) rest
    go accumulated (character : rest)
        | character == quote = Just (reverse (character : accumulated), rest)
        | otherwise = go (character : accumulated) rest
    go _ [] = Nothing
takeTomlString _ = Nothing

-- | Break at the first target character outside strings.
breakTomlOutsideStrings :: Char -> String -> Maybe (String, String)
breakTomlOutsideStrings target = go []
  where
    go _ [] = Nothing
    go accumulated text@(character : rest)
        | character == '"' || character == '\'' =
            case takeTomlString text of
                Just (token, remaining) -> go (reverse token ++ accumulated) remaining
                Nothing -> Nothing
        | character == target = Just (reverse accumulated, rest)
        | otherwise = go (character : accumulated) rest

-- | Split at every separator outside strings; with @nested@, also only at
-- bracket depth zero. An unclosed string runs to the end of the last part.
splitTomlOutsideStrings :: Char -> Bool -> String -> [String]
splitTomlOutsideStrings separator nested = go (0 :: Int) []
  where
    go _ accumulated [] = [reverse accumulated]
    go depth accumulated text@(character : rest)
        | character == '"' || character == '\'' =
            case takeTomlString text of
                Just (token, remaining) -> go depth (reverse token ++ accumulated) remaining
                Nothing -> [reverse accumulated ++ text]
        | nested && (character == '[' || character == '{') = go (depth + 1) (character : accumulated) rest
        | nested && (character == ']' || character == '}') = go (depth - 1) (character : accumulated) rest
        | character == separator && depth == 0 = reverse accumulated : go depth [] rest
        | otherwise = go depth (character : accumulated) rest

-- | The state of counting the @{@ and @[@ outside strings that are not
-- closed again, over text fed in pieces: the open count, the delimiter of a
-- string being scanned (if any), and whether the last character was a
-- backslash escaping the next one in a basic string. Feeding @"ab"@ and then
-- @"cd"@ leaves exactly the state feeding @"abcd"@ would, so a string still
-- open at the end of one line continues after the joining space, as it does
-- in the joined value:
--
-- > feed {x = "q\   depth 1, inside "...", escape pending
-- > feed " "         the space is escaped: still inside the string
-- > feed ", p = 1 }  the string closes, } closes the table: depth 0
--
-- A depth of zero (or less) means an inline value is complete.
data TomlBracketScan = TomlBracketScan
    { tomlBracketScanDepth :: !Int
    , _tomlBracketScanQuote :: !(Maybe Char)
    , _tomlBracketScanEscape :: !Bool
    }

tomlBracketScanStart :: TomlBracketScan
tomlBracketScanStart = TomlBracketScan 0 Nothing False

scanTomlBrackets :: TomlBracketScan -> String -> TomlBracketScan
scanTomlBrackets = foldl' step
  where
    step (TomlBracketScan depth quote True) _ = TomlBracketScan depth quote False
    step state@(TomlBracketScan depth (Just quote) False) character
        | quote == '"' && character == '\\' = TomlBracketScan depth (Just quote) True
        | character == quote = TomlBracketScan depth Nothing False
        | otherwise = state
    step state@(TomlBracketScan depth Nothing False) character
        | character == '"' || character == '\'' = TomlBracketScan depth (Just character) False
        | character == '{' || character == '[' = TomlBracketScan (depth + 1) Nothing False
        | character == '}' || character == ']' = TomlBracketScan (depth - 1) Nothing False
        | otherwise = state

-- | One key or header segment: a bare key (ASCII letters, digits, @_@, @-@)
-- or exactly one closed string, whose value is the text between its quotes,
-- verbatim (escapes are not decoded).
tomlKeySegment :: String -> Maybe String
tomlKeySegment raw =
    case trimSpacesAndTabs raw of
        [] -> Nothing
        segment@(first : _)
            | first == '"' || first == '\'' ->
                case takeTomlString segment of
                    Just (token, []) -> Just (init (drop 1 token))
                    _ -> Nothing
            | all isBareKeyCharacter segment -> Just segment
            | otherwise -> Nothing
  where
    isBareKeyCharacter character =
        isAsciiLower character || isAsciiUpper character
            || (character >= '0' && character <= '9')
            || character == '_' || character == '-'

-- | The content of a value that is exactly one closed, non-empty string.
tomlSingleString :: String -> Maybe String
tomlSingleString raw =
    case takeTomlString (trimSpacesAndTabs raw) of
        Just (token, []) | length token > 2 -> Just (init (drop 1 token))
        _ -> Nothing

trimSpacesAndTabs :: String -> String
trimSpacesAndTabs = dropWhileEnd isSpaceOrTab . dropWhile isSpaceOrTab
  where
    isSpaceOrTab character = character == ' ' || character == '\t'

splitCargoInlineFields :: String -> [String]
splitCargoInlineFields = go Nothing []
  where
    go _ current [] = [reverse current]
    go Nothing current (',' : rest) = reverse current : go Nothing [] rest
    go Nothing current (character : rest)
        | character `elem` ['"', '\''] = go (Just character) (character : current) rest
        | otherwise = go Nothing (character : current) rest
    go (Just quote) current ('\\' : escaped : rest)
        | quote == '"' = go (Just quote) (escaped : '\\' : current) rest
    go (Just quote) current (character : rest)
        | character == quote = go Nothing (character : current) rest
        | otherwise = go (Just quote) (character : current) rest

readRubyDependencyTokens :: Package -> IO [String]
readRubyDependencyTokens pkg = do
    entries <- listDirectory (packagePath pkg)
    let gemspecPaths =
            sort
                [ packagePath pkg </> entry
                | entry <- entries
                , map toLower (takeExtension entry) == ".gemspec"
                ]
    case listToMaybe gemspecPaths of
        Nothing -> pure []
        Just gemspecPath -> do
            contents <- readFileStrict gemspecPath
            pure (rubyDependencyTokens contents)

rubyDependencyTokens :: String -> [String]
rubyDependencyTokens contents =
    case rubySpecificationReceiver contents of
        Nothing -> []
        Just receiver ->
            nub (mapMaybe (rubyDependencyToken receiver) (lines contents))

rubySpecificationReceiver :: String -> Maybe String
rubySpecificationReceiver = listToMaybe . mapMaybe receiverFromLine . lines
  where
    receiverFromLine rawLine =
        let stripped = trim rawLine
            declaration = "Gem::Specification.new"
            afterDeclaration = drop (length declaration) stripped
            afterOpeningBar = dropWhile (/= '|') afterDeclaration
            receiver = takeWhile (/= '|') (drop 1 afterOpeningBar)
         in if declaration `isPrefixOf` stripped
                && "do" `isPrefixOf` trim afterDeclaration
                && not (null afterOpeningBar)
                && isRubyIdentifier receiver
                then Just receiver
                else Nothing

isRubyIdentifier :: String -> Bool
isRubyIdentifier [] = False
isRubyIdentifier (first : rest) =
    (isAlpha first || first == '_')
        && all (\character -> isAlphaNum character || character == '_') rest

rubyDependencyToken :: String -> String -> Maybe String
rubyDependencyToken receiver rawLine =
    listToMaybe
        [ map toLower gemName
        | methodName <- ["add_dependency", "add_runtime_dependency"]
        , let prefix = receiver ++ "." ++ methodName
        , let stripped = trim rawLine
        , prefix `isPrefixOf` stripped
        , let remainder = drop (length prefix) stripped
        , rubyCallBoundary remainder
        , gemName <- take 1 (extractQuotedValues (dropRubyCallOpening remainder))
        ]

rubyCallBoundary :: String -> Bool
rubyCallBoundary [] = False
rubyCallBoundary (character : _) = character `elem` [' ', '\t', '(']

dropRubyCallOpening :: String -> String
dropRubyCallOpening value =
    case trim value of
        '(' : rest -> trim rest
        rest -> rest

readPerlDependencyTokens :: Package -> IO [String]
readPerlDependencyTokens pkg = do
    let cpanfilePath = packagePath pkg </> "cpanfile"
    exists <- doesFileExist cpanfilePath
    if not exists
        then pure []
        else do
            contents <- readFileStrict cpanfilePath
            pure (perlDependencyTokens contents)

perlDependencyTokens :: String -> [String]
perlDependencyTokens = nub . collect 0 . lines
  where
    collect _ [] = []
    collect blockDepth (rawLine : rest) =
        let uncommented = stripPerlComment rawLine
            token = if blockDepth == 0 then maybeToList (perlRequiresToken uncommented) else []
            structure = hidePerlStringContents uncommented
            nextDepth = max 0 (blockDepth + countCharacter '{' structure - countCharacter '}' structure)
         in token ++ collect nextDepth rest

perlRequiresToken :: String -> Maybe String
perlRequiresToken rawLine =
    let stripped = trim rawLine
        keyword = "requires"
        remainder = drop (length keyword) stripped
        argument = trim remainder
     in if keyword `isPrefixOf` stripped
            && not (null remainder)
            && head remainder `elem` [' ', '\t']
            && not (null argument)
            && head argument `elem` ['"', '\'']
            then map toLower <$> listToMaybe (extractQuotedValues argument)
            else Nothing

stripPerlComment :: String -> String
stripPerlComment = go Nothing
  where
    go _ [] = []
    go Nothing ('#' : _) = []
    go Nothing (character : rest)
        | character `elem` ['"', '\''] = character : go (Just character) rest
        | otherwise = character : go Nothing rest
    go (Just quote) ('\\' : escaped : rest) = '\\' : escaped : go (Just quote) rest
    go (Just quote) (character : rest)
        | character == quote = character : go Nothing rest
        | otherwise = character : go (Just quote) rest

hidePerlStringContents :: String -> String
hidePerlStringContents = go Nothing
  where
    go _ [] = []
    go Nothing (character : rest)
        | character `elem` ['"', '\''] = ' ' : go (Just character) rest
        | otherwise = character : go Nothing rest
    go (Just quote) ('\\' : _escaped : rest) = ' ' : ' ' : go (Just quote) rest
    go (Just quote) (character : rest)
        | character == quote = ' ' : go Nothing rest
        | otherwise = ' ' : go (Just quote) rest

countCharacter :: Char -> String -> Int
countCharacter target = length . filter (== target)

readSwiftDependencyTokens :: Package -> IO [String]
readSwiftDependencyTokens pkg = do
    let manifestPath = packagePath pkg </> "Package.swift"
    exists <- doesFileExist manifestPath
    if not exists
        then pure []
        else do
            contents <- readFileStrict manifestPath
            pure (swiftDependencyTokens contents)

swiftDependencyTokens :: String -> [String]
swiftDependencyTokens = nub . mapMaybe swiftPathToken . swiftPackagePathValues . stripSwiftComments

swiftPackagePathValues :: String -> [String]
swiftPackagePathValues = collect
  where
    collect [] = []
    collect ('"' : rest) = collect (dropSwiftString rest)
    collect source@(_character : rest)
        | ".package" `isPrefixOf` source =
            case parseSwiftPackagePath (drop (length (".package" :: String)) source) of
                Just (path, remaining) -> path : collect remaining
                Nothing -> collect rest
        | otherwise = collect rest

parseSwiftPackagePath :: String -> Maybe (String, String)
parseSwiftPackagePath source = do
    afterOpening <- consumeSwiftCharacter '(' (dropWhile isSpace source)
    let afterPathWhitespace = dropWhile isSpace afterOpening
    afterPath <- stripSwiftFieldName "path" afterPathWhitespace
    afterColon <- consumeSwiftCharacter ':' (dropWhile isSpace afterPath)
    parseSwiftQuotedString (dropWhile isSpace afterColon)

stripSwiftFieldName :: String -> String -> Maybe String
stripSwiftFieldName fieldName source
    | fieldName `isPrefixOf` source =
        let remainder = drop (length fieldName) source
         in if null remainder || not (isAlphaNum (head remainder) || head remainder `elem` ['_', '-'])
                then Just remainder
                else Nothing
    | otherwise = Nothing

consumeSwiftCharacter :: Char -> String -> Maybe String
consumeSwiftCharacter expected (character : rest)
    | character == expected = Just rest
consumeSwiftCharacter _ _ = Nothing

parseSwiftQuotedString :: String -> Maybe (String, String)
parseSwiftQuotedString ('"' : rest) = collect [] rest
  where
    collect _ [] = Nothing
    collect value ('\\' : escaped : remaining) = collect (escaped : '\\' : value) remaining
    collect value ('"' : remaining) = Just (reverse value, remaining)
    collect value (character : remaining) = collect (character : value) remaining
parseSwiftQuotedString _ = Nothing

dropSwiftString :: String -> String
dropSwiftString [] = []
dropSwiftString ('\\' : _escaped : rest) = dropSwiftString rest
dropSwiftString ('"' : rest) = rest
dropSwiftString (_character : rest) = dropSwiftString rest

stripSwiftComments :: String -> String
stripSwiftComments = collect 0 False
  where
    collect :: Int -> Bool -> String -> String
    collect _ _ [] = []
    collect blockDepth inString ('/' : '*' : rest)
        | not inString = ' ' : ' ' : collect (blockDepth + 1) False rest
    collect blockDepth inString ('*' : '/' : rest)
        | not inString && blockDepth > 0 = ' ' : ' ' : collect (blockDepth - 1) False rest
    collect blockDepth inString ('/' : '/' : rest)
        | not inString && blockDepth == 0 = ' ' : ' ' : stripSwiftLineComment rest
    collect blockDepth True ('\\' : escaped : rest) = '\\' : escaped : collect blockDepth True rest
    collect blockDepth inString ('"' : rest)
        | blockDepth == 0 = '"' : collect blockDepth (not inString) rest
    collect blockDepth inString (character : rest)
        | blockDepth > 0 = preserveSwiftLineBreak character : collect blockDepth inString rest
        | otherwise = character : collect blockDepth inString rest

    stripSwiftLineComment [] = []
    stripSwiftLineComment ('\n' : rest) = '\n' : collect 0 False rest
    stripSwiftLineComment ('\r' : rest) = '\r' : collect 0 False rest
    stripSwiftLineComment (_character : rest) = ' ' : stripSwiftLineComment rest

    preserveSwiftLineBreak character
        | character `elem` ['\n', '\r'] = character
        | otherwise = ' '

swiftPathToken :: String -> Maybe String
swiftPathToken path
    | isPortableAbsoluteSwiftPath path = Nothing
    | not (null path) && last path `elem` ['/', '\\'] = Nothing
    | null components = Nothing
    | lastComponent `elem` ["", ".", ".."] = Nothing
    | otherwise = Just (map toLower lastComponent)
  where
    components = wordsBy (`elem` ['/', '\\']) path
    lastComponent = last components

isPortableAbsoluteSwiftPath :: String -> Bool
isPortableAbsoluteSwiftPath [] = False
isPortableAbsoluteSwiftPath path@(first : rest) =
    isAbsolute path
        || first `elem` ['/', '\\']
        || case rest of
            ':' : _ -> isAlpha first
            _ -> False

readGradleDependencyTokens :: Package -> IO [String]
readGradleDependencyTokens pkg = do
    let settingsPath = packagePath pkg </> "settings.gradle.kts"
    exists <- doesFileExist settingsPath
    if not exists
        then pure []
        else do
            contents <- readFileStrict settingsPath
            pure
                ( nub
                    ( mapMaybe
                        (gradlePathToken pkg)
                        (gradleIncludeBuildValues (stripSwiftComments contents))
                    )
                )

gradleIncludeBuildValues :: String -> [String]
gradleIncludeBuildValues = collect Nothing
  where
    collect _ [] = []
    collect _ ('"' : rest) = collect (Just '"') (dropSwiftString rest)
    collect previous source@(character : rest)
        | gradleIdentifierBoundary previous source "includeBuild" =
            case parseGradleIncludeBuild (drop (length ("includeBuild" :: String)) source) of
                Just (path, remaining) -> path : collect Nothing remaining
                Nothing -> collect (Just character) rest
        | otherwise = collect (Just character) rest

gradleIdentifierBoundary :: Maybe Char -> String -> String -> Bool
gradleIdentifierBoundary previous source identifier =
    identifier `isPrefixOf` source
        && maybe True (not . isGradleIdentifierCharacter) previous
        && case drop (length identifier) source of
            next : _ -> not (isGradleIdentifierCharacter next)
            [] -> True

isGradleIdentifierCharacter :: Char -> Bool
isGradleIdentifierCharacter character = isAlphaNum character || character == '_'

parseGradleIncludeBuild :: String -> Maybe (String, String)
parseGradleIncludeBuild source = do
    afterOpening <- consumeSwiftCharacter '(' (dropWhile isSpace source)
    (path, afterString) <- parseSwiftQuotedString (dropWhile isSpace afterOpening)
    afterClosing <- consumeSwiftCharacter ')' (dropWhile isSpace afterString)
    pure (path, afterClosing)

gradlePathToken :: Package -> String -> Maybe String
gradlePathToken pkg path
    | null path = Nothing
    | '\\' `elem` path = Nothing
    | isPortableAbsoluteSwiftPath path = Nothing
    | otherwise =
        Just
            ( normalizeGradlePackagePath
                (packagePath pkg </> map portableSeparator path)
            )
  where
    portableSeparator character
        | character == '/' = pathSeparator
        | otherwise = character

normalizeGradlePackagePath :: FilePath -> String
normalizeGradlePackagePath =
    map toLower
        . joinPath
        . reverse
        . foldl collapse []
        . splitDirectories
        . normalise
  where
    collapse stack "." = stack
    collapse (top : rest) ".."
        | top /= ".." && not (isAbsolute top) = rest
    collapse stack component = component : stack

readDotnetDependencyTokens :: Package -> IO [String]
readDotnetDependencyTokens pkg = do
    projectFiles <- rootDotnetProjectFiles pkg
    fmap (sort . nub . concat) $
        forM projectFiles $ \projectFile -> do
            contents <- readFileStrict projectFile
            pure
                ( mapMaybe
                    (dotnetProjectPathToken projectFile)
                    (dotnetProjectReferenceIncludes contents)
                )

rootDotnetProjectFiles :: Package -> IO [FilePath]
rootDotnetProjectFiles pkg = do
    entries <- listDirectory (packagePath pkg)
    pure
        ( sort
            [ packagePath pkg </> entry
            | entry <- entries
            , map toLower (takeExtension entry) `elem` [".csproj", ".fsproj"]
            ]
        )

dotnetProjectReferenceIncludes :: String -> [String]
dotnetProjectReferenceIncludes = collect
  where
    collect source =
        case dropWhile (/= '<') source of
            [] -> []
            markup
                | "<!--" `isPrefixOf` markup -> collect (dropThroughXML "-->" (drop 4 markup))
                | "<![CDATA[" `isPrefixOf` markup -> collect (dropThroughXML "]]>" (drop 9 markup))
                | "<?" `isPrefixOf` markup -> collect (dropThroughXML "?>" (drop 2 markup))
                | "<!" `isPrefixOf` markup -> collect (dropThroughXML ">" (drop 2 markup))
                | otherwise ->
                    case parseXMLStartTag markup of
                        Just ("ProjectReference", attributes, remaining) ->
                            case xmlLiteralAttribute "Include" attributes of
                                Just include -> include : collect remaining
                                Nothing -> collect remaining
                        Just (_, _, remaining) -> collect remaining
                        Nothing -> collect (drop 1 markup)

dropThroughXML :: String -> String -> String
dropThroughXML marker = go
  where
    go [] = []
    go source@(_ : rest)
        | marker `isPrefixOf` source = drop (length marker) source
        | otherwise = go rest

parseXMLStartTag :: String -> Maybe (String, String, String)
parseXMLStartTag ('<' : first : rest)
    | first `notElem` ['/', '!', '?'] = do
        let (name, afterName) = span isXMLNameCharacter (first : rest)
        if null name
            then Nothing
            else do
                (attributes, remaining) <- takeXMLTagAttributes Nothing [] afterName
                pure (name, attributes, remaining)
parseXMLStartTag _ = Nothing

takeXMLTagAttributes :: Maybe Char -> String -> String -> Maybe (String, String)
takeXMLTagAttributes _ _ [] = Nothing
takeXMLTagAttributes quote collected (character : rest) =
    case quote of
        Just delimiter
            | character == delimiter ->
                takeXMLTagAttributes Nothing (character : collected) rest
            | otherwise ->
                takeXMLTagAttributes quote (character : collected) rest
        Nothing
            | character `elem` ['\'', '"'] ->
                takeXMLTagAttributes (Just character) (character : collected) rest
            | character == '>' -> Just (reverse collected, rest)
            | otherwise -> takeXMLTagAttributes Nothing (character : collected) rest

isXMLNameCharacter :: Char -> Bool
isXMLNameCharacter character =
    isAlphaNum character || character `elem` ['_', ':', '-', '.']

xmlLiteralAttribute :: String -> String -> Maybe String
xmlLiteralAttribute wanted = collect . dropWhile isSpace
  where
    collect [] = Nothing
    collect ('/' : _) = Nothing
    collect source =
        let (name, afterName) = span isXMLNameCharacter source
            assignment = dropWhile isSpace afterName
         in if null name
                then collect (dropWhile isSpace (drop 1 source))
                else case assignment of
                    '=' : rawValue ->
                        case parseXMLQuotedValue (dropWhile isSpace rawValue) of
                            Just (value, remaining)
                                | name == wanted -> Just value
                                | otherwise -> collect (dropWhile isSpace remaining)
                            Nothing -> Nothing
                    _ -> collect assignment

parseXMLQuotedValue :: String -> Maybe (String, String)
parseXMLQuotedValue (quote : rest)
    | quote `elem` ['\'', '"'] =
        case break (== quote) rest of
            (value, _ : remaining) -> Just (value, remaining)
            _ -> Nothing
parseXMLQuotedValue _ = Nothing

dotnetProjectPathToken :: FilePath -> String -> Maybe String
dotnetProjectPathToken projectFile path
    | null path = Nothing
    | any (`elem` ("*?#&" :: String)) path = Nothing
    | "$(" `isInfixOf` path = Nothing
    | isPortableAbsoluteSwiftPath path = Nothing
    | otherwise =
        Just
            ( normalizeDotnetProjectPath
                (takeDirectory projectFile </> map portableSeparator path)
            )
  where
    portableSeparator character
        | character `elem` ['/', '\\'] = pathSeparator
        | otherwise = character

normalizeDotnetProjectPath :: FilePath -> String
normalizeDotnetProjectPath = normalizeGradlePackagePath

readGenericManifestTokens :: Package -> IO [String]
readGenericManifestTokens pkg = do
    let manifestCandidates =
            [ "pyproject.toml"
            , "package.json"
            , "Cargo.toml"
            , "go.mod"
            , "mix.exs"
            , "mix.lock"
            , "Package.swift"
            , "pom.xml"
            , "settings.gradle.kts"
            , "build.gradle"
            , "build.gradle.kts"
            , "Makefile.PL"
            , "cpanfile"
            , "project.clj"
            , "deps.edn"
            ]
    entries <- listDirectory (packagePath pkg)
    let rootFiles =
            [ packagePath pkg </> entry
            | entry <- entries
            , entry `elem` manifestCandidates || takeExtension entry `elem` [".cabal", ".gemspec", ".rockspec", ".csproj", ".fsproj", ".sln"]
            ]
    existingFiles <- filterM doesFileExist rootFiles
    fmap (nub . concat) $
        forM existingFiles $ \path -> do
            contents <- readFileStrict path
            pure (tokenize contents)

readLuaDependencyTokens :: Package -> IO [String]
readLuaDependencyTokens pkg = do
    entries <- listDirectory (packagePath pkg)
    let rockspecPaths =
            sort
                [ packagePath pkg </> entry
                | entry <- entries
                , map toLower (takeExtension entry) == ".rockspec"
                ]
    fmap (nub . concat) $
        forM rockspecPaths $ \path -> do
            contents <- readRockspecUtf8 pkg path
            pure (concatMap tokenize (luaDependencyValues contents))

luaDependencyValues :: String -> [String]
luaDependencyValues = collect False . lines
  where
    collect _ [] = []
    collect inside (line : rest)
        | inside =
            quotedValues line
                ++ if closesTable line then [] else collect True rest
        | otherwise =
            case dependencyTableRemainder line of
                Nothing -> collect False rest
                Just remainder ->
                    quotedValues remainder
                        ++ if closesTable remainder then [] else collect True rest

dependencyTableRemainder :: String -> Maybe String
dependencyTableRemainder line =
    let uncommented = stripLuaComment line
        (field, assignment) = break (== '=') uncommented
        afterAssignment = drop 1 assignment
        afterOpeningBrace = drop 1 (dropWhile (/= '{') afterAssignment)
     in if map toLower (trim field) == "dependencies"
            && not (null assignment)
            && '{' `elem` afterAssignment
            then Just afterOpeningBrace
            else Nothing

quotedValues :: String -> [String]
quotedValues = extractQuotedValues . stripLuaComment

extractQuotedValues :: String -> [String]
extractQuotedValues = go
  where
    go [] = []
    go (character : rest)
        | character `elem` ['"', '\''] =
            let (value, remaining) = takeQuoted character rest
             in value : go remaining
        | otherwise = go rest

    takeQuoted _ [] = ([], [])
    takeQuoted quote ('\\' : escaped : rest) =
        let (value, remaining) = takeQuoted quote rest
         in ('\\' : escaped : value, remaining)
    takeQuoted quote (character : rest)
        | character == quote = ([], rest)
        | otherwise =
            let (value, remaining) = takeQuoted quote rest
             in (character : value, remaining)

closesTable :: String -> Bool
closesTable = elem '}' . stripLuaComment

stripLuaComment :: String -> String
stripLuaComment = go Nothing
  where
    go _ [] = []
    go Nothing ('-' : '-' : _) = []
    go quoteState ('\\' : escaped : rest) =
        '\\' : escaped : go quoteState rest
    go Nothing (character : rest)
        | character `elem` ['"', '\''] = character : go (Just character) rest
        | otherwise = character : go Nothing rest
    go (Just quote) (character : rest)
        | character == quote = character : go Nothing rest
        | otherwise = character : go (Just quote) rest

readRockspecUtf8 :: Package -> FilePath -> IO String
readRockspecUtf8 pkg path = do
    bytes <- BS.readFile path
    case TextEncoding.decodeUtf8' bytes of
        Left _ ->
            throwIO
                MetadataEncodingError
                    { metadataErrorCode = "METADATA_INVALID_UTF8"
                    , metadataErrorPackage = packageName pkg
                    , metadataErrorManifest = repositoryRelativeManifest pkg path
                    , metadataErrorEncoding = "UTF-8"
                    }
        Right contents -> pure (Text.unpack contents)

repositoryRelativeManifest :: Package -> FilePath -> FilePath
repositoryRelativeManifest pkg path =
    intercalate
        "/"
        [ "code"
        , "packages"
        , packageName pkg
        , takeFileName path
        ]

tokenize :: String -> [String]
tokenize contents =
    filter (not . null) $
        map
            (map toLower)
            (wordsBy (not . isTokenChar) contents)

isTokenChar :: Char -> Bool
isTokenChar char = isAlphaNum char || char `elem` "-_./"

wordsBy :: (Char -> Bool) -> String -> [String]
wordsBy predicate input =
    case dropWhile predicate input of
        [] -> []
        remaining ->
            let (word, rest) = break predicate remaining
             in word : wordsBy predicate rest

hashPackages :: [Package] -> IO (Map String String)
hashPackages packages =
    fmap Map.fromList $
        forM packages $ \pkg -> do
            digest <- hashPackage pkg `catch` handleHashFailure pkg
            pure (packageName pkg, digest)
  where
    handleHashFailure :: Package -> IOException -> IO String
    handleHashFailure pkg _ = throwIO (PackageHashError (packageName pkg))

hashPackage :: Package -> IO String
hashPackage pkg = do
    (files, directories) <- packageRelevantFiles pkg
    (context, _) <- foldM hashSourceFile (sha256Init, 0) files
    mapM_ validateDirectorySnapshot directories
    pure (sha256FinalizeHex context)

hashSourceSnapshot :: [(String, BS.ByteString)] -> String
hashSourceSnapshot inputs =
    sha256FinalizeHex
        ( foldl
            (\context (identity, contents) ->
                sha256Update
                    (appendSourceFramePrefix context identity (fromIntegral (BS.length contents)))
                    contents)
            sha256Init
            (sortOn (TextEncoding.encodeUtf8 . Text.pack . fst) inputs)
        )

maximumSourceCandidates :: Int
maximumSourceCandidates = 100000

maximumSelectedSourceInputs :: Int
maximumSelectedSourceInputs = 50000

maximumSourceFileBytes :: Integer
maximumSourceFileBytes = 64 * 1024 * 1024

maximumPackageSourceBytes :: Integer
maximumPackageSourceBytes = 1024 * 1024 * 1024

sourceReadChunkBytes :: Int
sourceReadChunkBytes = 8192

normalizeRelativePath :: FilePath -> FilePath
normalizeRelativePath = map (\character -> if isPathSeparator character then '/' else character)

data DirectorySnapshot = DirectorySnapshot FilePath UTCTime [FilePath]

packageRelevantFiles :: Package -> IO ([(String, FilePath)], [DirectorySnapshot])
packageRelevantFiles pkg = do
    (packageRoot, sourceLanguage) <- packageSourceProfile pkg
    rootLinked <- pathIsSymbolicLink (packagePath pkg)
    when rootLinked (sourceHashFailure "SOURCE_HASH_LINK_REJECTED")
    (allFiles, allCandidates, directories, _) <- collectFilesRecursively (packagePath pkg) 0
    candidateIdentities <- forM allCandidates $ \path -> do
        let relative = normalizeRelativePath (makeRelative (packagePath pkg) path)
        normalized <- validateSourceRelativePath relative
        pure (packageRoot ++ "/" ++ normalized, path)
    _ <- validateSourceIdentities candidateIdentities
    (selectedReversed, _) <- foldM (selectFile packageRoot sourceLanguage) ([], 0) allFiles
    checked <- validateSourceIdentities (reverse selectedReversed)
    pure (sortOn (TextEncoding.encodeUtf8 . Text.pack . fst) checked, directories)
  where
    selectFile packageRoot sourceLanguage (selected, selectedCount) path = do
        let relative = normalizeRelativePath (makeRelative (packagePath pkg) path)
        normalized <- validateSourceRelativePath relative
        include <-
            either sourceHashFailure pure
                (selectLanguageSourceInput sourceLanguage packageRoot normalized)
        if include
            then do
                let nextCount = selectedCount + 1
                when (nextCount > maximumSelectedSourceInputs) (sourceHashFailure "SOURCE_HASH_LIMIT_EXCEEDED")
                pure ((packageRoot ++ "/" ++ normalized, path) : selected, nextCount)
            else pure (selected, selectedCount)

collectFilesRecursively :: FilePath -> Int -> IO ([FilePath], [FilePath], [DirectorySnapshot], Int)
collectFilesRecursively root initialCount = do
    modified <- getModificationTime root
    entries <- sort <$> listDirectory root
    (files, candidates, snapshots, finalCount) <- foldM visit ([], [], [], initialCount) entries
    pure (reverse files, reverse candidates, DirectorySnapshot root modified entries : snapshots, finalCount)
  where
    visit (files, candidates, snapshots, count) entry = do
            let path = root </> entry
            let nextCount = count + 1
            when (nextCount > maximumSourceCandidates) (sourceHashFailure "SOURCE_HASH_LIMIT_EXCEEDED")
            linked <- pathIsSymbolicLink path
            if linked
                then pure (files, path : candidates, snapshots, nextCount)
                else do
                    isDirectory <- doesDirectoryExist path
                    if isDirectory
                        then
                            if entry `elem` generatedDirectoryComponents
                                then pure (files, path : candidates, snapshots, nextCount)
                                else do
                                    (nestedFiles, nestedCandidates, nestedSnapshots, nestedCount) <-
                                        collectFilesRecursively path nextCount
                                    pure
                                        ( reverse nestedFiles ++ files
                                        , reverse nestedCandidates ++ path : candidates
                                        , nestedSnapshots ++ snapshots
                                        , nestedCount
                                        )
                        else pure (path : files, path : candidates, snapshots, nextCount)

validateDirectorySnapshot :: DirectorySnapshot -> IO ()
validateDirectorySnapshot (DirectorySnapshot path expectedModified expectedEntries) = do
    linked <- pathIsSymbolicLink path
    when linked (sourceHashFailure "SOURCE_HASH_LINK_REJECTED")
    actualModified <- getModificationTime path
    actualEntries <- sort <$> listDirectory path
    when
        (actualModified /= expectedModified || actualEntries /= expectedEntries)
        (sourceHashFailure "SOURCE_HASH_FILE_UNSTABLE")

repositoryPackagePath :: Package -> IO String
repositoryPackagePath pkg =
    case wordsBy (== '/') (packageName pkg) of
        [language, name]
            | language == packageLanguage pkg && not (null name) ->
                validateIdentity ("code/packages/" ++ language ++ "/" ++ name)
        [language, "programs", name]
            | language == packageLanguage pkg && not (null name) ->
                validateIdentity ("code/programs/" ++ language ++ "/" ++ name)
        "adj" : segments@(_ : _ : _)
            | packageLanguage pkg == "adj" && all (not . null) segments ->
                validateIdentity ("code/packages/" ++ packageName pkg)
        _ -> sourceHashFailure "SOURCE_HASH_PATH_INVALID"
  where
    validateIdentity identity = do
        normalized <- validateSourceRelativePath identity
        if normalized == identity
            then pure identity
            else sourceHashFailure "SOURCE_HASH_PATH_INVALID"

-- Site packages intentionally keep their historical unknown/* graph identity.
-- Source hashing may borrow the TypeScript selector only when the actual path
-- is one exact registry-owned code/sites root relative to its repository.
packageSourceProfile :: Package -> IO (String, String)
packageSourceProfile pkg
    | packageLanguage pkg == "unknown" = do
        maybePackageRoot <- repositoryRelativeSiteRoot (packagePath pkg)
        case maybePackageRoot of
            Just packageRoot
                | registeredPackageExactRoot "typescript" packageRoot ->
                    pure (packageRoot, "typescript")
            _ -> conventionalProfile
    | otherwise = conventionalProfile
  where
    conventionalProfile = do
        packageRoot <- repositoryPackagePath pkg
        pure (packageRoot, packageLanguage pkg)

repositoryRelativeSiteRoot :: FilePath -> IO (Maybe String)
repositoryRelativeSiteRoot path = do
    canonicalPackage <- canonicalizePath path
    maybeRepositoryRoot <- findRepoRoot (Just canonicalPackage)
    case maybeRepositoryRoot of
        Nothing -> pure Nothing
        Just repositoryRoot -> do
            canonicalRepository <- canonicalizePath repositoryRoot
            let relative = normalizeRelativePath (makeRelative canonicalRepository canonicalPackage)
            pure $
                case wordsBy (== '/') relative of
                    ["code", "sites", site]
                        | not (null site) -> Just relative
                    _ -> Nothing

validateSourceRelativePath :: String -> IO String
validateSourceRelativePath relative =
    case normalizeTrackedArtifactPath relative of
        Right normalized
            | normalized == relative
                && relative /= "."
                && TrackedUnicode.nfc relative == relative
                && not (any invalidUnicodeScalar relative) -> pure normalized
        _ -> sourceHashFailure "SOURCE_HASH_PATH_INVALID"
  where
    invalidUnicodeScalar character =
        let value = ord character
         in value >= 0xD800 && value <= 0xDFFF

validateSourceIdentities :: [(String, FilePath)] -> IO [(String, FilePath)]
validateSourceIdentities items = do
    (_, accepted) <- foldM register (Map.empty, []) items
    pure (reverse accepted)
  where
    register (identities, accepted) item@(identity, _) =
        let portableIdentity = TrackedUnicode.casefold (TrackedUnicode.nfc identity)
         in case Map.lookup portableIdentity identities of
                Just existing
                    | existing /= identity -> sourceHashFailure "SOURCE_HASH_PATH_COLLISION"
                _ -> pure (Map.insert portableIdentity identity identities, item : accepted)

hashSourceFile :: (Sha256Context, Integer) -> (String, FilePath) -> IO (Sha256Context, Integer)
hashSourceFile (context, packageBytes) (identity, path) = do
    linked <- pathIsSymbolicLink path
    when linked (sourceHashFailure "SOURCE_HASH_LINK_REJECTED")
    beforeSize <- getFileSize path
    when (beforeSize < 0) (sourceHashFailure "SOURCE_HASH_FILE_UNSTABLE")
    beforeModified <- getModificationTime path
    when (beforeSize > maximumSourceFileBytes) (sourceHashFailure "SOURCE_HASH_LIMIT_EXCEEDED")
    let nextPackageBytes = packageBytes + beforeSize
    when (nextPackageBytes > maximumPackageSourceBytes) (sourceHashFailure "SOURCE_HASH_LIMIT_EXCEEDED")
    let framedContext = appendSourceFramePrefix context identity (fromIntegral beforeSize)
    (hashedContext, bytesRead) <-
        withBinaryFile path ReadMode $ \handle -> do
            openedSize <- hFileSize handle
            when (openedSize /= beforeSize) (sourceHashFailure "SOURCE_HASH_FILE_UNSTABLE")
            hashSourceChunks handle framedContext beforeSize 0
    afterSize <- getFileSize path
    afterModified <- getModificationTime path
    when
        (bytesRead /= beforeSize || afterSize /= beforeSize || afterModified /= beforeModified)
        (sourceHashFailure "SOURCE_HASH_FILE_UNSTABLE")
    pure (hashedContext, nextPackageBytes)

hashSourceChunks :: Handle -> Sha256Context -> Integer -> Integer -> IO (Sha256Context, Integer)
hashSourceChunks handle context remaining bytesRead =
    if remaining == 0
        then do
            extra <- BS.hGet handle 1
            when (not (BS.null extra)) (sourceHashFailure "SOURCE_HASH_FILE_UNSTABLE")
            pure (context, bytesRead)
        else do
            chunk <- BS.hGet handle (fromIntegral (min (fromIntegral sourceReadChunkBytes) remaining))
            when (BS.null chunk) (sourceHashFailure "SOURCE_HASH_FILE_UNSTABLE")
            let nextContext = sha256Update context chunk
                chunkLength = fromIntegral (BS.length chunk)
            nextContext `seq` hashSourceChunks handle nextContext (remaining - chunkLength) (bytesRead + chunkLength)

word64Bytes :: Word64 -> BS.ByteString
word64Bytes value =
    BS.pack
        [ fromIntegral (value `shiftR` 56)
        , fromIntegral (value `shiftR` 48)
        , fromIntegral (value `shiftR` 40)
        , fromIntegral (value `shiftR` 32)
        , fromIntegral (value `shiftR` 24)
        , fromIntegral (value `shiftR` 16)
        , fromIntegral (value `shiftR` 8)
        , fromIntegral value
        ]

appendSourceFramePrefix :: Sha256Context -> String -> Word64 -> Sha256Context
appendSourceFramePrefix context identity contentLength =
    sha256Update
        (sha256Update
            (sha256Update context (word64Bytes (fromIntegral (BS.length identityBytes))))
            identityBytes)
        (word64Bytes contentLength)
  where
    identityBytes = TextEncoding.encodeUtf8 (Text.pack identity)

sourceHashFailure :: String -> IO a
sourceHashFailure = throwIO . userError

hashDependencyClosure :: DG.DirectedGraph -> Map String String -> String -> String
hashDependencyClosure graph packageHashes pkgName =
    fallbackHash $
        concat
            [ dep ++ ":" ++ Map.findWithDefault "" dep packageHashes ++ "\n"
            | dep <- DG.transitivePredecessors pkgName graph
            ]

fallbackHash :: String -> String
fallbackHash =
    show
        . foldl
            (\acc char -> (acc * 16777619 + ord char) `mod` 2147483647)
            (2166136261 :: Int)

loadCache :: FilePath -> IO BuildCache
loadCache path = do
    exists <- doesFileExist path
    if not exists
        then pure emptyCache
        else do
            contents <- readFileStrict path
            pure (fromMaybe emptyCache (readMaybe contents))

saveCache :: FilePath -> BuildCache -> IO ()
saveCache path cache = do
    createDirectoryIfMissing True (takeDirectory path)
    writeFile path (show cache)

emptyCache :: BuildCache
emptyCache = BuildCache Map.empty

putCacheEntry :: BuildCache -> String -> String -> String -> BuildCache
putCacheEntry cache pkgName pkgHash depHash =
    cache
        { cacheEntries =
            Map.insert
                pkgName
                CacheEntry
                    { cachePackageHash = pkgHash
                    , cacheDependencyHash = depHash
                    }
                (cacheEntries cache)
        }

needsBuild :: BuildCache -> String -> String -> String -> Bool
needsBuild cache pkgName pkgHash depHash =
    case Map.lookup pkgName (cacheEntries cache) of
        Nothing -> True
        Just entry ->
            cachePackageHash entry /= pkgHash || cacheDependencyHash entry /= depHash

detectAffectedPackages :: FilePath -> String -> [Package] -> DG.DirectedGraph -> IO (Maybe (Set String))
detectAffectedPackages repoRoot diffBase packages graph = do
    let diffPaths = ["diff", "--no-renames", "--name-only", "-z"]
    diffBaseFiles <- gitPaths repoRoot (diffPaths ++ [diffBase ++ "...HEAD", "--"])
    worktreeFiles <- gitPaths repoRoot diffPaths
    untrackedFiles <- gitPaths repoRoot ["ls-files", "-z", "--others", "--exclude-standard"]
    case diffBaseFiles of
        Nothing -> pure Nothing
        Just committed -> do
            let changedRelative = nub (committed ++ fromMaybe [] worktreeFiles ++ fromMaybe [] untrackedFiles)
            changedAbsolute <- mapM (canonicalizeIfExists . (repoRoot </>)) changedRelative
            let directHits =
                    Set.fromList
                        [ packageName pkg
                        | pkg <- packages
                        , absPath <- changedAbsolute
                        , isWithinPath (packagePath pkg) absPath
                        ]
            pure
                (Just
                    (Set.unions
                        [ Set.insert pkgName (Set.fromList (DG.transitiveDependents pkgName graph))
                        | pkgName <- Set.toList directHits
                        ]
                    )
                )

-- | Run a git command that lists NUL-terminated paths (@-z@).
--
-- Without @-z@ git wraps any path holding non-ASCII bytes, a double quote, a
-- backslash or a control character in quotes and C-escapes it. Such a string
-- starts with a quote, falls inside no package directory, and the package is
-- silently skipped. The diff commands also pass @--no-renames@, which lists a
-- rename as its old path and its new path, so both owners are rebuilt. A
-- command naming a revision ends with @--@: without it, a committed file named
-- like that revision makes git refuse to answer.
--
-- The output is read as bytes: spaces and newlines are legal parts of a name,
-- and a text-mode read could fail outright on a non-ASCII name in the C locale.
gitPaths :: FilePath -> [String] -> IO (Maybe [FilePath])
gitPaths cwdRoot arguments = do
    (_, stdoutPipe, _, processHandle) <-
        createProcess (proc "git" arguments){cwd = Just cwdRoot, std_out = CreatePipe}
    output <- maybe (pure BS.empty) BS.hGetContents stdoutPipe
    exitCode <- waitForProcess processHandle
    case exitCode of
        ExitFailure _ -> pure Nothing
        ExitSuccess
            | BS.null output -> pure (Just [])
            -- Output not ending in NUL was cut short. A partial list would
            -- silently skip packages, so it counts as a failed command.
            | BS.last output /= 0 -> pure Nothing
            | otherwise ->
                Just <$> mapM decodeGitPath (filter (not . BS.null) (BS.split 0 output))

-- | Turn git's path bytes into the same 'FilePath' the directory listing that
-- discovered the packages would produce. Windows names are Unicode, which git
-- prints as UTF-8; elsewhere GHC's file system encoding round-trips any byte.
decodeGitPath :: BS.ByteString -> IO FilePath
decodeGitPath bytes
    | SystemInfo.os == "mingw32" =
        pure (Text.unpack (TextEncoding.decodeUtf8With lenientDecode bytes))
    | otherwise = do
        encoding <- getFileSystemEncoding
        BS.useAsCStringLen bytes (GHC.Foreign.peekCStringLen encoding)

canonicalizeIfExists :: FilePath -> IO FilePath
canonicalizeIfExists path = do
    exists <- doesFileExist path
    isDirectory <- doesDirectoryExist path
    if exists || isDirectory
        then canonicalizePath path
        else pure (normalise path)

isWithinPath :: FilePath -> FilePath -> Bool
isWithinPath parent child =
    let normalizedParent = addTrailingPathSeparator (normalise parent)
        normalizedChild = normalise child
        relative = makeRelative normalizedParent normalizedChild
     in not (".." `isPrefixOf` relative) && relative /= "." && not (isAbsolute relative)

writePlan ::
       FilePath
    -> String
    -> FilePath
    -> [Package]
    -> BuildCache
    -> Map String String
    -> Map String String
    -> DG.DirectedGraph
    -> Config
    -> Maybe (Set String)
    -> IO ()
writePlan path timestamp repoRoot packages cache packageHashes dependencyHashes graph cfg affectedSet = do
    let items =
            [ PlanItem
                { planPackageName = packageName pkg
                , planLanguage = packageLanguage pkg
                , planPath = packagePath pkg
                , planBuildFile = packageBuildFile pkg
                , planCommands = packageBuildCommands pkg
                , planReason = reason
                }
            | pkg <- packages
            , Just reason <- [buildReason cache packageHashes dependencyHashes cfg affectedSet graph pkg]
            ]
    createDirectoryIfMissing True (takeDirectory path)
    writeFile
        path
        (planDocumentJson
            PlanDocument
                { planGeneratedAt = timestamp
                , planRepoRoot = repoRoot
                , planPackages = items
                }
        )

buildReason ::
       BuildCache
    -> Map String String
    -> Map String String
    -> Config
    -> Maybe (Set String)
    -> DG.DirectedGraph
    -> Package
    -> Maybe String
buildReason cache packageHashes dependencyHashes cfg affectedSet _graph pkg
    | configForce cfg = Just "force"
    | otherwise =
        case affectedSet of
            Just affected ->
                if packageName pkg `Set.member` affected
                    then Just "git-diff"
                    else Nothing
            Nothing ->
                if needsBuild cache pkgName pkgHash depHash
                    then Just "cache-miss"
                    else Nothing
  where
    pkgName = packageName pkg
    pkgHash = Map.findWithDefault "" pkgName packageHashes
    depHash = Map.findWithDefault "" pkgName dependencyHashes

executeBuilds ::
       [Package]
    -> DG.DirectedGraph
    -> BuildCache
    -> Map String String
    -> Map String String
    -> Config
    -> Maybe (Set String)
    -> IO [BuildResult]
executeBuilds packages graph cache packageHashes dependencyHashes cfg affectedSet =
    case DG.independentGroups graph of
        Left DG.CycleError ->
            pure
                [ BuildResult
                    { resultPackageName = packageName pkg
                    , resultStatus = "failed"
                    , resultDurationSeconds = 0
                    , resultStdout = ""
                    , resultStderr = "cycle detected in dependency graph"
                    , resultReturnCode = 1
                    }
                | pkg <- packages
                ]
        Left (DG.NodeNotFound missingNode) ->
            pure
                [ BuildResult
                    { resultPackageName = packageName pkg
                    , resultStatus = "failed"
                    , resultDurationSeconds = 0
                    , resultStdout = ""
                    , resultStderr = "node not found in dependency graph: " ++ missingNode
                    , resultReturnCode = 1
                    }
                | pkg <- packages
                ]
        Right groups -> do
            let packageMap = Map.fromList [(packageName pkg, pkg) | pkg <- packages]
            defaultJobs <- getNumCapabilities
            let maxJobs = max 1 (fromMaybe defaultJobs (configJobs cfg))
            foldM
                (\results level -> do
                    levelResults <- runLevel packageMap results maxJobs level
                    pure (results ++ levelResults)
                )
                []
                groups
  where
    runLevel packageMap priorResults maxJobs level = do
        let failedPackages =
                Set.fromList
                    [ resultPackageName result
                    | result <- priorResults
                    , resultStatus result == "failed"
                    ]
        let decisions =
                mapMaybe
                    (\pkgName -> do
                        pkg <- Map.lookup pkgName packageMap
                        let deps = Set.fromList (DG.transitivePredecessors pkgName graph)
                        if not (Set.null (Set.intersection deps failedPackages))
                            then
                                Just
                                    ( Left
                                        BuildResult
                                            { resultPackageName = pkgName
                                            , resultStatus = "dep-skipped"
                                            , resultDurationSeconds = 0
                                            , resultStdout = ""
                                            , resultStderr = ""
                                            , resultReturnCode = 0
                                            }
                                    )
                            else
                                case buildReason cache packageHashes dependencyHashes cfg affectedSet graph pkg of
                                    Nothing ->
                                        Just
                                            ( Left
                                                BuildResult
                                                    { resultPackageName = pkgName
                                                    , resultStatus = "skipped"
                                                    , resultDurationSeconds = 0
                                                    , resultStdout = ""
                                                    , resultStderr = ""
                                                    , resultReturnCode = 0
                                                    }
                                            )
                                    Just _
                                        | configDryRun cfg ->
                                            Just
                                                ( Left
                                                    BuildResult
                                                        { resultPackageName = pkgName
                                                        , resultStatus = "would-build"
                                                        , resultDurationSeconds = 0
                                                        , resultStdout = ""
                                                        , resultStderr = ""
                                                        , resultReturnCode = 0
                                                        }
                                                )
                                        | otherwise -> Just (Right pkg)
                    )
                    level
        let immediate = [result | Left result <- decisions]
        let toRun = [pkg | Right pkg <- decisions]
        built <- runInChunks maxJobs toRun
        pure (immediate ++ built)

    runInChunks _ [] = pure []
    runInChunks maxJobs pkgs = do
        let (chunk, rest) = splitAt maxJobs pkgs
        builtChunk <- mapM runPackageBuild chunk
        remainder <- runInChunks maxJobs rest
        pure (builtChunk ++ remainder)

runPackageBuild :: Package -> IO BuildResult
runPackageBuild pkg = do
    start <- getCurrentTime
    outcomes <- mapM (runShellCommand (packagePath pkg)) (packageBuildCommands pkg)
    end <- getCurrentTime
    let stdoutText = concatMap (\(_, out, _) -> out) outcomes
    let stderrText = concatMap (\(_, _, err) -> err) outcomes
    case listToMaybe [(code, out, err) | (code@(ExitFailure _), out, err) <- outcomes] of
        Just (ExitFailure returnCode, _, _) ->
            pure
                BuildResult
                    { resultPackageName = packageName pkg
                    , resultStatus = "failed"
                    , resultDurationSeconds = realToFrac (diffUTCTime end start)
                    , resultStdout = stdoutText
                    , resultStderr = stderrText
                    , resultReturnCode = returnCode
                    }
        _ ->
            pure
                BuildResult
                    { resultPackageName = packageName pkg
                    , resultStatus = "built"
                    , resultDurationSeconds = realToFrac (diffUTCTime end start)
                    , resultStdout = stdoutText
                    , resultStderr = stderrText
                    , resultReturnCode = 0
                    }

runShellCommand :: FilePath -> String -> IO (ExitCode, String, String)
runShellCommand cwdRoot commandText =
    if hostOS == "mingw32"
        then readCreateProcessWithExitCode ((proc "cmd" ["/C", commandText]){cwd = Just cwdRoot}) ""
        else readCreateProcessWithExitCode ((proc "sh" ["-c", commandText]){cwd = Just cwdRoot}) ""

renderResults :: [BuildResult] -> IO ()
renderResults results = do
    let statusLine result =
            resultPackageName result
                ++ " ["
                ++ resultStatus result
                ++ "] ("
                ++ show (realToFrac (resultDurationSeconds result) :: Double)
                ++ "s)"
    mapM_ (putStrLn . statusLine) results
    let builtCount = length [() | result <- results, resultStatus result == "built"]
    let skippedCount = length [() | result <- results, resultStatus result `elem` ["skipped", "dep-skipped", "would-build"]]
    let failedCount = length [() | result <- results, resultStatus result == "failed"]
    putStrLn ""
    putStrLn
        ("Summary: built="
            ++ show builtCount
            ++ ", skipped="
            ++ show skippedCount
            ++ ", failed="
            ++ show failedCount
        )

currentTimestamp :: IO String
currentTimestamp = formatTime defaultTimeLocale "%Y-%m-%dT%H:%M:%SZ" <$> getCurrentTime

absolutizeWithin :: FilePath -> FilePath -> FilePath
absolutizeWithin root path
    | isAbsolute path = path
    | otherwise = root </> path

trim :: String -> String
trim = dropWhileEnd isWhitespace . dropWhile isWhitespace

isWhitespace :: Char -> Bool
isWhitespace char = char `elem` [' ', '\n', '\r', '\t']

dropWhileEnd :: (Char -> Bool) -> String -> String
dropWhileEnd predicate = reverse . dropWhile predicate . reverse

jsonString :: String -> String
jsonString value =
    "\"" ++ concatMap escape value ++ "\""
  where
    escape '"' = "\\\""
    escape '\\' = "\\\\"
    escape '\n' = "\\n"
    escape '\r' = "\\r"
    escape '\t' = "\\t"
    escape char = [char]

jsonArray :: [String] -> String
jsonArray values = "[" ++ intercalate ", " values ++ "]"

planItemJson :: PlanItem -> String
planItemJson item =
    "{"
        ++ intercalate
            ", "
            [ "\"package_name\": " ++ jsonString (planPackageName item)
            , "\"language\": " ++ jsonString (planLanguage item)
            , "\"path\": " ++ jsonString (planPath item)
            , "\"build_file\": " ++ jsonString (planBuildFile item)
            , "\"commands\": " ++ jsonArray (map jsonString (planCommands item))
            , "\"reason\": " ++ jsonString (planReason item)
            ]
        ++ "}"

planDocumentJson :: PlanDocument -> String
planDocumentJson document =
    "{\n"
        ++ "  \"generated_at\": "
        ++ jsonString (planGeneratedAt document)
        ++ ",\n  \"repo_root\": "
        ++ jsonString (planRepoRoot document)
        ++ ",\n  \"packages\": "
        ++ jsonArray (map planItemJson (planPackages document))
        ++ "\n}\n"

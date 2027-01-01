module GraphSpec (spec) where

import Control.Monad (forM_, when)
import Data.Bits (testBit)
import Data.Either (isLeft)
import Data.List (foldl', sort)
import Test.Hspec

import Graph
import qualified Data.Map.Strict as Map

spec :: Spec
spec = do
    describe "Graph" $ do
        it "reports an empty graph as acyclic" $ do
            hasCycle empty `shouldBe` False

        it "skips only the undirected parent edge across exact labels" $ do
            let path = addEdge "" "λ" 0 (addEdge "λ" "A" (-3) (addNode "a" empty))
            hasCycle path `shouldBe` False
            let triangle = addEdge "" "A" 0 path
            hasCycle triangle `shouldBe` True
            hasCycle path `shouldBe` False
            let Right removed = removeEdge "" "A" triangle
            hasCycle removed `shouldBe` False
            hasCycle (addEdge "A" "" 2 removed) `shouldBe` True

        it "finds an even cycle or a loop in any component" $ do
            let square = foldl' (\g (left, right) -> addEdge left right 0 g)
                    empty [("A", "B"), ("B", "C"), ("C", "D"), ("D", "A")]
            hasCycle square `shouldBe` True
            let isolated = addNode "isolated" empty
            hasCycle isolated `shouldBe` False
            let lateCycle = foldl' (\g (left, right) -> addEdge left right 0 g)
                    (addEdge "A" "B" 1 empty)
                    [("W", "X"), ("X", "Y"), ("Y", "Z"), ("Z", "W")]
            hasCycle lateCycle `shouldBe` True
            let decorated = setGraphProperty "name" (GraphString "loop") $
                    addEdgeWithProperties "" "" 0 (Map.singleton "tag" (GraphBool True)) isolated
            hasCycle decorated `shouldBe` True
            graphProperties decorated `shouldBe` Map.singleton "name" (GraphString "loop")
            edgeProperties "" "" decorated `shouldBe` Right
                (Map.fromList [("tag", GraphBool True), ("weight", GraphNumber 0)])
            let Right noLoop = removeEdge "" "" decorated
            hasCycle noLoop `shouldBe` False

        it "matches a separate union-find oracle for all looped four-node masks" $ do
            forM_ [0 .. 4] $ \count -> do
                let labels = take count ["", "λ", "A", "a"]
                let candidates = edgePairs labels
                forM_ ([0 .. (2 ^ length candidates) - 1] :: [Int]) $ \mask -> do
                    let selected = [pair | (index, pair) <- zip [0 ..] candidates,
                                            testBit mask index]
                    let graph = foldl' (\acc (left, right) -> addEdge left right
                            (if left == right then 0 else -2) acc)
                            (foldl' (flip addNode) empty labels) selected
                    when (not (cycleMatches labels selected graph)) $
                        expectationFailure ("cycle mask mismatch at n=" ++ show count ++
                            " mask=" ++ show mask)

        it "replays fixed seeded cycle mutations against the independent oracle" $ do
            forM_ [1 .. 32] replayCycleHistory

        it "rejects fabricated wrong cycle answers through the oracle comparator" $ do
            let labels = ["A", "B", "C"]
            let selected = [("A", "B"), ("B", "C"), ("A", "C")]
            cycleAnswerMatches labels selected False `shouldBe` False
            cycleAnswerMatches labels [] True `shouldBe` False
            let triangle = foldl' (\g (left, right) -> addEdge left right 0 g)
                    empty selected
            cycleMatches labels selected triangle `shouldBe` True

        it "traverses a deep acyclic path without stack growth" $ do
            let labels = map show ([0 .. 12000] :: [Int])
            let path = foldl' (\acc (left, right) -> addEdge left right 0 acc)
                    empty (zip labels (drop 1 labels))
            hasCycle path `shouldBe` False

        it "adds nodes and edges symmetrically" $ do
            let graph = addEdge "A" "B" 2.5 empty
            hasNode "A" graph `shouldBe` True
            hasEdge "A" "B" graph `shouldBe` True
            hasEdge "B" "A" graph `shouldBe` True
            edgeWeight "A" "B" graph `shouldBe` Right 2.5

        it "keeps a zero-weight edge distinct from an absent edge" $ do
            let graph = addEdge "A" "B" 0 empty
            hasEdge "A" "B" graph `shouldBe` True
            edgeWeight "A" "B" graph `shouldBe` Right 0
            edgeWeight "B" "A" graph `shouldBe` Right 0
            edges graph `shouldBe` [WeightedEdge "A" "B" 0]
            edgeProperties "A" "B" graph
                `shouldBe` Right (Map.singleton "weight" (GraphNumber 0))

        it "overwrites zero in adjacency and metadata without mutating the old graph" $ do
            let original = addEdge "A" "B" 5 empty
            let zero = addEdgeWithProperties "B" "A" 0
                    (Map.fromList [("role", GraphString "rail"), ("weight", GraphNumber 99)]) original
            edgeWeight "A" "B" original `shouldBe` Right 5
            edgeWeight "A" "B" zero `shouldBe` Right 0
            edges zero `shouldBe` [WeightedEdge "A" "B" 0]
            edgeProperties "B" "A" zero `shouldBe` Right
                (Map.fromList [("role", GraphString "rail"), ("weight", GraphNumber 0)])
            let negative = addEdge "A" "B" (-2) zero
            edgeWeight "B" "A" negative `shouldBe` Right (-2)
            edgeProperties "A" "B" negative `shouldBe` Right
                (Map.fromList [("role", GraphString "rail"), ("weight", GraphNumber (-2))])

        it "removes and re-adds a zero-weight self-loop" $ do
            let loop = addEdge "S" "S" 0 empty
            nodes loop `shouldBe` ["S"]
            neighbors "S" loop `shouldBe` Right ["S"]
            edges loop `shouldBe` [WeightedEdge "S" "S" 0]
            let Right removed = removeEdge "S" "S" loop
            hasEdge "S" "S" removed `shouldBe` False
            edgeWeight "S" "S" removed `shouldBe` Left "edge not found: S -- S"
            edgeProperties "S" "S" removed `shouldBe` Left "edge not found: S -- S"
            let restored = addEdge "S" "S" 0 removed
            edgeWeight "S" "S" restored `shouldBe` Right 0
            edges restored `shouldBe` [WeightedEdge "S" "S" 0]

        it "keeps the numeric property setter and weight reset semantics" $ do
            let initial = addEdge "A" "B" 7 empty
            let Right zero = setEdgeProperty "B" "A" "weight" (GraphNumber 0) initial
            edgeWeight "A" "B" zero `shouldBe` Right 0
            edgeProperties "A" "B" zero `shouldBe` Right
                (Map.singleton "weight" (GraphNumber 0))
            let Right reset = removeEdgeProperty "A" "B" "weight" zero
            edgeWeight "B" "A" reset `shouldBe` Right 1
            edgeProperties "A" "B" reset `shouldBe` Right
                (Map.singleton "weight" (GraphNumber 1))

        it "matches a separate finite edge-state model for all looped four-node masks" $ do
            forM_ [0 .. 4] $ \count -> do
                let labels = take count ["A", "B", "C", "D"]
                let candidates = edgePairs labels
                forM_ ([0 .. (2 ^ length candidates) - 1] :: [Int]) $ \mask -> do
                    let selected =
                            [ (pair, [0, -2.5, 3] !! (index `mod` 3))
                            | (index, pair) <- zip [0 ..] candidates
                            , testBit mask index
                            ]
                    let graph = foldl' (\acc ((left, right), weight) ->
                            addEdge left right weight acc)
                            (foldl' (flip addNode) empty labels) selected
                    let model = Map.fromList selected
                    when (not (modelMatches labels model graph)) $
                        expectationFailure ("finite model mismatch at n=" ++ show count ++
                            " mask=" ++ show mask)

        it "replays seeded add, overwrite, remove and loop histories against the model" $ do
            forM_ [1 .. 32] $ \seed -> replayHistory seed

        it "rejects a fabricated wrong zero-weight answer through the model predicate" $ do
            let labels = ["A", "B"]
            let wrong = addEdge "A" "B" 1 (foldl' (flip addNode) empty labels)
            modelMatches labels (Map.singleton ("A", "B") 0) wrong `shouldBe` False

        it "lists neighbors in sorted order" $ do
            let graph = addEdge "A" "C" 1 (addEdge "A" "B" 1 empty)
            neighbors "A" graph `shouldBe` Right ["B", "C"]

        it "removes edges and nodes" $ do
            let graph = addEdge "A" "B" 1 (addEdge "B" "C" 1 empty)
            fmap (hasEdge "A" "B") (removeEdge "A" "B" graph) `shouldBe` Right False
            fmap (hasNode "B") (removeNode "B" graph) `shouldBe` Right False

        it "tracks graph node and edge property bags" $ do
            let graph0 =
                    setGraphProperty "name" (GraphString "city-map") $
                        setGraphProperty "version" (GraphNumber 1) empty
            graphProperties graph0 `shouldBe` Map.fromList [("name", GraphString "city-map"), ("version", GraphNumber 1)]

            let graph1 = removeGraphProperty "version" graph0
            graphProperties graph1 `shouldBe` Map.fromList [("name", GraphString "city-map")]

            let graph2 =
                    addNodeWithProperties "A" (Map.fromList [("kind", GraphString "input")]) graph1
            let graph3 =
                    addNodeWithProperties "A" (Map.fromList [("trainable", GraphBool False)]) graph2
            let Right graph4 = setNodeProperty "A" "slot" (GraphNumber 0) graph3
            nodeProperties "A" graph4
                `shouldBe` Right
                    ( Map.fromList
                        [ ("kind", GraphString "input")
                        , ("trainable", GraphBool False)
                        , ("slot", GraphNumber 0)
                        ]
                    )

            let Right graph5 = removeNodeProperty "A" "slot" graph4
            nodeProperties "A" graph5
                `shouldBe` Right
                    (Map.fromList [("kind", GraphString "input"), ("trainable", GraphBool False)])

            let graph6 =
                    addEdgeWithProperties
                        "A"
                        "B"
                        2.5
                        (Map.fromList [("role", GraphString "distance")])
                        graph5
            edgeProperties "B" "A" graph6
                `shouldBe` Right
                    (Map.fromList [("role", GraphString "distance"), ("weight", GraphNumber 2.5)])

            let Right graph7 = setEdgeProperty "B" "A" "weight" (GraphNumber 7) graph6
            edgeWeight "A" "B" graph7 `shouldBe` Right 7
            let Right graph8 = setEdgeProperty "A" "B" "trainable" (GraphBool True) graph7
            let Right graph9 = removeEdgeProperty "A" "B" "role" graph8
            edgeProperties "A" "B" graph9
                `shouldBe` Right
                    (Map.fromList [("weight", GraphNumber 7), ("trainable", GraphBool True)])

type EdgeModel = Map.Map (String, String) Double

canonical :: String -> String -> (String, String)
canonical left right = if left <= right then (left, right) else (right, left)

edgePairs :: [String] -> [(String, String)]
edgePairs labels =
    [ (left, right)
    | (index, left) <- zip [0 ..] labels
    , right <- drop index labels
    ]

modelMatches :: [String] -> EdgeModel -> Graph -> Bool
modelMatches labels model graph =
    nodes graph == sort labels
        && sort (edges graph) == sort
            [ WeightedEdge left right weight
            | ((left, right), weight) <- Map.toList model
            ]
        && and
            [ hasEdge left right graph == Map.member key model
                && edgeWeight left right graph == expectedWeight left right key
                && edgeProperties left right graph == expectedProperties left right key
            | left <- labels
            , right <- labels
            , let key = canonical left right
            ]
        && and
            [ neighbors node graph == Right
                [ other
                | other <- labels
                , Map.member (canonical node other) model
                ]
            | node <- labels
            ]
  where
    expectedWeight left right key =
        maybe (Left (missing left right)) Right (Map.lookup key model)
    expectedProperties left right key =
        maybe (Left (missing left right))
            (Right . Map.singleton "weight" . GraphNumber)
            (Map.lookup key model)
    missing left right = "edge not found: " ++ left ++ " -- " ++ right

nextSeed :: Integer -> Integer
nextSeed seed = (seed * 1103515245 + 12345) `mod` 2147483647

replayHistory :: Integer -> IO ()
replayHistory initial = go 0 initial starting Map.empty
  where
    labels = ["A", "B", "C", "D"]
    starting = foldl' (flip addNode) empty labels
    go step seed graph model
        | step == 128 = pure ()
        | otherwise = do
            let state = nextSeed seed
            let left = labels !! fromInteger (state `mod` 4)
            let right = labels !! fromInteger ((state `div` 7) `mod` 4)
            let key = canonical left right
            let weight = [0, 0, -2.5, 3] !! fromInteger ((state `div` 17) `mod` 4)
            let remove = (state `div` 31) `mod` 4 == 0
            (nextGraph, nextModel) <-
                if remove then
                    case Map.lookup key model of
                        Nothing -> do
                            removeEdge left right graph `shouldSatisfy` isLeft
                            pure (graph, model)
                        Just _ ->
                            case removeEdge left right graph of
                                Left err -> expectationFailure err >> pure (graph, model)
                                Right updated -> pure (updated, Map.delete key model)
                else pure (addEdge left right weight graph, Map.insert key weight model)
            when (not (modelMatches labels nextModel nextGraph)) $
                expectationFailure ("mutation model mismatch at seed=" ++
                    show initial ++ " step=" ++ show step)
            go (step + 1) state nextGraph nextModel

-- A separate canonical edge-set model. It never asks Graph for adjacency.
cycleOracle :: [String] -> [(String, String)] -> Bool
cycleOracle labels selected = search (Map.fromList [(label, label) | label <- labels]) selected
  where
    root parents label =
        let parent = parents Map.! label
         in if parent == label then label else root parents parent
    search _ [] = False
    search parents ((left, right) : remaining) =
        let leftRoot = root parents left
            rightRoot = root parents right
         in leftRoot == rightRoot ||
                search (Map.insert leftRoot rightRoot parents) remaining

cycleAnswerMatches :: [String] -> [(String, String)] -> Bool -> Bool
cycleAnswerMatches labels selected actual = actual == cycleOracle labels selected

cycleMatches :: [String] -> [(String, String)] -> Graph -> Bool
cycleMatches labels selected graph =
    cycleAnswerMatches labels selected (hasCycle graph)

replayCycleHistory :: Integer -> IO ()
replayCycleHistory initial = go 0 initial starting Map.empty
  where
    labels = ["", "λ", "A", "a"]
    starting = foldl' (flip addNode) empty labels
    go step seed graph model
        | step == 128 = pure ()
        | otherwise = do
            let state = nextSeed seed
            let left = labels !! fromInteger (state `mod` 4)
            let right = labels !! fromInteger ((state `div` 7) `mod` 4)
            let key = canonical left right
            let weight = [0, -2.5, 3] !! fromInteger ((state `div` 17) `mod` 3)
            let remove = (state `div` 31) `mod` 4 == 0
            (nextGraph, nextModel) <-
                if remove then
                    case removeEdge left right graph of
                        Left _ -> do
                            Map.member key model `shouldBe` False
                            pure (graph, model)
                        Right updated -> do
                            Map.member key model `shouldBe` True
                            pure (updated, Map.delete key model)
                else pure (addEdge left right weight graph, Map.insert key () model)
            when (not (cycleMatches labels (Map.keys nextModel) nextGraph)) $
                expectationFailure ("cycle replay mismatch at seed=" ++
                    show initial ++ " step=" ++ show step)
            go (step + 1) state nextGraph nextModel

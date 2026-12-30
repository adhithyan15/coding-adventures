module MultiplicationTraining
    ( checkpointAt
    , holdoutPredictions
    , proof
    ) where

import Control.Monad (unless)
import Data.Bits (shiftR)
import qualified Data.List as List
import Data.Word (Word64)
import qualified TwoLayerNetwork as Network

type Features = (Double, Double)

grid :: [Double] -> [Features]
grid values = [(x, y) | x <- values, y <- values]

trainingRows :: [Features]
trainingRows = grid [fromIntegral i / 4 | i <- [-4 .. 4 :: Int]]

holdoutRows :: [Features]
holdoutRows = grid [(fromIntegral i + 0.5) / 4 | i <- [-4 .. 3 :: Int]]

inputs :: [Features] -> Network.Matrix
inputs rows = [[x, y] | (x, y) <- rows]

target :: Features -> Double
target (x, y) = x * y

seed :: Word64
seed = 7

initial :: Network.Parameters
initial = Network.Parameters [first, second] (replicate 4 0) (map (:[]) output) [0]
  where
    next state = 6364136223846793005 * state + 1442695040888963407
    signed state = 4 * fromIntegral (state `shiftR` 11) / 9007199254740992 - 2
    (first, remaining) = splitAt 4 (map signed (iterate next (next seed)))
    (second, afterSecond) = splitAt 4 remaining
    output = take 4 afterSecond

parameterValues :: Network.Parameters -> [Double]
parameterValues model =
    concat (Network.inputToHiddenWeights model) ++ Network.hiddenBiases model
    ++ concat (Network.hiddenToOutputWeights model) ++ Network.outputBiases model

learningRate :: Double
learningRate = 0.5

updates, midpoint :: Int
updates = 2048
midpoint = 1024

fit :: Int -> Network.Parameters -> Network.Parameters
fit steps start = List.foldl' update start [1 .. steps]
  where
    trainX = inputs trainingRows
    trainY = map ((:[]) . target) trainingRows
    update current _ =
        let step = Network.trainOneEpoch trainX trainY current learningRate
                       Network.Sigmoid Network.Linear
            candidate = Network.nextParameters step
            -- Force all trained scalars so the next update can release this step.
            forced = List.foldl' (\() value -> value `seq` ()) () (parameterValues candidate)
        in forced `seq` candidate

trained :: Network.Parameters
trained = fit updates initial

predictHoldout :: Network.Parameters -> Network.Matrix
predictHoldout model =
    Network.predictions (Network.forward (inputs holdoutRows) model Network.Sigmoid Network.Linear)

finite :: Double -> Bool
finite value = not (isNaN value || isInfinite value)

score :: Network.Matrix -> Either String Double
score actual = do
    unless (length actual == length holdoutRows && all ((== 1) . length) actual)
        (Left "invalid holdout prediction shape")
    let residuals = zipWith (-) (map target holdoutRows) (concat actual)
        mse = sum [error' * error' | error' <- residuals] / fromIntegral (length holdoutRows)
    unless (finite mse) (Left "nonfinite holdout MSE")
    pure mse

coefficient :: (Features -> Double) -> Double
coefficient feature =
    sum [feature row * target row | row <- trainingRows]
    / sum [feature row * feature row | row <- trainingRows]

affineControl :: Network.Matrix
affineControl = [[bias + xWeight * x + yWeight * y] | (x, y) <- holdoutRows]
  where
    -- The complete symmetric training grid makes 1, x and y orthogonal.
    bias = coefficient (const 1)
    xWeight = coefficient fst
    yWeight = coefficient snd

productControl :: Network.Matrix
productControl = [[weight * (x * y)] | (x, y) <- holdoutRows]
  where
    weight = coefficient (uncurry (*))

proof :: Either String String
proof = do
    unless (length trainingRows == 81 && length holdoutRows == 64
            && all (`notElem` trainingRows) holdoutRows)
        (Left "training and holdout grids must be disjoint")
    let startValues = parameterValues initial
        trainedValues = parameterValues trained
    unless (length startValues == 17 && length trainedValues == 17
            && all finite trainedValues && and (zipWith (/=) startValues trainedValues))
        (Left "expected all 17 finite parameters to change")
    initialMse <- score (predictHoldout initial)
    trainedMse <- score (predictHoldout trained)
    affineMse <- score affineControl
    productMse <- score productControl
    unless (trainedMse < 0.01 && trainedMse < initialMse && trainedMse < affineMse && productMse == 0)
        (Left "held-out MSE failed the cold-start training and control checks")
    let split = fit (updates - midpoint) (fit midpoint initial)
    unless (trained == split && renderCheckpoint updates trained == renderCheckpoint updates split)
        (Left "split training changed the final checkpoint")
    pure ("{\"seed\":" ++ show seed
        ++ ",\"updates\":" ++ show updates
        ++ ",\"training_rows\":" ++ show (length trainingRows)
        ++ ",\"holdout_rows\":" ++ show (length holdoutRows)
        ++ ",\"initial_mse\":" ++ show initialMse
        ++ ",\"trained_mse\":" ++ show trainedMse
        ++ ",\"raw_affine_mse\":" ++ show affineMse
        ++ ",\"product_feature_mse\":" ++ show productMse
        ++ ",\"split_checkpoint_matches\":true}")

checkpointAt :: String -> Either String String
checkpointAt argument =
    case lookup argument [(show step, step) | step <- [0, midpoint, midpoint + 1, updates]] of
        Nothing -> Left "checkpoint step must be 0, 1024, 1025, or 2048"
        Just step ->
            let model = fit step initial
            in if all finite (parameterValues model)
               then Right (renderCheckpoint step model)
               else Left "nonfinite checkpoint parameters"

renderCheckpoint :: Int -> Network.Parameters -> String
renderCheckpoint step model =
    "{\"format\":\"coding-adventures-dense\",\"version\":1,\"step\":" ++ show step
    ++ ",\"layers\":["
    ++ layer "sigmoid" (Network.inputToHiddenWeights model) (Network.hiddenBiases model)
    ++ "," ++ layer "linear" (Network.hiddenToOutputWeights model) (Network.outputBiases model)
    ++ "]}"
  where
    layer activation weights biases =
        "{\"activation\":\"" ++ activation ++ "\",\"weights\":" ++ show weights
        ++ ",\"biases\":" ++ show biases ++ "}"

holdoutPredictions :: Either String String
holdoutPredictions = do
    let result = predictHoldout trained
    _ <- score result
    pure (show result)

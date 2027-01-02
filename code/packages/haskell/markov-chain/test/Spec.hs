module Main (main) where

import MarkovChainSpec (runAllTests)

main :: IO ()
main = do
  total <- runAllTests
  putStrLn ("markov-chain: " ++ show total ++ " test groups passed (0 failures)")

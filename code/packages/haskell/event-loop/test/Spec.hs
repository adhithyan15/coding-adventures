module Main (main) where

import EventLoopSpec (runAllTests)

main :: IO ()
main = do
  total <- runAllTests
  putStrLn ("event-loop: " ++ show total ++ " test groups passed (0 failures)")

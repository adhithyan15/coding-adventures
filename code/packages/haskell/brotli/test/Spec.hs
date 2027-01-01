module Main (main) where

import BrotliSpec (runAllTests)

main :: IO ()
main = do
  total <- runAllTests
  putStrLn ("brotli tests passed: " ++ show total)

## The size check and the read cap each have a test

- The loader's size check and capped read are one function, with a test of a
  file that grows after its size was asked and one of a file too large to be
  read at all. Either check can no longer be removed unnoticed. No change in
  behaviour.

### Security

- The hello and capability reports escape control and bidirectional
  characters in the names a board sends, and cap their length, so a board
  cannot write to the terminal or forge a line of output.

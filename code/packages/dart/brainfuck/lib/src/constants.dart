const int tapeSize = 30000;
const int cellMask = 255;
const int minByteValue = 0;
const int maxByteValue = 255;
const int eofByteValue = 0;
const int newlineRune = 10;

const int initialLine = 1;
const int initialColumn = 1;
const int initialPointer = 0;
const int initialIndex = 0;
const int initialSteps = 0;
const int stepIncrement = 1;
const int noJumpTarget = -1;

const int maxLoopNesting = 83;
const int maxSourceRunes = 1000000;
const int defaultMaxSteps = 10000000;
const int maxStepsLimit = 100000000;
const int defaultMaxOutputBytes = 1048576;
const int maxOutputBytesLimit = 16777216;
const int minBudget = 1;
const int minOutputBudget = 0;

const int cmdRight = 62; // '>'
const int cmdLeft = 60; // '<'
const int cmdInc = 43; // '+'
const int cmdDec = 45; // '-'
const int cmdOut = 46; // '.'
const int cmdIn = 44; // ','
const int cmdOpen = 91; // '['
const int cmdClose = 93; // ']'

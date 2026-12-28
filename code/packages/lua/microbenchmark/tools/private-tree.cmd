@echo off
rem Run one batch script with CA_LUAROCKS_TREE set to a new LuaRocks tree
rem that belongs to this run alone. Then remove the tree and return the
rem script's exit code.
rem
rem   call tools\private-tree.cmd tools\build.cmd
rem
rem Why it exists (issue #22497): without CA_LUAROCKS_TREE the scripts
rem install into the shared per-user tree, which every Lua build writes and
rem the build tool has to serialize. A fixed name under %TEMP% would collide
rem between two concurrent runs, could be planted in advance as a junction
rem to somewhere else, and would never be removed. So the name is random,
rem and mkdir must create it: a directory that already exists is refused,
rem never reused.
rem
rem BUILD_windows runs each line as its own cmd /C, and cmd expands
rem %VARIABLES% once per line, before any of it runs, so a one-line
rem "make a name, use it, clean it up, keep the exit code" cannot be
rem written there. A batch file runs line by line, so it can.
setlocal
if "%~1"=="" (
  echo private-tree.cmd: usage: private-tree.cmd SCRIPT 1>&2
  exit /b 2
)
set "tree_base=%RUNNER_TEMP%"
if not defined tree_base set "tree_base=%TEMP%"
set "CA_LUAROCKS_TREE=%tree_base%\ca-lua-rocks-%RANDOM%%RANDOM%%RANDOM%"
mkdir "%CA_LUAROCKS_TREE%" 2>nul
if errorlevel 1 (
  echo private-tree.cmd: could not create a new directory "%CA_LUAROCKS_TREE%"; refusing to reuse one 1>&2
  exit /b 1
)
call %1
set "status=%ERRORLEVEL%"
rmdir /s /q "%CA_LUAROCKS_TREE%" 2>nul
endlocal & exit /b %status%

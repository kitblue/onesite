@echo off
setlocal enabledelayedexpansion
set "ARGS="
:loop
if "%~1"=="" goto done
set "A=%~1"
set "HEAD=!A:~0,9!"
if "!HEAD!"=="--target=" goto next
set ARGS=!ARGS! "!A!"
:next
shift
goto loop
:done
zig cc -target aarch64-linux-musl -fPIC !ARGS!
exit /b %ERRORLEVEL%

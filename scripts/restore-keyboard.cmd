@echo off
rem restore-keyboard.cmd -- double-click to put the keyboard back to normal.
rem Runs restore-keyboard.ps1 from this same folder. Captures the current user and LOCALAPPDATA
rem before elevation, because the UAC prompt can switch to a different administrator account.
setlocal
set "SH_USER=%USERNAME%"
set "SH_LOCALAPPDATA=%LOCALAPPDATA%"
if not exist "%~dp0restore-keyboard.ps1" (
  echo restore-keyboard.ps1 is missing next to this file.
  echo If you opened this inside the zip, unzip the whole folder first.
  echo.
  pause
  exit /b 2
)
echo Restoring the keyboard to normal...
echo.
"%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -ExecutionPolicy Bypass -File "%~dp0restore-keyboard.ps1" -User "%SH_USER%" -LocalAppData "%SH_LOCALAPPDATA%"
echo.
echo A User Account Control prompt may have opened a separate administrator window.
echo When it has finished, Restart Windows (Start ^> Power ^> Restart, not Shut down).
echo.
pause
endlocal

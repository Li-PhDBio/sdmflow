@echo off
setlocal
if not exist "%~dp0artifacts\Sdmflow-Setup.exe" (
  echo This is the source checkout. Run the supplied Sdmflow offline setup package.
  echo Build instructions are in README.md. No files or settings were changed.
  exit /b 2
)
"%~dp0artifacts\Sdmflow-Setup.exe"
exit /b %ERRORLEVEL%

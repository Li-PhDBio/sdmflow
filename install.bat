@echo off
echo ==========================================
echo   sdmflow installer
echo ==========================================
echo.

:: Set installation directory
set INSTALL_DIR=D:\tools\sdmflow

:: Create directory
if not exist "%INSTALL_DIR%" (
    mkdir "%INSTALL_DIR%"
    echo Created %INSTALL_DIR%
)

:: Copy binary
copy /Y "%~dp0target\release\sdmflow.exe" "%INSTALL_DIR%\sdmflow.exe" >nul
if errorlevel 1 (
    echo ERROR: Failed to copy sdmflow.exe
    pause
    exit /b 1
)
echo Copied sdmflow.exe to %INSTALL_DIR%

:: Create wrapper script that sets environment
(
echo @echo off
echo :: sdmflow wrapper - sets required environment variables
echo set RUSTUP_HOME=E:\toolchains\rust\rustup
echo set CARGO_HOME=E:\toolchains\rust\cargo
echo set PATH=E:\toolchains\rust\cargo\bin;%%PATH%%
echo "%INSTALL_DIR%\sdmflow.exe" %%*
) > "%INSTALL_DIR%\sdmflow.bat"
echo Created sdmflow.bat wrapper

:: Add to PATH (user-level)
echo.
echo Adding %INSTALL_DIR% to user PATH...
setx PATH "%INSTALL_DIR%;%PATH%" >nul 2>&1
if errorlevel 1 (
    echo WARNING: Failed to add to PATH automatically.
    echo Please add %INSTALL_DIR% to your PATH manually:
    echo   1. Win+R → sysdm.cpl → Advanced → Environment Variables
    echo   2. Add %INSTALL_DIR% to User PATH
) else (
    echo Added to PATH successfully.
)

:: Create config directory
set CONFIG_DIR=%USERPROFILE%\.sdmflow
if not exist "%CONFIG_DIR%" (
    mkdir "%CONFIG_DIR%"
    echo Created config directory: %CONFIG_DIR%
)

:: Create default config
(
echo # sdmflow configuration
echo python_path: python
echo qgis_path: D:\QGIS
echo java_path: java
echo default_seed: 42
echo output_dir: sdm_output
) > "%CONFIG_DIR%\config.yaml"
echo Created default config: %CONFIG_DIR%\config.yaml

echo.
echo ==========================================
echo   Installation complete!
echo ==========================================
echo.
echo Usage:
echo   sdmflow shell                    Start interactive workflow
echo   sdmflow shell --species "Name"   Start with species name
echo   sdmflow doctor                   Check environment
echo   sdmflow --help                   Show all commands
echo.
echo NOTE: Restart your terminal for PATH changes to take effect.
echo.
pause

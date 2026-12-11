@echo off
setlocal EnableExtensions
cd /d "%~dp0"

rem "hidden" (passed by the mod when hide_terminal is on): never wait for a key press.
set "HIDDEN="
if /i "%~1"=="hidden" set "HIDDEN=1"

rem ---- Settings -------------------------------------------------------
set "PY_VER=3.12.8"
set "PY_DIR=%LOCALAPPDATA%\Programs\Python\Python312"
set "SCRIPT=local-music-bridge.py"
rem Use the full path to PowerShell so a short PATH does not matter.
set "PS=%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe"
if not exist "%PS%" set "PS=powershell"
rem ---------------------------------------------------------------------

set "PYCMD="

call :find_python
if defined PYCMD goto :run

rem ---- No Python: never install anything without asking ----------------
rem The console may be hidden, so ask with a message box (it shows either way).
set "ANSWER="
for /f "usebackq delims=" %%A in (`%PS% -NoProfile -ExecutionPolicy Bypass -Command "Add-Type -AssemblyName PresentationFramework; [System.Windows.MessageBox]::Show('Local Music needs Python 3 to play your music, and Python was not found on this PC. Download and install Python %PY_VER% from python.org now? It is a per-user install and needs no admin rights. Choose No to skip it; the music will not play until Python 3 is installed.', 'Local Music', 'YesNo', 'Question')" 2^>nul`) do set "ANSWER=%%A"
if /i "%ANSWER%"=="No" (
    echo Python is needed but was not installed. The music will not play until Python 3 is installed.
    set "RC=3"
    goto :done
)
if /i not "%ANSWER%"=="Yes" (
    echo Could not ask about installing Python, so nothing was installed.
    set "RC=3"
    goto :done
)

echo Downloading and installing Python %PY_VER%...

rem Pick the installer that matches this machine's architecture
set "ARCH=%PROCESSOR_ARCHITECTURE%"
if defined PROCESSOR_ARCHITEW6432 set "ARCH=%PROCESSOR_ARCHITEW6432%"
set "PY_EXE=python-%PY_VER%.exe"
if /i "%ARCH%"=="AMD64" set "PY_EXE=python-%PY_VER%-amd64.exe"
if /i "%ARCH%"=="ARM64" set "PY_EXE=python-%PY_VER%-arm64.exe"

set "PY_URL=https://www.python.org/ftp/python/%PY_VER%/%PY_EXE%"
set "PY_INSTALLER=%TEMP%\%PY_EXE%"

echo Downloading %PY_URL%
"%PS%" -NoProfile -ExecutionPolicy Bypass -Command "[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12; $ProgressPreference = 'SilentlyContinue'; Invoke-WebRequest -UseBasicParsing -Uri '%PY_URL%' -OutFile '%PY_INSTALLER%'"
if errorlevel 1 goto :download_failed
if not exist "%PY_INSTALLER%" goto :download_failed

echo Installing Python (per-user, no admin needed, added to PATH)...
start "" /wait "%PY_INSTALLER%" /quiet InstallAllUsers=0 PrependPath=1 Include_launcher=0 Include_test=0 Shortcuts=0 TargetDir="%PY_DIR%"
set "INSTALL_RC=%errorlevel%"
del /q "%PY_INSTALLER%" >nul 2>&1
if not "%INSTALL_RC%"=="0" goto :install_failed

rem The installer updates PATH for NEW terminals only, so patch this session too
set "PATH=%PY_DIR%;%PY_DIR%\Scripts;%PATH%"

call :find_python
if not defined PYCMD goto :install_failed
echo Python installed successfully.

:run
if not exist "%SCRIPT%" (
    echo ERROR: "%SCRIPT%" not found in "%~dp0"
    set "RC=1"
    goto :done
)
echo.
echo Running %SCRIPT% with %PYCMD%
echo ----------------------------------------
%PYCMD% "%SCRIPT%"
set "RC=%errorlevel%"
echo ----------------------------------------
goto :done

:download_failed
echo ERROR: Could not download the Python installer. Check your internet connection.
if defined HIDDEN call :msgbox "Local Music could not download Python. Check your internet connection, or install Python 3 yourself."
set "RC=1"
goto :done

:install_failed
echo ERROR: Python installation failed (exit code %INSTALL_RC%).
if defined HIDDEN call :msgbox "The Python installation failed. Install Python 3 yourself, then start the game again."
set "RC=1"
goto :done

:done
rem Hidden mode never waits. A visible console always pauses so you can read the output.
if defined HIDDEN exit /b %RC%
echo.
pause
exit /b %RC%

rem ---- Subroutine: shows %~1 in an OK message box (used when the console is hidden) ---
:msgbox
"%PS%" -NoProfile -ExecutionPolicy Bypass -Command "Add-Type -AssemblyName PresentationFramework; [void][System.Windows.MessageBox]::Show('%~1', 'Local Music', 'OK', 'Warning')" >nul 2>&1
exit /b 0

rem ---- Subroutine: sets PYCMD if a *working* Python is available -------
rem Runs a real command instead of just "where python", because Windows
rem ships a fake python.exe stub (Microsoft Store alias) that is on PATH
rem but doesn't actually work.
:find_python
set "PYCMD="
python -c "import sys" >nul 2>&1
if not errorlevel 1 (
    set "PYCMD=python"
    exit /b 0
)
py -3 -c "import sys" >nul 2>&1
if not errorlevel 1 (
    set "PYCMD=py -3"
    exit /b 0
)
exit /b 1

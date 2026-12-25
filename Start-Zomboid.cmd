@echo off
setlocal
title Rustoid Server - local world 61853
set "PYTHON=%LocalAppData%\Programs\Python\Python312\python.exe"
if not exist "%PYTHON%" (
    echo Python 3.12 is missing. Check the Python path in this launcher.
    pause
    exit /b 1
)
"%PYTHON%" -I -B -u "%~dp0launcher\launcher.py" %*
if errorlevel 1 (
    if "%~1"=="" pause
    exit /b 1
)
exit /b 0

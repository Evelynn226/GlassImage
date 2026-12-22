@echo off
start "" /wait "%~dp0GlassReader.exe" --unregister
exit /b %errorlevel%

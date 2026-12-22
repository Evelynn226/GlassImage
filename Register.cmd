@echo off
start "" /wait "%~dp0GlassReader.exe" --register
exit /b %errorlevel%

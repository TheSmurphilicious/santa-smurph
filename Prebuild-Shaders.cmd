@echo off
rem Translates every shader of the title into the shader cache, then makes the pipelines earlier
rem sessions drew with, with exactly the settings Play-Victory.cmd starts the title with.
rem Run it before the first start, after each session on a new cache, after a build that changes
rem the translator, and after changing a switch that is part of the shader cache's key (README.md).
call "%~dp0Play-Victory.cmd" prebuild
exit /b %errorlevel%

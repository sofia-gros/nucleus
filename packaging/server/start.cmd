@echo off
rem Nucleus のサーバーを始める（Windows）。
rem   start.cmd [IP アドレス] [ポート]        例: start.cmd 0.0.0.0 8443
rem パスワードは環境変数 NUCLEUS_PASSWORD で渡す（なければ起動のたびに作って表示する）。
rem   set NUCLEUS_PASSWORD=好きなパスワード
rem   start.cmd 0.0.0.0 8443
cd /d "%~dp0"
set HOST=%1
if "%HOST%"=="" set HOST=0.0.0.0
set PORT=%2
if "%PORT%"=="" set PORT=8443
nucleus-server.exe --host %HOST% --port %PORT%

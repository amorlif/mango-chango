# Сборка установщика Манго Чанго на Windows.
# Нужны: Node.js 22+, Rust (https://rustup.rs/).
# Setup вшивает WebView2 bootstrapper. Portable: клади WebView2Loader.dll рядом с .exe.
$ErrorActionPreference = "Stop"
Set-Location (Split-Path $PSScriptRoot -Parent)
npm install
npm run tauri build -- --bundles nsis
Write-Host "Готово. Установщик:"
Get-ChildItem -Recurse "src-tauri\target\release\bundle\nsis\*.exe" | ForEach-Object { $_.FullName }

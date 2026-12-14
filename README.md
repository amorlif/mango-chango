# Манго Чанго

Десктоп-приложение: ISO Windows или Linux на USB. Как Rufus, с дашбордом.

## Скачать Windows

Готовый установщик лежит в репозитории:

**[установщик 1.0.7](releases/Mango-Chango-1.0.7-windows-setup.exe)** — сам подтянет WebView2, если его нет.

**[portable zip](releases/MangoChango-portable-1.0.7.zip)** — внутри `MangoChango.exe` **и** `WebView2Loader.dll` (оба файла должны лежать в одной папке). Один `.exe` без DLL у друга как раз даёт ошибку `WebView2Loader.dll`.

Окно без рамки: перетаскивай за верхнюю полоску с названием.

1. Скачай setup или zip
2. Если Windows ругается — «Подробнее» → «Выполнить в любом случае»
3. Запускай **от имени администратора**

UI крутится на WebView2 (как у Tauri): полностью без него нельзя. Setup ставит runtime тихо; в portable DLL уже лежит рядом.

## Что умеет

- **Windows ISO** — GPT, файлы на FAT32. Если `install.wim` больше 4 ГБ — EFI FAT32 + NTFS.
- **Linux Live** с гибридным MBR — посекторная запись (DD).
- **Проверка образа** — SHA-256 и MD5. После DD можно сверить флешку.
- Системный диск в список не попадает. Перед записью — слово **СТЕРЕТЬ**.

## Собрать у себя

Нужны [Node.js](https://nodejs.org/) 22+ и [Rust](https://rustup.rs/) 1.85+.

```bash
npm install
npm run tauri build
```

Windows (PowerShell):

```powershell
.\scripts\build-windows.ps1
```

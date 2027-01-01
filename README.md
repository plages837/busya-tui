# Busya TUI v1.0.2 — Native Rust Edition

Быстрый консольный клиент **Busya Messenger** на Rust без мерцания, с TrueColor-анимациями, входом по QR-коду и через браузер.

[![Release](https://img.shields.io/badge/release-v1.0.2-FFE600?style=flat-square)](https://github.com/plages837/busya-tui/releases/latest)
[![Platform](https://img.shields.io/badge/platform-Windows%20x64-0078D4?style=flat-square)](https://busyamessenger.ru/busya-tui-x64.exe)
[![Rust](https://img.shields.io/badge/built%20with-Rust%20%2B%20ratatui-orange?style=flat-square)](https://ratatui.rs/)

## Скачать

- **GitHub Releases (последняя версия):** https://github.com/plages837/busya-tui/releases/latest
- **Прямая загрузка с сайта Busya:** https://busyamessenger.ru/busya-tui-x64.exe
- **Веб-версия и основные клиенты:** https://busyamessenger.ru/

## Возможности

- **Рендеринг без мерцания** — двойная буферизация `ratatui 0.29` и Synchronized Updates (`\x1b[?2026h` / `\x1b[?2026l`) на ~30 FPS с минимальной нагрузкой на CPU.
- **5 TrueColor-тем** — `Obsidian`, `Aurora`, `Matrix`, `Nord`, `Amber` (переключение по `F2` или `/theme`).
- **Анимации интерфейса** — баннер Aurora, анимированный маскот-кот Busya (моргание, шевеление ушей и хвоста), звёздное поле, переливающийся логотип, индикаторы сигнала и печати.
- **Гибкий вход** — компактный QR-код (`EcLevel::L`) с полноэкранным увеличением `[Z]`, вход через браузер в 1 клик (`Google`, `Telegram`, `Discord`, `Steam`), вход по 10-значному коду через `busyamessenger.ru/login.html?cabinet=1`, поддержка облачного пароля и кода устройства.
- **Реалтайм-чаты** — прямое WebSocket-подключение (`Engine.IO v4 / Socket.IO v4`), ответы, редактирование, удаление сообщений, реакции, поиск и автономный демо-режим (`--demo`).
- **Защита сессии** — локальное шифрование токена через **Win32 DPAPI** (`%LOCALAPPDATA%\BusyaTUI\session_rs.dpapi`).

## Быстрый старт (Windows)

Для корректного отображения UTF-8, рамок, QR-кода и TrueColor рекомендуется **Windows Terminal**.

```powershell
# Обычный запуск
.\busya-tui.exe

# Демо-режим без авторизации
.\busya-tui.exe --demo

# Быстрая проверка доступности серверов, провайдеров входа и генерации QR
.\busya-tui.exe --check-live
```

## Горячие клавиши и команды

| Клавиша / команда | Действие |
|---|---|
| `Tab` | Переключение панелей и вкладок |
| `Enter` | Открыть чат / выбрать / отправить сообщение |
| `Z` | Полноэкранный режим QR-кода на экране входа |
| `O` | Открыть ссылку входа в браузере по умолчанию |
| `C` | Скопировать ссылку / код в буфер обмена |
| `R` | Обновить QR / повторить действие |
| `F2` | Переключить тему оформления |
| `Ctrl+Q` | Выйти из приложения |
| `/help` | Список команд |
| `/theme` | Сменить тему |
| `/demo` | Переключиться в демо-режим |
| `/logout` | Выйти из аккаунта и удалить локальную сессию |

## Сборка из исходников

Требования: Rust **1.80+** (toolchain `x86_64-pc-windows-msvc`, используется системный TLS `native-tls` / Schannel).

```powershell
cargo test
cargo build --release
```

Готовый бинарник будет создан в `target\release\busya-tui.exe`.

> **Примечание:** если в классическом `cmd.exe` искажаются символы рамок или QR-кода, выполните `chcp 65001` перед запуском либо используйте Windows Terminal.

## Ссылки

- Официальный сайт: https://busyamessenger.ru/
- Репозиторий: https://github.com/plages837/busya-tui
- Релизы: https://github.com/plages837/busya-tui/releases

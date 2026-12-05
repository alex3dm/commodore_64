# Эмулятор Commodore 64 на Rust

Полноценный эмулятор C64, который пишется с нуля на Rust: процессор 6510,
VIC-II, SID, CIA, память с банкингом, картриджи и дисковод 1541.

Сейчас проект находится на этапе **M3**: есть каркас приложения,
полностью проверенный процессор 6510, память с банкингом PLA, ROM,
два CIA 6526, VIC-II с badlines/RDY, всеми графическими режимами,
спрайтами и бордюрной геометрией, а также клавиатурная матрица C64.
Машина загружает KERNAL, показывает `READY.` и принимает ввод с Mac.
Точные трюки с открытием бордюра отложены до accuracy-прохода перед
приёмкой игр.

## Клавиатура

- Esc — закрыть окно.
- Стрелки — курсор C64 (Up/Left с Shift, как на C64).
- F1/F3/F5/F7 — функциональные клавиши; F2/F4/F6/F8 — Shift-версии.
- F9 — RUN/STOP.
- F10 — RESTORE.
- Shift и символы (`+`, `:`, `@`, `"`) переводятся в соответствующие клавиши C64.

## ROM-файлы

Для запуска нужны `kernal.rom`, `basic.rom` и `chargen.rom` в каталоге
`roms/`. Файлы не входят в репозиторий. Их можно взять из установленного
VICE (Homebrew: `brew install vice`):

```bash
mkdir -p roms
cp /opt/homebrew/share/vice/C64/kernal-901227-03.bin  roms/kernal.rom
cp /opt/homebrew/share/vice/C64/basic-901226-01.bin   roms/basic.rom
cp /opt/homebrew/share/vice/C64/chargen-901225-01.bin roms/chargen.rom
```

## Сборка и запуск

```bash
cargo build
cargo run -p c64-app -- --roms roms
```

Окно с экраном загрузки C64. Закрыть — Esc или кнопка окна.

Headless-режим (без окна) выполняет кадры и пишет PPM-скриншот:

```bash
cargo run -p c64-app -- --roms roms --headless --frames 250 --screenshot boot.ppm
```

## Тесты

```bash
cargo test
```

Для интеграционного теста процессора один раз скачайте эталонный набор
Klaus Dormann (GPL-3.0, в репозиторий не входит):

```bash
scripts/fetch-klaus-tests.sh
cargo test -p c64-core --release --test klaus -- --nocapture
```

Boot-тест `crates/c64-core/tests/boot.rs` использует реальные ROM из
`roms/` и проверяет появление `READY.` на экране.

## Структура

- `crates/c64-core` — вся машина, без GUI и внешних зависимостей.
- `crates/c64-app` — окно, ввод и звук.

Лицензия кода — MIT.

# Эмулятор Commodore 64 на Rust

Полноценный эмулятор C64, который пишется с нуля на Rust: процессор 6510,
VIC-II, SID, CIA, память с банкингом, картриджи и дисковод 1541.

Сейчас проект находится на этапе **M7c**: есть каркас приложения,
полностью проверенный процессор 6510, память с банкингом PLA, ROM,
два CIA 6526, VIC-II с badlines/RDY, всеми графическими режимами,
спрайтами и бордюрной геометрией, клавиатурная матрица C64, SID
6581/8580 с тремя голосами, ADSR и приближённым фильтром, загрузка
картриджей CRT Normal 8K/16K и Ultimax, джойстики через CIA1,
инструменты отладки (дампы, трассировка, breakpoints, монитор) и
настоящая 1541 с чтением и записью D64: `SAVE`, `LOAD` и формат `N:`.
Машина загружает KERNAL, показывает `READY.`, принимает ввод с Mac
и выводит звук 48 кГц через `cpal`.
Точные трюки с открытием бордюра отложены до accuracy-прохода перед
приёмкой игр.

## Клавиатура

- Esc — закрыть окно.
- Стрелки — курсор C64 (Up/Left с Shift, как на C64).
- F1/F3/F5/F7 — функциональные клавиши; F2/F4/F6/F8 — Shift-версии.
- F9 — RUN/STOP.
- F10 — RESTORE.
- F11 — сменить диск, если подключено несколько дисков (`--disk` или несколько `--save-disk` без `--disk`; по кругу).
- F12 — режим джойстика: порт 2 — стрелки + Space, порт 1 — WASD + Tab.
  В обычном режиме стрелки остаются курсором C64.
- Shift и символы (`+`, `:`, `@`, `"`) переводятся в соответствующие клавиши C64.

## Звук

SID 6581 включён по умолчанию; `--sid-model 8580` переключает модель.
Демо-мелодия — собственная 6502-программа, которая запускается на
эмулируемой машине после загрузки KERNAL:

```bash
cargo run -p c64-app -- --roms roms --demo-tune
```

Тот же звук можно сохранить в WAV без окна:

```bash
cargo run -p c64-app -- --roms roms --headless --demo-tune --frames 250 --wav demo.wav
```

ADSR и фильтр — приближённые модели: цель M4 — узнаваемая музыка и
рабочий аудиотракт. Настоящие SID-плееры десяти игр проверяются на
этапе M8.

## Картриджи

Поддерживаются обычные CRT-образы: Normal 8K (`$8000–$9FFF`),
Normal 16K (`$8000–$BFFF`) и Ultimax. Картридж загружается до сброса
машины, поэтому Ultimax берёт reset-вектор из ROMH.

```bash
cargo run -p c64-app -- --roms roms --demo-cart
cargo run -p c64-app -- --roms roms --cart game.crt
```

`--demo-cart` — встроенный 8K-картридж: он заполняет экран символом `A`
и показывает, что CBM80-загрузка работает.

Ограничения: банкованные типы (Ocean, EasyFlash), RAM/Flash-чипы,
VIC-чтение ROMH в Ultimax и точные краевые случаи Ultimax-карты
отложены до M8.

## Диски

1541 эмулируется по-настоящему: свой 6502, 2 КБ RAM, DOS ROM,
два VIA 6522, GCR-дорожки и IEC-шина. В BASIC работают
`LOAD"$",8`, `LOAD"NAME",8,1`, `SAVE` и `N:`.

```bash
cargo run -p c64-app -- --roms roms --disk game.d64
cargo run -p c64-app -- --roms roms --disk game.d64 --save-disk saves/work.d64
cargo run -p c64-app -- --roms roms \
  --disk maniac1.d64 --disk maniac2.d64 \
  --save-disk saves/maniac1.d64 --save-disk saves/maniac2.d64
```

`--disk` и `--save-disk` можно повторять. Пары сопоставляются по
индексу; если `--save-disk` меньше, остальные образы получают
`saves/<имя>.d64`, а совпадающие имена разводятся `-2`, `-3`.
Явный `--save-disk`, совпадающий с источником или другим save-путём,
считается ошибкой. Для стабильных имён между запусками задавайте
`--save-disk` явно: производные пути зависят от порядка образов. F11 переключает диски по кругу, сохранение текущей
рабочей копии выполняется перед вставкой следующей.

Исходный D64 никогда не изменяется. `--save-disk` без `--disk` создаёт
(или переиспользует) пустой отформатированный диск. Рабочая копия
сохраняется при нормальном выходе; при аварийном завершении окна или
вывода последние изменения могут не попасть на диск. F11 во время записи отклоняется — дождитесь окончания `SAVING`. На macOS F11
может перехватываться Mission Control; используйте Fn+F11 или включите
стандартные функциональные клавиши.

## Отладка

Headless-дамп после N кадров:

```bash
cargo run -p c64-app -- --roms roms --headless --frames 250 \
  --dump-dir /tmp/c64dump --trace 256
```

В каталоге появятся `screen.ppm`, `ram.bin` (64 КБ), `regs.txt` и
`trace.txt`. `--trace` требует `--dump-dir`.

Интерактивный монитор:

```bash
cargo run -p c64-app -- --roms roms --monitor
```

Команды: `r` — регистры, `m ADDR [LEN]` — память, `b ADDR`/`b off` —
breakpoint по PC, `s [N]` — шаг, `c [CYCLES]` — продолжить, `q` — выход.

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
Для игр и стабильных 50 fps лучше release-сборка:

```bash
cargo build --release
cargo run --release -p c64-app -- --roms roms
```

Headless-режим (без окна) выполняет кадры и пишет PPM-скриншот;
с `--wav` сохраняется звук, с `--dump-dir` — отладочные файлы:

```bash
cargo run -p c64-app -- --roms roms --headless --frames 250 --screenshot boot.ppm
cargo run -p c64-app -- --roms roms --headless --demo-tune --frames 250 --wav demo.wav
```

Проверка запаса скорости на тестовом Mac: 1000 кадров (20 секунд
эмуляции) release-бинарник проходит примерно за 0.8 секунды, то есть
с запасом более 20× к реальному времени.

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

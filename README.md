# Эмулятор Commodore 64 на Rust

Полноценный эмулятор C64, который пишется с нуля на Rust: процессор 6510,
VIC-II, SID, CIA, память с банкингом, картриджи, дисковод 1541 и загрузка
с ленты (datasette: TAP, T64, WAV).

Проект прошёл приёмку **M8**: все десять классических игр из списка
запускаются и играются корректно. Реализованы M0–M8: каркас приложения,
проверенный 6510, PLA/ROM, два CIA 6526, VIC-II с badlines/RDY, всеми
графическими режимами, спрайтами, растровыми IRQ и бордюрной геометрией,
клавиатурная матрица C64, SID 6581/8580 с тремя голосами, ADSR и
приближённым фильтром, картриджи CRT Normal 8K/16K и Ultimax, джойстики
через CIA1, инструменты отладки, настоящая 1541 с чтением/записью D64 и
загрузка с ленты (TAP, T64, WAV).

В M8 исправлены геометрия VIC (boot-текст больше не двоится), банкинг
PLA при `$01=$30/$34`, видимость CHARGEN в VIC-банках, разбор D64 со
стёртыми записями каталога и защищённых образов без стандартной BAM
(вторая сторона Maniac Mansion). Потактовое рисование бордюра и модель
idle/display-состояний VIC-II с `RC`/`VCBASE` убрали артефакты на растровых
разрывах и смене `YSCROLL`.

Точные трюки с открытием бордюра остаются известным ограничением.

## Игры

Образы игр не входят в репозиторий. Положите D64 в `games/` или передайте
путь через `--disk`. Инвентарь и примеры запуска всех игр из списка —
`games/README.md`, матрица приёмки —
`docs/superpowers/specs/2026-12-07-c64-m8-acceptance.md`.

Одна игра:

```bash
cargo run --release -p c64-app -- --roms roms --disk "games/ELITE-D.D64"
```

В окне эмулятора:

```text
LOAD"*",8,1
RUN
```

После каждой строки — Return. Дальше игра показывает интро/титул; часто
нужно нажать Space или Return, чтобы пройти заставку. Если у релиза свой
загрузчик, следуйте его экрану.

Две стороны/диска (Maniac Mansion, Last Ninja 2, Turrican II):

```bash
cargo run --release -p c64-app -- --roms roms \
  --disk games/MANIACD0.D64 --disk games/MANIACD1.D64
```

F11 или Cmd+Shift+D переключает диски по кругу. Во время записи
переключение отклоняется.

Текущий статус приёмки:

- все десять игр из списка (The Last Ninja 2, Maniac Mansion, Pirates!,
  Impossible Mission, Paradroid, Elite, Uridium, Wizball, Turrican II,
  IK+) проверены: загружаются и играются корректно;
- Wizball также проверен с ленты (`WIZBALL.T64`);
- Maniac Mansion проходит с защищённым образом второй стороны
  (`MANIACD1.D64`) без стандартной BAM и каталога DOS.

## Клавиатура

- Esc — закрыть окно; в fullscreen первое нажатие выходит из него,
  второе закрывает окно.
- Cmd+Enter — войти в borderless fullscreen и выйти обратно.
- Стрелки — курсор C64 (Up/Left с Shift, как на C64).
- F1/F3/F5/F7 — функциональные клавиши; F2/F4/F6/F8 — Shift-версии.
- F9 — RUN/STOP.
- F10 — RESTORE.
- F11 или Cmd+Shift+D — сменить диск, если подключено несколько дисков
  (`--disk` или несколько `--save-disk` без `--disk`; по кругу). На macOS
  F11/Fn+F11 может перехватываться системой (Mission Control или
  медиа-клавиши); тогда используйте Cmd+Shift+D.
- F12 или Cmd+J — режим джойстика: порт 2 — стрелки + Space, порт 1 —
  WASD + Tab. В обычном режиме стрелки остаются курсором C64. Текущий
  режим виден в заголовке окна. На macOS F12 часто занята системой
  (громкость), поэтому используйте Fn+F12 или Cmd+J.
- Cmd+D — отладочный дамп текущего кадра в `/tmp/c64-debug-<время>`
  (`framebuffer.ppm`, `ram.bin`, `color-ram.bin`, `state.txt`).
- Символы: `*` — Shift+8, `(` — Shift+9, `)` — Shift+0, `+` — Shift+=,
  `:` — Shift+;, `@` — Shift+2. Кавычка `"` — Shift+апостроф (на русской
  раскладке — Shift+Э). Маппинг физический: важна позиция клавиши Mac,
  а не символ на ней.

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

ADSR и фильтр — приближённые модели. Настоящие SID-плееры десяти игр
проверяются в GUI-приёмке M8.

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
остаются известными ограничениями.

## Диски

1541 эмулируется по-настоящему: свой 6502, 2 КБ RAM, DOS ROM,
два VIA 6522, GCR-дорожки и IEC-шина. В BASIC работают
`LOAD"$",8`, `LOAD"NAME",8,1`, `SAVE` и `N:`. Защищённые и нестандартные
D64 без обычной BAM и каталога DOS (например, вторая сторона Maniac
Mansion) тоже принимаются: каталог образа не валидируется, секторы читает
эмулируемая 1541.

```bash
cargo run -p c64-app -- --roms roms --disk game.d64
cargo run -p c64-app -- --roms roms --disk game.d64 --save-disk saves/work.d64
cargo run -p c64-app -- --roms roms \
  --disk games/MANIACD0.D64 --disk games/MANIACD1.D64 \
  --save-disk saves/maniac1.d64 --save-disk saves/maniac2.d64
```

`--disk` и `--save-disk` можно повторять. Пары сопоставляются по
индексу; если `--save-disk` меньше, остальные образы получают
`saves/<имя>.d64`, а совпадающие имена разводятся `-2`, `-3`.
Явный `--save-disk`, совпадающий с источником или другим save-путём,
считается ошибкой. Для стабильных имён между запусками задавайте
`--save-disk` явно: производные пути зависят от порядка образов.
F11 или Cmd+Shift+D переключает диски по кругу, сохранение текущей
рабочей копии выполняется перед вставкой следующей.

Исходный D64 никогда не изменяется. `--save-disk` без `--disk` создаёт
(или переиспользует) пустой отформатированный диск. Рабочая копия
сохраняется при нормальном выходе; при аварийном завершении окна или
вывода последние изменения могут не попасть на диск. Переключение во
время записи отклоняется — дождитесь окончания `SAVING`. На macOS F11
может перехватываться Mission Control, а Fn+F11 может приходить как
медиа-клавиша; в этом случае используйте Cmd+Shift+D.

Пока мотор 1541 включён, приложение автоматически ускоряет прогон
кадров: 20 эмулированных кадров за тик, звук на это время отключается.
В release-сборке загрузка и сохранение занимают секунды вместо минут;
тайминги 1541 при этом не меняются. Если игра держит мотор включённым постоянно и
ускоряется в игре, запустите с `--no-warp`:

```bash
cargo run --release -p c64-app -- --roms roms --no-warp \
  --disk "games/ELITE-D.D64"
```

Pirates! сохраняет игру на отдельный образ; создайте пустой диск:

```bash
cargo run --release -p c64-app -- --roms roms --headless --frames 0 \
  --save-disk saves/pirates-save.d64
```

## Лента

Datasette подключается к настоящим линиям C64 (порт `$01` и `/FLAG` CIA1),
поэтому работают штатный KERNAL и турбозагрузчики. Образ ленты передаётся
через `--tape FILE`:

```bash
cargo run --release -p c64-app -- --roms roms --tape games/WIZBALL.T64
```

В окне наберите имя файла (или `LOAD"",1`, чтобы загрузить первый файл
на ленте) и запустите:

```text
LOAD"WIZBALL",1
RUN
```

После каждой строки — Return. Поддерживаются форматы (определяются по
содержимому, не только по расширению):

- **TAP** v0/v1 — поток импульсов как есть, включая турбозагрузчики;
- **T64** — обычные PRG-файлы; из них собирается стандартная ленточная
  запись CBM, поэтому штатный KERNAL грузит её с обычной скоростью
  (турбо из T64 не восстанавливается). Если PRG заходит в RAM под BASIC
  ROM (`$A000–$BFFF`), перед ним кладётся маленький загрузчик: `LOAD`
  грузит его, а `RUN` выключает BASIC ROM, повторяет `LOAD` и запускает
  игру — так работает и `WIZBALL.T64`;
- **WAV** — несжатый PCM, 8 или 16 бит, моно или стерео. WAV служит только
  источником импульсов и не проигрывается в звук; чистые записи и умеренный
  шум разбираются, сильно повреждённые кассеты не гарантируются.

Пока мотор ленты включён, окно автоматически ускоряет эмуляцию (как при
работе 1541). `--no-warp` отключает это ускорение и для дисковода, и для
ленты. Запись на ленту (`SAVE` на устройство 1) не поддерживается;
`--tape` можно сочетать с `--disk` и `--cart`.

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

Для запуска нужны `kernal.rom`, `basic.rom`, `chargen.rom` и
`dos1541.rom` в каталоге `roms/`. Файлы не входят в репозиторий. Их можно
взять из установленного VICE (Homebrew: `brew install vice`):

```bash
mkdir -p roms
cp /opt/homebrew/share/vice/C64/kernal-901227-03.bin  roms/kernal.rom
cp /opt/homebrew/share/vice/C64/basic-901226-01.bin   roms/basic.rom
cp /opt/homebrew/share/vice/C64/chargen-901225-01.bin roms/chargen.rom
cp "/opt/homebrew/share/vice/DRIVES/dos1541-325302-01+901229-05.bin" roms/dos1541.rom
```

На Intel-Mac путь Homebrew начинается с `/usr/local/share/vice`.

## Сборка и запуск

```bash
cargo build
cargo run -p c64-app -- --roms roms
```

Окно с экраном загрузки C64. Закрыть — Esc или кнопка окна.
Для игр и стабильных 50 fps лучше release-сборка:

```bash
cargo build --release
cargo run --release -p c64-app -- --roms roms --disk "games/ELITE-D.D64"
```

Запуск сразу в полноэкранном режиме:

```bash
cargo run --release -p c64-app -- --roms roms --fullscreen
```

В fullscreen кадр 384×272 вписывается в экран с сохранением пропорций;
поля чёрные, картинка не растягивается. `--scale` задаёт только размер
обычного окна. Cmd+Enter переключает режим, Esc выходит из fullscreen.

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
cargo test --locked
```

Tracked-suite: 376 тестов. Ручная game-проба в него не входит. Для
интеграционного теста процессора один раз скачайте эталонный набор
Klaus Dormann (GPL-3.0, в репозиторий не входит):

```bash
scripts/fetch-klaus-tests.sh
cargo test -p c64-core --release --test klaus -- --nocapture
```

Boot-тест `crates/c64-core/tests/boot.rs` использует реальные ROM из
`roms/` и проверяет появление `READY.` на экране.

Ручной headless-прогон игры (файл `game_probe.rs` — локальный
developers-инструмент, в репозиторий не входит):

```bash
GAME_D64="$PWD/games/ELITE-D.D64" PROBE_FRAMES=8000 RUN_FRAMES=3000 \
  cargo test --release -p c64-core --test game_probe -- --ignored --nocapture
```

## Структура

- `crates/c64-core` — вся машина, без GUI и внешних зависимостей.
- `crates/c64-app` — окно, ввод и звук.
- `docs/superpowers/specs` и `docs/superpowers/plans` — спецификация,
  планы этапов и матрица приёмки M8.
- `roms/`, `games/`, `saves/` — локальные данные, не входят в git.

## Репозиторий

GitHub: <https://github.com/alex3dm/commodore_64>

Лицензия кода — MIT.

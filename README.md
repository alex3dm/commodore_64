# Commodore 64 Emulator in Rust

[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Rust 2021](https://img.shields.io/badge/rust-2021-orange.svg)](https://www.rust-lang.org)

**English** | [Русский](#russian)

A complete Commodore 64 emulator written from scratch in Rust: 6510 CPU,
VIC-II, SID, CIA, memory banking, cartridges, a 1541 disk drive, and tape
loading (datasette: TAP, T64, WAV).

The project has passed **M8** acceptance: all ten classic games from the
list load and play correctly. M0–M8 are implemented: the application
shell, a verified 6510, PLA/ROM, two CIA 6526 chips, VIC-II with
badlines/RDY, all graphics modes, sprites, raster IRQs and border geometry,
the C64 keyboard matrix, SID 6581/8580 with three voices, ADSR and an
approximate filter, Normal 8K/16K and Ultimax CRT cartridges, joysticks via
CIA1, debugging tools, a real 1541 with D64 read/write support, and tape
loading (TAP, T64, WAV).

M8 fixed VIC geometry (boot text no longer doubles), PLA banking at
`$01=$30/$34`, CHARGEN visibility in VIC banks, parsing of D64 images with
deleted directory entries and protected images without a standard BAM
(Maniac Mansion's second side). Per-cycle border painting and an
idle/display VIC-II state model with `RC`/`VCBASE` removed artifacts on
raster splits and `YSCROLL` changes.

Exact border-opening tricks remain a known limitation.

## Games

Game images are not included in the repository. Put D64 files in `games/` or
pass a path via `--disk`. The inventory and launch examples for all games in
the list are in `games/README.md`, the acceptance matrix is in
`docs/superpowers/specs/2026-12-07-c64-m8-acceptance.md`.

Single game:

```bash
cargo run --release -p c64-app -- --roms roms --disk "games/ELITE-D.D64"
```

In the emulator window:

```text
LOAD"*",8,1
RUN
```

Press Return after each line. The game then shows an intro/title screen;
you often need to press Space or Return to get past it. If the release has
its own loader, follow its on-screen instructions.

Two sides/disks (Maniac Mansion, Last Ninja 2, Turrican II):

```bash
cargo run --release -p c64-app -- --roms roms \
  --disk games/MANIACD0.D64 --disk games/MANIACD1.D64
```

F11 or Cmd+Shift+D cycles disks. Switching is rejected while a write is in
progress.

Current acceptance status:

- all ten games from the list (The Last Ninja 2, Maniac Mansion, Pirates!,
  Impossible Mission, Paradroid, Elite, Uridium, Wizball, Turrican II,
  IK+) have been verified: they load and play correctly;
- Wizball has also been verified from tape (`WIZBALL.T64`);
- Maniac Mansion runs from the protected second-side image (`MANIACD1.D64`)
  without a standard BAM and DOS directory.

## Keyboard

- Esc — close the window; in fullscreen the first press exits fullscreen
  and the second closes the window.
- Cmd+Enter — enter borderless fullscreen and toggle back.
- Arrow keys — C64 cursor (Up/Left with Shift, as on the C64).
- F1/F3/F5/F7 — function keys; F2/F4/F6/F8 — their Shift versions.
- F9 — RUN/STOP.
- F10 — RESTORE.
- F11 or Cmd+Shift+D — cycle disks when several disks are attached
  (`--disk` or multiple `--save-disk` without `--disk`; cycles around). On
  macOS F11/Fn+F11 may be intercepted by the system (Mission Control or
  media keys); use Cmd+Shift+D instead.
- F12 or Cmd+J — joystick mode: port 2 — arrows + Space, port 1 — WASD +
  Tab. In normal mode the arrows remain the C64 cursor. The current mode is
  shown in the window title. On macOS F12 is often taken by the system
  (volume), so use Fn+F12 or Cmd+J.
- Cmd+D — debug dump of the current frame to `/tmp/c64-debug-<time>`
  (`framebuffer.ppm`, `ram.bin`, `color-ram.bin`, `state.txt`).
- Symbols: `*` — Shift+8, `(` — Shift+9, `)` — Shift+0, `+` — Shift+=,
  `:` — Shift+;, `@` — Shift+2. The quote `"` is Shift+apostrophe (on a
  Russian layout — Shift+Э). Mapping is physical: the Mac key position
  matters, not the symbol printed on it.

## Sound

SID 6581 is enabled by default; `--sid-model 8580` switches the model. The
demo melody is a custom 6502 program that runs on the emulated machine after
KERNAL boots:

```bash
cargo run -p c64-app -- --roms roms --demo-tune
```

The same sound can be saved to WAV without a window:

```bash
cargo run -p c64-app -- --roms roms --headless --demo-tune --frames 250 --wav demo.wav
```

ADSR and the filter are approximate models. The real SID players of the ten
games are verified in the M8 GUI acceptance.

## Cartridges

Standard CRT images are supported: Normal 8K (`$8000–$9FFF`), Normal 16K
(`$8000–$BFFF`), and Ultimax. The cartridge is loaded before the machine is
reset, so Ultimax takes its reset vector from ROMH.

```bash
cargo run -p c64-app -- --roms roms --demo-cart
cargo run -p c64-app -- --roms roms --cart game.crt
```

`--demo-cart` is a built-in 8K cartridge: it fills the screen with the `A`
character and demonstrates that CBM80 booting works.

Limitations: banked types (Ocean, EasyFlash), RAM/Flash chips, VIC reads of
ROMH in Ultimax, and exact edge cases of the Ultimax map remain known
limitations.

## Disks

The 1541 is emulated for real: its own 6502, 2 KB RAM, DOS ROM, two VIA
6522 chips, GCR tracks, and the IEC bus. In BASIC, `LOAD"$",8`,
`LOAD"NAME",8,1`, `SAVE`, and `N:` work. Protected and non-standard D64
images without a normal BAM and DOS directory (for example, Maniac Mansion's
second side) are also accepted: the image directory is not validated, and
sectors are read by the emulated 1541.

```bash
cargo run -p c64-app -- --roms roms --disk game.d64
cargo run -p c64-app -- --roms roms --disk game.d64 --save-disk saves/work.d64
cargo run -p c64-app -- --roms roms \
  --disk games/MANIACD0.D64 --disk games/MANIACD1.D64 \
  --save-disk saves/maniac1.d64 --save-disk saves/maniac2.d64
```

`--disk` and `--save-disk` can be repeated. Pairs are matched by index; if
there are fewer `--save-disk` options, the remaining images get
`saves/<name>.d64`, and colliding names are disambiguated with `-2`, `-3`.
An explicit `--save-disk` that matches the source or another save path is an
error. For stable names between runs, pass `--save-disk` explicitly: derived
paths depend on image order. F11 or Cmd+Shift+D cycles disks; the current
working copy is saved before the next disk is inserted.

The source D64 is never modified. `--save-disk` without `--disk` creates (or
reuses) an empty formatted disk. The working copy is saved on normal exit;
if the window or output terminates abnormally, recent changes may not reach
the disk. Switching during a write is rejected — wait for `SAVING` to finish.
On macOS F11 may be intercepted by Mission Control, and Fn+F11 may arrive as
a media key; in that case use Cmd+Shift+D.

While the 1541 motor is running, the application automatically speeds up
frame execution: 20 emulated frames per tick, with sound muted for that time.
In a release build, loading and saving take seconds instead of minutes; 1541
timing is unchanged. If a game keeps the motor running constantly and speeds
up in-game, run with `--no-warp`:

```bash
cargo run --release -p c64-app -- --roms roms --no-warp \
  --disk "games/ELITE-D.D64"
```

Pirates! saves the game to a separate image; create an empty disk:

```bash
cargo run --release -p c64-app -- --roms roms --headless --frames 0 \
  --save-disk saves/pirates-save.d64
```

## Tape

The datasette is connected to the real C64 lines (port `$01` and `/FLAG`
CIA1), so the stock KERNAL and turbo loaders work. A tape image is passed
via `--tape FILE`:

```bash
cargo run --release -p c64-app -- --roms roms --tape games/WIZBALL.T64
```

In the window, type the file name (or `LOAD"",1` to load the first file on
the tape) and run:

```text
LOAD"WIZBALL",1
RUN
```

Press Return after each line. Supported formats (detected by content, not
just by extension):

- **TAP** v0/v1 — the pulse stream as is, including turbo loaders;
- **T64** — regular PRG files; a standard CBM tape recording is built from
  them, so the stock KERNAL loads it at normal speed (turbo from T64 is not
  restored). If a PRG goes into RAM under BASIC ROM (`$A000–$BFFF`), a small
  loader is placed before it: `LOAD` loads the loader, and `RUN` disables
  BASIC ROM, repeats `LOAD`, and starts the game — this is how
  `WIZBALL.T64` works too;
- **WAV** — uncompressed PCM, 8 or 16 bit, mono or stereo. WAV serves only
  as a pulse source and is not played as audio; clean recordings and
  moderate noise are decoded, heavily damaged tapes are not guaranteed.

While the tape motor is running, the window automatically speeds up emulation
(as with the 1541). `--no-warp` disables this acceleration for both the disk
drive and the tape. Writing to tape (`SAVE` to device 1) is not supported;
`--tape` can be combined with `--disk` and `--cart`.

## Debugging

Headless dump after N frames:

```bash
cargo run -p c64-app -- --roms roms --headless --frames 250 \
  --dump-dir /tmp/c64dump --trace 256
```

The directory will contain `screen.ppm`, `ram.bin` (64 KB), `regs.txt`, and
`trace.txt`. `--trace` requires `--dump-dir`.

Interactive monitor:

```bash
cargo run -p c64-app -- --roms roms --monitor
```

Commands: `r` — registers, `m ADDR [LEN]` — memory, `b ADDR`/`b off` —
breakpoint at PC, `s [N]` — step, `c [CYCLES]` — continue, `q` — quit.

## ROM Files

To run, you need `kernal.rom`, `basic.rom`, `chargen.rom`, and `dos1541.rom`
in the `roms/` directory. The files are not included in the repository. They
can be taken from an installed VICE (Homebrew: `brew install vice`):

```bash
mkdir -p roms
cp /opt/homebrew/share/vice/C64/kernal-901227-03.bin  roms/kernal.rom
cp /opt/homebrew/share/vice/C64/basic-901226-01.bin   roms/basic.rom
cp /opt/homebrew/share/vice/C64/chargen-901225-01.bin roms/chargen.rom
cp "/opt/homebrew/share/vice/DRIVES/dos1541-325302-01+901229-05.bin" roms/dos1541.rom
```

On Intel Macs the Homebrew path starts with `/usr/local/share/vice`.

## Build and Run

```bash
cargo build
cargo run -p c64-app -- --roms roms
```

A window with the C64 boot screen. Close it with Esc or the window button.
For games and a stable 50 fps, a release build is better:

```bash
cargo build --release
cargo run --release -p c64-app -- --roms roms --disk "games/ELITE-D.D64"
```

Launch directly in fullscreen:

```bash
cargo run --release -p c64-app -- --roms roms --fullscreen
```

In fullscreen, the 384×272 frame is fitted to the screen with preserved
aspect ratio; the borders are black and the picture is not stretched.
`--scale` only sets the normal window size. Cmd+Enter toggles the mode, Esc
exits fullscreen.

Headless mode (no window) executes frames and writes a PPM screenshot;
`--wav` saves sound, `--dump-dir` saves debug files:

```bash
cargo run -p c64-app -- --roms roms --headless --frames 250 --screenshot boot.ppm
cargo run -p c64-app -- --roms roms --headless --demo-tune --frames 250 --wav demo.wav
```

Speed headroom check on a test Mac: the release binary runs 1000 frames
(20 seconds of emulation) in about 0.8 seconds, i.e. more than 20× real
time headroom.

## Tests

```bash
cargo test --locked
```

Tracked suite: 376 tests. The manual game probe is not part of it. For the
CPU integration test, download the Klaus Dormann reference suite once
(GPL-3.0, not included in the repository):

```bash
scripts/fetch-klaus-tests.sh
cargo test -p c64-core --release --test klaus -- --nocapture
```

The boot test `crates/c64-core/tests/boot.rs` uses the real ROMs from `roms/`
and checks that `READY.` appears on screen.

Manual headless game run (`game_probe.rs` is a local developer tool, not
included in the repository):

```bash
GAME_D64="$PWD/games/ELITE-D.D64" PROBE_FRAMES=8000 RUN_FRAMES=3000 \
  cargo test --release -p c64-core --test game_probe -- --ignored --nocapture
```

## Project Structure

- `crates/c64-core` — the entire machine, without GUI or external
  dependencies.
- `crates/c64-app` — window, input, and sound.
- `docs/superpowers/specs` and `docs/superpowers/plans` — specification,
  milestone plans, and the M8 acceptance matrix.
- `roms/`, `games/`, `saves/` — local data, not tracked in git.

## Repository

GitHub: <https://github.com/alex3dm/commodore_64>

Code license — MIT.

---

<a id="russian"></a>

# Эмулятор Commodore 64 на Rust

[English](#commodore-64-emulator-in-rust) | **Русский**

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

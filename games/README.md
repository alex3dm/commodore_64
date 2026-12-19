# Игры для приёмки M8

Образы игр не входят в репозиторий. Этот каталог игнорируется git,
кроме самого `README.md`. Файлы можно положить сюда или передать
абсолютными путями через `--disk`.

## Состав

| Игра | Файл(ы) | Статус |
|------|---------|--------|
| The Last Ninja 2 | `Last Ninja 2 - Disk Number 1.d64`, `...2.d64` | есть |
| Maniac Mansion | `MANIACD0.D64`, `MANIACD1.D64` | есть |
| Pirates! | `PIRATES!.D64` | есть |
| Impossible Mission | `IMPMIS1.D64` | есть |
| Paradroid | `Paradroid (1985)(Graftgold)[cr REM][t +8 REM][a][Docs].d64` | есть |
| Elite | `ELITE-D.D64` | есть |
| Uridium | `URIDIUM1.D64` или `Uridium (1986)(Hewson)[cr REM][t +7 REM][a3][Docs].d64` | есть |
| Wizball | `Wizball.d64`, `WIZBALL.T64` | есть (`WIZBALL.T64` грузится через `--tape`) |
| Turrican II | `TURRI2D0.D64`, `TURRI2D1.D64` | есть |
| IK+ | `IKPLUS.D64` | есть |

Для Wizball есть `Wizball.d64` и лента `WIZBALL.T64` (запуск с ленты:
`LOAD"WIZBALL",1`, затем `RUN`; см. пример ниже). Maniac Mansion —
двухдисковый: `MANIACD0.D64` и `MANIACD1.D64`.

## Запуск

Команды выполняются из корня репозитория; ROM-файлы должны лежать в
`roms/` (см. основной `README.md`).

Одна игра:

```bash
cargo run --release -p c64-app -- --roms roms \
  --disk "games/ELITE-D.D64"
```

В окне C64:

```text
LOAD"*",8,1
RUN
```

(Если у релиза свой загрузчик, следуйте его экрану.)

### Примеры для всех игр из списка

Однодисковые игры:

```bash
# Elite
cargo run --release -p c64-app -- --roms roms \
  --disk "games/ELITE-D.D64"

# Impossible Mission
cargo run --release -p c64-app -- --roms roms \
  --disk "games/IMPMIS1.D64"

# Paradroid
cargo run --release -p c64-app -- --roms roms \
  --disk "games/Paradroid (1985)(Graftgold)[cr REM][t +8 REM][a][Docs].d64"

# Pirates!
cargo run --release -p c64-app -- --roms roms \
  --disk "games/PIRATES!.D64"

# Uridium
cargo run --release -p c64-app -- --roms roms \
  --disk "games/URIDIUM1.D64"

# Wizball
cargo run --release -p c64-app -- --roms roms \
  --disk "games/Wizball.d64"

# Wizball с ленты (в окне: LOAD"WIZBALL",1, затем RUN)
cargo run --release -p c64-app -- --roms roms \
  --tape "games/WIZBALL.T64"

# IK+
cargo run --release -p c64-app -- --roms roms \
  --disk "games/IKPLUS.D64"
```

Двухдисковые игры:

```bash
# The Last Ninja 2
cargo run --release -p c64-app -- --roms roms \
  --disk "games/Last Ninja 2 - Disk Number 1.d64" \
  --disk "games/Last Ninja 2 - Disk Number 2.d64"

# Maniac Mansion
cargo run --release -p c64-app -- --roms roms \
  --disk "games/MANIACD0.D64" --disk "games/MANIACD1.D64"

# Turrican II
cargo run --release -p c64-app -- --roms roms \
  --disk "games/TURRI2D0.D64" --disk "games/TURRI2D1.D64"
```

Два диска (Last Ninja 2, Turrican II):

```bash
cargo run --release -p c64-app -- --roms roms \
  --disk "games/Last Ninja 2 - Disk Number 1.d64" \
  --disk "games/Last Ninja 2 - Disk Number 2.d64" \
  --save-disk saves/ln2-1.d64 --save-disk saves/ln2-2.d64
```

F11 или Cmd+Shift+D переключает диски; во время записи переключение
отклоняется.

Pirates! сохраняет на отдельный диск. Сначала создайте пустой диск:

```bash
cargo run --release -p c64-app -- --roms roms --headless --frames 0 \
  --save-disk saves/pirates-save.d64
```

Затем запустите игру с двумя дисками:

```bash
cargo run --release -p c64-app -- --roms roms \
  --disk "games/PIRATES!.D64" --disk saves/pirates-save.d64 \
  --save-disk saves/pirates-work.d64
```

Исходные D64 не изменяются; рабочие копии — в `saves/` или по явным
`--save-disk`. Перед сменой диска F11 или Cmd+Shift+D сохраняет текущую
копию.

## Приёмка

Все десять игр из списка проверены: загружаются и играются корректно
(загрузка, титульный экран/интро, музыка, управление, стабильность и
50 кадров/с). Wizball дополнительно проверен при запуске с ленты
(`WIZBALL.T64`).

# Тестовые данные

Здесь лежат внешние тестовые наборы. Они не коммитятся в репозиторий.

## Klaus Dormann 6502 functional tests

- Источник: https://github.com/Klaus2m5/6502_65C02_functional_tests
- Автор: Klaus Dormann
- Лицензия: GPL-3.0
- Файл: `6502_functional_test.bin` (образ 64 КБ, загружается по адресу `$0000`)

Скачать и проверить контрольную сумму:

```bash
scripts/fetch-klaus-tests.sh
```

Запуск теста:

```bash
cargo test -p c64-core --release --test klaus -- --nocapture
```

Успех — остановка на `PC=$3469`.

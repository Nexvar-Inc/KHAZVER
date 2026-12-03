
# KHAZ'VER

Персональное рабочее пространство для организации проектов, документов и записей.

> **Статус проекта:** разработка.
>
> Интерфейс, структура приложения и отдельные функции могут изменяться. Инструкции по сборке и поддерживаемые платформы уточняются по мере развития проекта.

## Возможности

На текущем этапе приложение включает:

- управление проектами;
- работу с документами и записями;
- напоминания;
- локальное хранение данных на SQLite;
- резервное копирование и восстановление данных из ZIP;
- синхронизацию с подключаемым устройством.

## Технологии

- **Frontend:** React, TypeScript, Vite
- **Desktop:** Tauri 2
- **Backend:** Rust
- **Database:** SQLite
- **Package manager:** pnpm

## Структура проекта

```text
KHAZVER/
├── assets/
│   └── brand/             # Логотипы, руны и графические ресурсы
├── src/                   # Frontend приложения
├── src-tauri/
│   ├── capabilities/      # Разрешения Tauri
│   ├── linux/             # Ресурсы Linux
│   ├── src/               # Rust backend
│   │   ├── schema/        # Миграции SQLite
│   │   └── store/         # Работа с данными
│   ├── tests/             # Backend-тесты
│   ├── Cargo.toml
│   └── tauri.conf.json
├── tools/
│   └── build-linux.sh     # Скрипт сборки Linux
├── package.json
├── pnpm-lock.yaml
└── README.md
```

## Требования

Для разработки и сборки необходимы:

- Git
- Node.js 24
- pnpm 11
- Rust и Cargo
- системные зависимости Tauri 2 для целевой платформы

Версии, использовавшиеся в исходной конфигурации проекта:

| Компонент | Версия |
|---|---:|
| Node.js | 24.22.3 |
| pnpm | 11.25.0 |
| Rust | 1.100.1 |

## Получение исходников

```bash
git clone https://github.com/Nexvar-Inc/KHAZVER.git
cd KHAZVER
```

Установка зависимостей:

```bash
pnpm install --frozen-lockfile
```

## Сборка

### Linux

Сборка рассчитана на Linux x86-64.

Для Debian 12 и совместимых систем установите необходимые системные пакеты:

```bash
sudo apt update
sudo apt install build-essential ca-certificates curl file pkg-config \
    libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev \
    librsvg2-dev libssl-dev libdbus-1-dev libxdo-dev
```

Установите pnpm, если он ещё не установлен:

```bash
npm install --global pnpm@11.25.0
```

Сборка DEB-пакета:

```bash
bash tools/build-linux.sh
```

Сборка DEB и AppImage:

```bash
sudo apt install patchelf libfuse2
bash tools/build-linux.sh --appimage
```

Готовые пакеты появятся в каталоге `release/`.

Скрипт самостоятельно загружает Cloudflared необходимой версии и проверяет его SHA-256. Для первой сборки требуется подключение к интернету.

### Windows

В конфигурации Tauri предусмотрена сборка Windows-установщика NSIS.

Необходимы:

- Windows;
- Rust с MSVC toolchain;
- Visual Studio Build Tools с компонентами C++;
- Node.js и pnpm;
- WebView2 Runtime.

Установка зависимостей:

```powershell
pnpm install --frozen-lockfile
```

Сборка frontend:

```powershell
pnpm build
```

Сборка приложения:

```powershell
pnpm bundle
```

**Важно:** конфигурация Windows использует дополнительные файлы NSIS:

- `src-tauri/windows/installer.nsi`
- `src-tauri/windows/shortcut-rebrand.nsh`

Их необходимо добавить в репозиторий перед сборкой Windows. Без них текущая конфигурация установщика не является самодостаточной.

## Данные приложения

Пользовательские данные хранятся локально и не должны размещаться в репозитории.

Для переноса данных предусмотрены функции резервного копирования и восстановления из ZIP внутри приложения.

Параметр `NEXUS_CONFIG_DIR` позволяет переопределить каталог конфигурации приложения.

## Разработка

Перед отправкой изменений рекомендуется проверить frontend-сборку:

```bash
pnpm build
```

Для Rust:

```bash
cd src-tauri
cargo test --locked
```

Не добавляйте в Git:

- собранные бинарники и пакеты;
- каталоги зависимостей и кэши;
- локальные базы данных и пользовательские данные;
- `.env` с локальными настройками;
- токены, пароли, приватные ключи и сертификаты.

## Лицензия

Условия использования и распространения определяются файлом [LICENSE](LICENSE).

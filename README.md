<div align="center">

<img src="docs/assets/logo.png" alt="Mirrly Proxy Logo" width="180" />

# Mirrly Proxy для Windows

**Настольный клиент и шлюз маршрутизации Telegram на базе ядра `mirrlyengine` (Rust) с поддержкой MTProto, SOCKS5, Cloudflare Worker WSS, Flowseal Anycast CDN и туннеля Cloudflare WARP MASQUE**

<br/>

**[ Русский ](README.md)** &nbsp;|&nbsp; **[ English ](README_EN.md)**

<br/>

[![Windows](https://img.shields.io/badge/Windows-10%20%7C%2011%20x64-1E293B?logo=windows&logoColor=00ADEF)](https://github.com/joycecurcirt539-dot/Mirrly-Proxy/releases)
[![Rust](https://img.shields.io/badge/Rust-mirrlyengine-1E293B?logo=rust&logoColor=DEA584)](Cargo.toml)
[![Tauri](https://img.shields.io/badge/Tauri_v2-WebView2-1E293B?logo=tauri&logoColor=24C8DB)](crates/mirrly-desktop/tauri.conf.json)
[![Cloudflare](https://img.shields.io/badge/Cloudflare-Workers_%26_WARP-1E293B?logo=cloudflare&logoColor=F38020)](assets/worker.js)
<br/>
[![Release](https://img.shields.io/badge/Релиз-v2.1.4-1E293B?logo=github&logoColor=00E676)](https://github.com/joycecurcirt539-dot/Mirrly-Proxy/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/joycecurcirt539-dot/Mirrly-Proxy/total?color=1E293B&logo=github&logoColor=0088CC)](https://github.com/joycecurcirt539-dot/Mirrly-Proxy/releases)
[![Stars](https://img.shields.io/github/stars/joycecurcirt539-dot/Mirrly-Proxy?color=1E293B&logo=github&logoColor=F5A623)](https://github.com/joycecurcirt539-dot/Mirrly-Proxy/stargazers)
[![Language](https://img.shields.io/badge/Языки-RU_%7C_EN_%7C_FA_RTL-1E293B)](#интерфейс)
[![Telegram](https://img.shields.io/badge/Telegram-@WhyOKyHb-1E293B?logo=telegram&logoColor=26A5E4)](https://t.me/WhyOKyHb)
[![License](https://img.shields.io/badge/Лицензия-MIT-1E293B)](LICENSE)

<br/>

<img src="docs/assets/release_v2_1_4_collage.png" alt="Mirrly Proxy Desktop Preview" width="920" />

<br/>

---

<h3>Поддержать разработку</h3>

Mirrly Proxy — бесплатный клиент с открытым исходным кодом. Поддержать развитие проекта можно удобным способом:

[![CloudTips](https://img.shields.io/badge/CloudTips-СБП_%C2%B7_Mir_Pay-1E293B?style=for-the-badge&labelColor=0F172A&logo=contactlesspayment&logoColor=00E676)](https://pay.cloudtips.ru/p/e8c24aee)
&nbsp;
[![Яндекс Чаевые](https://img.shields.io/badge/Яндекс_Чаевые-СБП_%C2%B7_Яндекс_Пэй-1E293B?style=for-the-badge&labelColor=0F172A&logo=lightning&logoColor=FFCC00)](https://tips.yandex.ru/guest/payment/3754149)
&nbsp;
[![DaLink](https://img.shields.io/badge/DaLink-Карты_%C2%B7_Кошельки-1E293B?style=for-the-badge&labelColor=0F172A&logo=githubsponsors&logoColor=26A5E4)](https://dalink.to/cartneyzix)

---

</div>

## 1. Что такое Mirrly Proxy

**Mirrly Proxy** — клиент для Windows (x64), объединяющий локальный прокси-шлюз Telegram и системный туннель Cloudflare WARP MASQUE в едином интерфейсе MirrlyUI.

Для проксирования Telegram Desktop, Kotatogram, AyuGram и Unigram приложение не требует перехвата всего трафика системы: локальные слушатели `MTProto` (`127.0.0.1:10443`) и `SOCKS5` (`127.0.0.1:10888`) направляют соединения через ядро `mirrlyengine` по каналам Cloudflare Worker (`WSS`) или Flowseal Anycast (`CDN`). При необходимости туннелирования всей системы доступен режим `VPN` на базе собственной службы Windows (`mirrly-vpn-service.exe`), адаптера Wintun и протокола WARP MASQUE (`HTTP/3` / `HTTP/2`).

---

## 2. Основные возможности

* **Протоколы проксирования Telegram**
  * `MTProto` (`127.0.0.1:10443`): поддержка Fake-TLS (`ee`-секрет с произвольным SNI-доменом) и `dd`-маскировки, мультиплексирование по дата-центрам Telegram `DC1–DC5`.
  * `SOCKS5` (`127.0.0.1:10888`): TCP-прокси с опциональной аутентификацией (логин/пароль шифруются Windows DPAPI) и привязкой к loopback IPv4/IPv6.
* **Два режима восходящего канала (Uplink)**
  * `Flowseal Anycast CDN`: автоматическая ротация и прогрев пула Edge-узлов.
  * `Cloudflare Worker WSS`: собственный HTTPS/WSS-воркер на бесплатном тарифе Cloudflare Workers с авторизацией через OAuth или API-токен и автодеплоем скрипта [`assets/worker.js`](assets/worker.js).
* **Туннель WARP MASQUE (`VPN`)**
  * Транспорт `HTTP/3` (QUIC) и `HTTP/2` поверх BoringSSL/quiche (`third_party`), адаптер Wintun `0.14.1`, поддержка ключей WARP+ и учётных данных в DPAPI.
* **Мониторинг и диагностика сети**
  * Живой волновой индикатор качества канала **SQI (`%`)** на главном экране и двойной экран диагностики (`Чаты и медиа`, `Пул узлов`) с замером RTT, джиттера, процента доставки пакетов и готовности сервисов Telegram (`Сообщения`, `Фото и видео`, `Тяжёлые файлы`, `Голос и видеозвонки`).
  * Встроенная проверка и выдача исключения AppContainer Loopback для клиента Unigram из Microsoft Store (`crates/mirrly-uwp`).
* **Автоматизация и интерфейс MirrlyUI**
  * Кастомный системный трей Windows (`tray_popup`): быстрый виджет по левому клику и тёмное меню по правому клику с нулевым расходом памяти WebView2 при сворачивании главного окна.
  * Автопилот подбора параметров обхода DPI (`tls_split`, задержка, режим пула), таймер сна с быстрым продлением и недельное расписание работы по дням недели.
  * Локализация интерфейса на русский, английский и персидский языки (с полноценным `RTL`).
  * Видео- и графические фоны, настраиваемая акцентная палитра (включая цвет Windows DWM), системный трей, автопроверка обновлений со сверкой `SHA-256` и встроенная мини-игра «Кибер-Змейка» (`20x30`).

---

## 3. Интерфейс

| Главный экран | Переключатель маршрутов | Диагностика сети | Кибер-Змейка |
| :---: | :---: | :---: | :---: |
| <img src="docs/assets/screen-home.png" alt="Главный экран Mirrly Proxy" width="210" /> | <img src="docs/assets/screen-uplink.png" alt="Выбор маршрута" width="210" /> | <img src="docs/assets/screen-diagnostics.png" alt="Диагностика сети" width="210" /> | <img src="docs/assets/screen-snake.png" alt="Кибер-Змейка" width="210" /> |

---

## 4. Установка: Установщик и Portable

Актуальные сборки публикуются в разделе [Releases](https://github.com/joycecurcirt539-dot/Mirrly-Proxy/releases):

| Вариант | Файл | Назначение и хранение данных |
| :--- | :--- | :--- |
| **Официальный установщик** | `MirrlyProxy-Setup.exe` | Нативный Direct2D-инсталлятор со встроенными бинарниками и деинсталлятором `mirrly-proxy-uninstall.exe`. Устанавливает приложение, ярлыки и регистрирует деинсталлятор; конфигурация хранится в `%APPDATA%\MirrlyProxy`. |
| **Портативная версия** | `MirrlyProxy-v2.1.4-Portable.zip` | Готовый архив без установки (`mirrly-proxy.exe`, `mirrly-vpn-service.exe`, `wintun.dll`, `portable.flag`). Пока рядом с `.exe` присутствует файл `portable.flag`, настройки, кэш Cloudflare и логи сохраняются локально в папке `.\data`. |

> Перед запуском рекомендуется сверять контрольную сумму `SHA-256` загруженного файла со значениями на странице конкретного релиза (`Get-FileHash -Algorithm SHA256 MirrlyProxy-Setup.exe`).

---

## 5. Быстрый старт и настройка Cloudflare Worker

1. Запустите `MirrlyProxy-Setup.exe` или распакуйте `MirrlyProxy-v2.1.4-Portable.zip` в каталог с правами записи.
2. Выберите режим (`MTProto`, `SOCKS5` или `VPN`) и нажмите центральную кнопку запуска.
3. Нажмите **«В Telegram»** (либо **«Копировать»**) — клиент автоматически откроет глубокую ссылку `tg://proxy?...` или `tg://socks?...`.
4. **Подключение собственного Cloudflare Worker (опционально):**
   * Нажмите центральную кнопку выбора маршрута внизу главного экрана -> **«Аккаунт Cloudflare»**.
   * Войдите через **OAuth** или вставьте **API Token** (с правами `Workers Scripts: Edit` и `Account Settings: Read`) и нажмите **«Развернуть воркер»** — приложение само загрузит скрипт [`assets/worker.js`](assets/worker.js) на ваш поддомен `*.workers.dev`.

---

## 6. Структура репозитория

```text
Mirrly Proxy/
├── assets/                 # Иконки, обои, скрипт worker.js
├── crates/
│   ├── mirrly-desktop/     # Приложение Tauri v2 (IPC, обновление, конфиг, Cloudflare, трей)
│   ├── mirrly-installer/   # Установщик MirrlyProxy-Setup.exe на Direct2D со встроенным payload
│   ├── mirrly-uninstaller/ # Деинсталлятор с манифестом установленных файлов
│   ├── mirrly-masque/      # Контроллер WARP MASQUE и служба IP-туннеля
│   ├── mirrly-vpn-service/ # Фоновая служба Windows для Wintun + MASQUE
│   ├── mirrly-snake/       # Движок игры «Кибер-Змейка» (Rust)
│   ├── mirrly-uwp/         # Инспекция и выдача исключений Loopback для UWP/Unigram
│   └── usque-*/            # Транспортный стек HTTP/3 и HTTP/2 CONNECT-IP (MASQUE)
├── docs/assets/            # Логотип, превью-баннер и скриншоты интерфейса
├── oracle/fixtures/        # Проверочные фикстуры протокола и заголовков CONNECT
├── third_party/            # Патченные boring-sys, quiche и Wintun
├── ui/                     # Интерфейс WebView2 (TypeScript + CSS, сборка через esbuild)
├── build_windows.ps1       # Скрипт сборки и тестирования с корректным линкером MSVC/Windows
├── build_release.ps1       # Полная релизная сборка Installer + Portable ZIP и подсчёт SHA-256
├── CHANGELOG.md
├── LICENSE
└── NOTICE.md
```

---

## 7. Сборка из исходного кода

**Требования:**
* Windows 10/11 (x64) с Visual Studio Build Tools 2022 (`MSVC v143` + `Windows 10/11 SDK`), `CMake` и `NASM` (для сборки `boring-sys`).
* Rust (`edition 2024`, toolchain `1.97.1+`) и Node.js `20+`.
* Локальный каталог `mirrlyengine` на одном уровне с репозиторием (`../mirrlyengine`, согласно [`Cargo.toml`](Cargo.toml)).

```powershell
# 1. Установка зависимостей фронтенда
npm --prefix ui ci

# 2. Юнит-тесты Rust
.\build_windows.ps1 test -p mirrly-desktop -p mirrly-snake -p mirrly-masque -p mirrly-uwp

# 3. Полная релизная сборка (создаёт dist\MirrlyProxy-Setup.exe и dist\MirrlyProxy-v2.1.4-Portable.zip)
.\build_release.ps1
```

---

## 8. Безопасность, приватность и лицензия

* Все конфиденциальные параметры (пароль SOCKS5, учётные данные WARP, токены Cloudflare) шифруются локально средствами **Windows DPAPI** с привязкой к профилю пользователя.
* Приложение не собирает телеметрию и не отправляет пользовательские данные на сторонние серверы.
* Загружайте официальные сборки только из репозитория `github.com/joycecurcirt539-dot/Mirrly-Proxy` и канала [@WhyOKyHb](https://t.me/WhyOKyHb).
* Проект распространяется под лицензией [MIT](LICENSE). Используемые сторонние компоненты перечислены в [NOTICE.md](NOTICE.md).

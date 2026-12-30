# Права и источники

Tarkov's Secretary — неофициальный некоммерческий проект игроков. Он не связан с Battlestate Games Limited, не одобрен и не поддерживается ею.

## Escape from Tarkov

Escape from Tarkov, Escape from Tarkov: Arena, их названия, логотипы, тексты заданий, названия и изображения предметов, локаций, торговцев и персонажей, а также снимки из игры являются собственностью [Battlestate Games Limited](https://www.battlestategames.com/). Все права на эти материалы принадлежат правообладателю. Официальный сайт игры: [escapefromtarkov.com](https://www.escapefromtarkov.com/).

Материалы игры используются только для справки игрокам. Лицензия MIT из файла [LICENSE](LICENSE) на них не распространяется и никаких прав на них не даёт. Если вы правообладатель и считаете, что какой-то материал размещён неправомерно, откройте обращение в разделе Issues репозитория — материал будет убран.

## Что делает и чего не делает программа

Программа читает текстовые журналы игры из папки `Logs` и имена файлов снимков экрана, которые игра сохраняет сама. Она не читает и не изменяет память игры, не вмешивается в клиент и сетевой обмен, не пишет в папку игры, не обращается к игровому аккаунту.

## Код

Исходный код программы и инструментов (`native/`, `tools/`) распространяется по лицензии [MIT](LICENSE). Используемые библиотеки Rust подключаются через Cargo и распространяются по своим лицензиям (MIT, Apache-2.0 и совместимые): [egui и eframe](https://github.com/emilk/egui), [image](https://github.com/image-rs/image), [resvg](https://github.com/linebender/resvg), [serde](https://github.com/serde-rs/serde), [regex](https://github.com/rust-lang/regex), [chrono](https://github.com/chronotope/chrono), [rfd](https://github.com/PolyMeilex/rfd), [sha2](https://github.com/RustCrypto/hashes) и другие из `native/Cargo.lock`.

## Источники данных

| Что | Где лежит | Источник | Условия |
|---|---|---|---|
| Задания, предметы, торговцы, убежище, крафты и бартеры, выходы, замки, точки лута, контейнеры | `data/*.json` | [Tarkov.dev API](https://tarkov.dev/api/) сообщества [The Hideout](https://github.com/the-hideout) | Открытые данные сообщества; код проекта — [MIT](https://github.com/the-hideout/tarkov-dev/blob/main/LICENSE) и [GPL-3.0](https://github.com/the-hideout/tarkov-api/blob/main/LICENSE). Сами игровые данные принадлежат Battlestate Games |
| Цены барахолки (загружаются программой по сети, по желанию) | не хранятся в репозитории | [Tarkov.dev API](https://tarkov.dev/api/) | То же |
| Интерактивные планы локаций (SVG) | `assets/maps/*.svg` | [tarkov-dev-svg-maps](https://github.com/the-hideout/tarkov-dev-svg-maps), автор Shebuka и участники The Hideout | [CC BY-NC-SA 4.0](https://creativecommons.org/licenses/by-nc-sa/4.0/): с указанием авторов, без коммерческого использования, производные — на тех же условиях. Лицензия прямо запрещает использование в читах, радарах и ботах |
| Планы-плитки Лаборатории, Лабиринта и Ледокола, спутниковые подложки | `assets/maps/*.png`, `assets/sat/` | Карты [Tarkov.dev](https://tarkov.dev/maps) | Материалы Tarkov.dev и авторов карт; изображения местности принадлежат Battlestate Games |
| Печатные планы локаций | `assets/icons/` | Авторы, указанные на Tarkov.dev: [Jindouz](https://www.reddit.com/user/Jindouz), [monkimonkimonk](https://www.reddit.com/user/monkimonkimonk/), [re3mr](https://reemr.se), [Lorathor](https://www.reddit.com/user/Lorathor6/), [xTycho](https://www.reddit.com/user/Tychodelouw/), Shebuka | Права принадлежат авторам карт |
| Значки предметов и торговцев, карточки заданий | `assets/icons/`, `data/icons.json`, архив выпуска | Изображения из игры, получены через Tarkov.dev | © Battlestate Games |
| Уровни лояльности и отметки «нужно для Коллекционера», места появления предметов (только факты: названия и числа), порядок глав сюжета | `data/requirements.json`, `data/finds.json`, `tools/story_src.py` | [Tarkov.Help](https://tarkov.help/ru) | Использованы сведения об игре; тексты сайта не копируются, формулировки свои |
| Русские подписи на планах, подсказки к заданиям, тексты шагов сюжета, значки контейнеров | `data/labels-ru.json`, `data/tips.json`, `tools/story_src.py`, `native/src/ui_boxes.rs` | Собственные материалы проекта | MIT |
| Способ определения позиции по имени снимка экрана | `native/src/raid.rs` | Формат имён описан в проекте [TarkovTracker](https://github.com/tarkovtracker-org/TarkovTracker); реализация своя | — |

## Фотографии к заданиям

Фотографии мест выполнения заданий в репозитории не хранятся. Они входят только в архив выпуска (папка `assets/photos`) и остаются собственностью своих авторов и Battlestate Games. Источник каждого файла записан в `assets/photos/CREDITS.csv` внутри архива:

| Источник | Что взято |
|---|---|
| [Tarkov.Help](https://tarkov.help/ru) | Снимки мест и ориентиров из руководств по заданиям |
| [Escape from Tarkov Wiki](https://escapefromtarkov.fandom.com/wiki/Escape_from_Tarkov_Wiki) (на условиях лицензии Creative Commons, указанной на сайте вики), [TarkovHead](https://www.tarkovhead.com/ru/), [TarkovTactical](https://tarkovtactical.ru/) | Снимки отдельных мест |
| [Tarkov.dev](https://tarkov.dev) | Карточки заданий из игры |
| Battlestate Games: страницы игры в [Steam](https://store.steampowered.com/app/3932890/) и [Arena](https://arena.tarkov.com/) | Официальные снимки интерфейса и арен |
| Tarkov's Secretary | Памятки, собранные в программе |

Авторы этих сайтов не участвовали в проекте и не отвечают за него. По запросу автора или правообладателя его материалы будут удалены из выпуска.

## Отказ от гарантий

Программа и данные предоставляются «как есть». Данные собраны на дату снимка и могут отличаться от текущей версии игры. Используйте программу на свой риск и с соблюдением лицензионного соглашения игры.

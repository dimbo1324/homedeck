"""Every string the bot says to the owner (Russian). Text with <angle brackets> is Telegram
HTML; anything that comes from a person, a chat or a model is escaped by the caller."""

from typing import Final

START: Final = (
    "<b>HomeDeck Server</b>\n"
    "Я слежу за сбором из Telegram, отвечаю на вопросы по архиву и публикую дайджесты.\n\n"
    "Просто напишите вопрос, чтобы спросить агента. Все действия кнопками — в /menu, "
    "команды — в /help."
)

HELP: Final = (
    "<b>Команды</b>\n"
    "/menu — все действия кнопками, запоминать команды не нужно\n"
    "/prompts — готовые запросы агенту одной кнопкой\n"
    "/status — сервисы, сборщик, очереди, диск, GPU\n"
    "/chats — чаты и кнопки управления\n"
    "/add &lt;ссылка|@username&gt; — добавить чат\n"
    "/pause [чат], /resume [чат] — пауза и продолжение сбора\n"
    "/search &lt;запрос&gt; [период] — поиск (период: «| за неделю» или в конце)\n"
    "/ask &lt;вопрос&gt; — новый разговор с агентом; обычный текст продолжает разговор\n"
    "/hot [day|week|month] — горячие темы\n"
    "/digest [период] [канал] — собрать черновик дайджеста\n"
    "/digests — черновики, история, режим manual/auto\n"
    "/jobs — расписание и запуск сейчас\n"
    "/media — очереди расшифровки, OCR, ссылок\n"
    "/usage — обращения к LLM за день и неделю\n"
    "/spending — токены за сегодня против дневных лимитов платных моделей\n"
    "/interests — профиль интересов\n"
    "/login — вход в Telegram (код вводить с пробелами)\n"
    "/logout — выйти из аккаунта сборщика\n"
    "/trim &lt;процент&gt; [чат] — урезать архив\n"
    "/report — утренний и недельный отчёты системы\n"
    "/backup — резервная копия базы и архив логов сейчас\n"
    "/export — заметки для Obsidian: дайджесты, удачные ответы, отчёты\n"
    "/storage — диски хранилища: что где записывается\n"
    "/cleanup — удалить данные системы: выбранное или всё\n"
    "/logs &lt;сервис&gt; [N] — последние строки лога\n"
    "/settings — ключевые настройки\n"
    "/cancel — отменить текущий ввод"
)

CANCELLED: Final = "Отменено."
NOTHING_TO_CANCEL: Final = "Сейчас нечего отменять."
INTERNAL_ERROR: Final = "Внутренняя ошибка бота. Подробности в логе, ничего секретного там нет."
CONFIRM_EXPIRED: Final = "Подтверждение устарело"
CONFIRM_CANCELLED: Final = "Действие отменено."
CONFIRM_YES: Final = "✅ Подтвердить"
CONFIRM_NO: Final = "❌ Отмена"
CONFIRM_NOTE: Final = "Кнопка действует 60 секунд."
STALE_BUTTON: Final = "Кнопка устарела, откройте список заново."
WORKING: Final = "Секунду…"

API_ERRORS: Final = {
    "unauthorized": "Сервер не принял токен бота.",
    "forbidden": "Сервер отказал в доступе.",
    "not_found": "Не найдено.",
    "bad_request": "Некорректный запрос",
    "conflict": "Состояние изменилось",
    "confirmation_required": "Нужно подтверждение.",
    "collector_unavailable": "Сборщик сейчас не отвечает.",
    "upstream": "Сбой во внешнем сервисе",
    "internal": "Внутренняя ошибка сервера.",
    "timeout": "Сервер не ответил вовремя.",
    "unavailable": "Сервер недоступен.",
    "protocol": "Сервер вернул непонятный ответ.",
}

# --- status ---
STATUS_TITLE: Final = "<b>Состояние сервера</b>"
WHATS_NEW_TITLE: Final = "<b>Сервер обновлён до версии {version}</b>"
STATUS_NO_COLLECTOR: Final = "Сборщик: нет данных"
SERVICE_STATES: Final = {"up": "🟢", "late": "🟡", "down": "🔴", "unknown": "⚪"}

# --- chats ---
CHATS_EMPTY: Final = "Библиотека чатов пуста. Добавьте чат: /add @username"
CHATS_TITLE: Final = "<b>Чаты</b>"
CHAT_NOT_FOUND: Final = "Чат не найден. Откройте /chats."
CHAT_AMBIGUOUS: Final = "Под запрос подходит несколько чатов, уточните:"
ADD_USAGE: Final = "Использование: /add &lt;ссылка|@username|id&gt;"
ADD_BAD_REFERENCE: Final = "Не похоже на ссылку, @username или числовой id чата."
ADD_DONE: Final = "Чат добавлен, сборщик подхватит его."
PAUSE_ALL: Final = "Сбор приостановлен для всех чатов."
RESUME_ALL: Final = "Сбор продолжен для всех чатов."
PAUSE_ONE: Final = "Пауза: чат поставлен на паузу."
RESUME_ONE: Final = "Сбор по чату продолжен."
RECHECK_STARTED: Final = "Перепроверка запущена."
TAGS_PROMPT: Final = (
    "Пришлите теги через запятую (пустое сообщение «-» очистит теги). /cancel — отмена."
)
TAGS_SAVED: Final = "Теги сохранены."
LOCAL_ON: Final = "Чат помечен local_only: его тексты не уходят в облачные модели."
LOCAL_OFF_ASK: Final = (
    "Снять local_only? Тексты этого чата смогут обрабатываться облачными моделями."
)
LOCAL_OFF_DONE: Final = "local_only снят."
DELETE_ASK: Final = "Удалить чат из библиотеки? Архив на диске не удаляется."
DELETE_DONE: Final = "Чат удалён из библиотеки."

# --- search / ask ---
SEARCH_USAGE: Final = "Использование: /search &lt;запрос&gt; [| период]"
SEARCH_EMPTY: Final = "Ничего не найдено."
SEARCH_EXPIRED: Final = "Результаты поиска устарели, повторите запрос."
ASK_USAGE: Final = "Использование: /ask &lt;вопрос&gt; или просто напишите вопрос."
ASK_UNVERIFIED: Final = "⚠️ Не подтверждены источниками (ссылок нет): {markers}"
ASK_SOURCES: Final = "<b>Источники</b>"
ASK_REFRESH: Final = "🔄 Без кэша"
ASK_REFRESH_EXPIRED: Final = "Вопрос уже не сохранён, задайте его заново."
RATE_UP: Final = "👍"
RATE_DOWN: Final = "👎"
RATE_MARK: Final = " ✓"
RATE_SET_UP: Final = "Оценка сохранена: хороший ответ."
RATE_SET_DOWN: Final = "Оценка сохранена: плохой ответ."
RATE_WITHDRAWN: Final = "Оценка снята."
RATE_GONE: Final = "Этого ответа уже нет в базе."
RATE_UNKNOWN: Final = "Эта кнопка устарела."
HOT_EMPTY: Final = "Горячих тем за этот период нет."
HOT_USAGE: Final = "Использование: /hot [day|week|month]"

# --- digests ---
DIGEST_BUILD_STARTED: Final = "Черновик собирается, пришлю, когда будет готов."
DIGESTS_EMPTY: Final = "Дайджестов пока нет."
DIGEST_BTN_PUBLISH: Final = "Опубликовать"
DIGEST_BTN_REWRITE: Final = "Переписать"
DIGEST_BTN_EDIT: Final = "Изменить текст"
DIGEST_BTN_REJECT: Final = "Отклонить"
DIGEST_REMOVE_ITEM: Final = "Убрать пункт {n}"
DIGEST_PUBLISH_REQUESTED: Final = "Публикация запрошена."
DIGEST_REJECTED: Final = "Дайджест отклонён."
DIGEST_ITEM_REMOVED: Final = "Пункт {n} убран."
DIGEST_REWRITE_PROMPT: Final = (
    "Напишите пожелания к новой редакции одним сообщением или нажмите кнопку. /cancel — отмена."
)
DIGEST_REWRITE_NO_WISHES: Final = "Переписать без пожеланий"
DIGEST_REWRITE_STARTED: Final = "Переписываю, пришлю новый черновик."
DIGEST_EDIT_PROMPT: Final = (
    "Пришлите новый текст дайджеста в Markdown одним сообщением. /cancel — отмена."
)
DIGEST_EDIT_TOO_LONG: Final = "Текст слишком длинный (лимит 20000 символов)."
DIGEST_EDITED: Final = "Текст обновлён."
DIGEST_FEEDBACK_THANKS: Final = "Спасибо, учту"
DIGEST_STATUS_NAMES: Final = {
    "building": "собирается",
    "draft": "черновик",
    "approved": "одобрен",
    "published": "опубликован",
    "rejected": "отклонён",
    "failed": "не собрался",
}
DIGEST_PUBLISHED_NOTICE: Final = "✅ Дайджест №{id} опубликован в {target}."
DIGEST_REJECTED_NOTICE: Final = "Дайджест №{id} отклонён."
DIGEST_AUTO_NOTICE: Final = (
    "⏱ Дайджест №{id} будет опубликован в {when} в {target}, если вы не отклоните его."
)
DIGEST_PUBLISH_FAILED: Final = "❌ Не удалось опубликовать дайджест №{id} в {target}: {reason}"
DIGEST_MODE_AUTO_ASK: Final = (
    "Включить автопубликацию? Дайджесты будут выходить в канал сами через {hours} ч, "
    "если вы их не отклоните."
)
DIGEST_MODE_SET: Final = "Режим дайджестов: {mode}."
TELEGRAPH_LINK: Final = "Полная версия"

# --- jobs / media / usage ---
JOBS_EMPTY: Final = "Расписание пусто."
JOB_STARTED: Final = "Задача «{name}» запущена."
MEDIA_TITLE: Final = "<b>Медиа и ссылки</b>"
MEDIA_STATUS_NAMES: Final = {
    "pending": "в очереди",
    "deferred": "ждут",
    "done": "готово",
    "ok": "готово",
    "failed": "ошибка",
    "skipped": "пропущено",
    "blocked": "закрыто сайтом",
    "error": "ошибка",
    "too_large": "слишком большое",
    "unsupported": "формат не поддерживается",
}
MEDIA_WAIT_REASONS: Final = {
    "night_window": "ночного окна",
    "part_offline": "отключённый диск",
}
USAGE_TITLE: Final = "<b>Обращения к LLM</b>"
USAGE_EMPTY: Final = "обращений не было"

# --- spending (Q73 item 9) ---
SPENDING_TITLE: Final = "<b>Токены за сегодня</b> · {day} ({zone})"
SPENDING_EMPTY: Final = "Сегодня к моделям никто не обращался."
SPENDING_LINE_LIMIT: Final = "• <b>{alias}</b>: {tokens} из {limit} ({percent}%) — {status}"
SPENDING_LINE_PLAIN: Final = "• <b>{alias}</b>: {tokens} ток. — {status}"
SPENDING_STATUS_WORDS: Final = {
    "free": "бесплатная, без лимита",
    "unlimited": "платная, лимит не задан",
    "ok": "в норме",
    "warning": "⚠️ близко к лимиту",
    "limit_reached": "🚨 лимит исчерпан",
}
SPENDING_CALLS: Final = "   обращений {calls} ({tokens_in}+{tokens_out} ток.), отказов {refused}"
SPENDING_ESTIMATED: Final = "   без точного счёта (оценка): {calls} отв., {tokens} ток."
SPENDING_MODEL_LINE: Final = "   · {model}: {calls} обращ., {tokens} ток."
SPENDING_MODEL_UNNAMED: Final = "модель не названа"
SPENDING_CHAINS: Final = "<b>Цепочки моделей</b>"
SPENDING_CHAIN_WORDS: Final = {
    "ok": "в порядке",
    "degraded": "ответы идут от слабых запасных моделей",
    "exhausted": "бесплатные модели исчерпаны",
}
SPENDING_CHAIN_LINE: Final = (
    "• {alias}: {state} (обычных {clean}, слабых {degraded}, без ответа {exhausted})"
)
SPENDING_WARN_AT: Final = "Предупреждение — при {percent}% лимита."

# --- interests ---
INTERESTS_EMPTY: Final = "Профиль интересов пуст."
INTEREST_ADD: Final = "➕ Добавить пример"
INTEREST_PICK_TOPIC: Final = "К какой теме относится пример?"
INTEREST_TEXT_PROMPT: Final = "Пришлите текст примера одним сообщением. /cancel — отмена."
INTEREST_POLARITY_PROMPT: Final = "Это положительный пример или отрицательный?"
INTEREST_POSITIVE: Final = "👍 Положительный"
INTEREST_NEGATIVE: Final = "👎 Отрицательный"
INTEREST_SAVED: Final = "Пример добавлен."

# --- login ---
LOGIN_PHONE_PROMPT: Final = (
    "Пришлите номер телефона аккаунта сборщика в международном формате, например +59899123456. "
    "Сообщение с номером я удалю. Пароль 2FA бот не спрашивает. /cancel — отмена."
)
LOGIN_BAD_PHONE: Final = "Не похоже на номер телефона. Пример: +59899123456"
LOGIN_CODE_PROMPT: Final = (
    "Код отправлен в Telegram. <b>Введите его с пробелами между цифрами</b>, например "
    "<code>1 2 3 4 5</code>: Telegram аннулирует код, который отправлен сообщением целиком."
)
LOGIN_CODE_NO_SEPARATORS: Final = (
    "Код нужно вводить с пробелами между цифрами: 1 2 3 4 5. Если вы отправили его слитно, "
    "Telegram мог его аннулировать — запросите новый через /login."
)
LOGIN_OK: Final = "✅ Вход выполнен."
LOGIN_PASSWORD_NEEDED: Final = (
    "Нужен пароль 2FA. Бот его не запрашивает: выполните на сервере "  # noqa: S105
    "<code>hdctl telegram login</code>."
)
LOGIN_FAILED: Final = "Вход не удался: {problem}"
LOGIN_CODE_AGAIN: Final = "{problem}. Введите код ещё раз с пробелами или /cancel."
LOGIN_WAIT: Final = "Telegram просит подождать {wait}"
LOGIN_PROBLEMS: Final = {
    "wrong_code": "Код не подошёл",
    "code_expired": "Код устарел, запросите новый через /login",
    "wrong_password": "Пароль 2FA не подошёл",
    "bad_phone": "Telegram не принял этот номер",
    "no_login": "вход не начат, начните с /login",
    "peer_flood": "Telegram временно ограничил аккаунт",
    "session_revoked": "сессия отозвана в Telegram",
    "network": "нет связи с Telegram",
    "timeout": "Telegram не ответил вовремя",
}
LOGOUT_ASK: Final = "Выйти из Telegram-аккаунта сборщика? Сбор остановится до нового входа."
LOGOUT_DONE: Final = "Сборщик вышел из аккаунта."

# --- trim / logs / settings ---
TRIM_USAGE: Final = "Использование: /trim &lt;процент 1-99&gt; [чат]"
TRIM_ASK: Final = "Урезать архив на {percent}% {scope}? Старые записи будут удалены с диска."
TRIM_SCOPE_ALL: Final = "во всех чатах"
TRIM_DONE: Final = "Архив урезан."
LOGS_USAGE: Final = "Использование: /logs &lt;сервис&gt; [N]"
LOGS_EMPTY: Final = "Логов нет."
SETTINGS_TITLE: Final = "<b>Настройки</b>"
SETTINGS_TARGET_PROMPT: Final = (
    "Пришлите канал для публикации: @username или числовой id. /cancel — отмена."
)
SETTINGS_TARGET_BAD: Final = "Нужен @username канала или числовой id."
SETTINGS_SAVED: Final = "Сохранено."

# --- alerts ---
ALERT_EMOJI: Final = {"info": "ℹ️", "warning": "⚠️", "critical": "🚨"}
ALERT_REPEATED: Final = "(повторялось ещё {count} р.)"
ALERT_DISK_FREED: Final = (
    "<b>Удалена старая переписка</b>\n"
    "На диске архива стало мало места, и сборщик удалил самые старые файлы: {parts}, "
    "освобождено {gigabytes} ГБ. Эти сообщения пропадут и из поиска. Последние дни не тронуты.\n"
    "Чтобы это не повторилось, освободите место или подключите диск: /storage."
)

# --- strangers ---
STRANGER_ACTION: Final = "stranger"

# --- menu ---
MENU_OPEN_BUTTON: Final = "📋 Меню"
MENU_HOME: Final = "<b>Меню</b>\nВыберите раздел."
MENU_BACK: Final = "◀ Назад"
MENU_HOME_BUTTON: Final = "◀ В меню"
MENU_GROUP_TITLES: Final = {
    "search_ask": "🔍 Поиск и вопросы",
    "prompts": "📝 Готовые запросы",
    "digest_menu": "📰 Дайджесты",
    "chats_menu": "💬 Чаты и сбор",
    "stats": "📊 Статистика и расход",
    "upkeep": "🛠 Обслуживание",
    "settings_menu": "⚙️ Настройки и вход",
    "help_menu": "❓ Справка",
}
MENU_ITEM_LABELS: Final = {
    "search": "🔍 Поиск по архиву",
    "ask": "💭 Вопрос агенту",
    "digest": "📰 Собрать дайджест",
    "digests": "📚 Дайджесты и режим",
    "chats": "💬 Список чатов",
    "add": "➕ Добавить чат",
    "pause": "⏸ Пауза сбора",
    "resume": "▶ Продолжить сбор",
    "hot": "🔥 Горячие темы",
    "usage": "💸 Расход LLM",
    "spending": "🚦 Лимит токенов",
    "report": "📋 Отчёты системы",
    "status": "🩺 Состояние сервера",
    "jobs": "⏱ Расписание задач",
    "logs": "📜 Лог сервиса",
    "media": "🎞 Очереди медиа и ссылок",
    "trim": "✂️ Урезать архив",
    "backup": "💾 Резервная копия",
    "export": "📓 Заметки для Obsidian",
    "storage": "💽 Диски хранилища",
    "cleanup": "🧹 Очистка данных",
    "settings": "⚙️ Настройки",
    "interests": "🎯 Профиль интересов",
    "login": "🔑 Вход в Telegram",
    "logout": "🚪 Выйти из аккаунта",
    "help": "📖 Список команд",
    "cancel": "✖️ Отменить ввод",
}
MENU_GROUP_HINTS: Final = {
    "search_ask": "Найти в архиве или спросить агента.",
    "digest_menu": "Собрать черновик и управлять публикацией.",
    "chats_menu": "Чаты библиотеки и сбор сообщений.",
    "stats": "Что обсуждают, сколько стоят обращения к моделям и где дневной лимит.",
    "upkeep": "Состояние, задачи, логи, очереди.",
    "settings_menu": "Настройки, интересы, вход в аккаунт сборщика.",
    "help_menu": "Подсказки и отмена текущего ввода.",
}
MENU_GROUP_TEXT: Final = "<b>{title}</b>\n{hint}"
MENU_UNKNOWN: Final = "Эта кнопка устарела, откройте /menu заново."
MENU_ASK_SEARCH: Final = (
    "Что искать? Пришлите запрос, период можно добавить словами: «… | за неделю». /cancel — отмена."
)
MENU_ASK_QUESTION: Final = "Пришлите вопрос одним сообщением. /cancel — отмена."
MENU_ASK_CHAT: Final = "Пришлите ссылку, @username или числовой id чата. /cancel — отмена."
MENU_PICK_HOT: Final = "За какой период показать горячие темы?"
MENU_PICK_LOGS: Final = "Лог какого сервиса показать?"
MENU_PICK_TRIM: Final = (
    "Сколько процентов архива урезать во всех чатах? Дальше будет подтверждение."
)
CLEANUP_TARGET_NAMES: Final = {
    "database": "База данных",
    "logs": "Логи (архивы)",
    "backups": "Резервные копии",
    "archive": "Архив переписок",
    "exports": "Экспорты",
}
CLEANUP_TARGET_UNITS: Final = {
    "database": "сообщений",
    "logs": "архивов",
    "backups": "копий",
    "archive": "чатов",
    "exports": "файлов",
}
CLEANUP_TITLE: Final = (
    "<b>Очистка данных</b>\n"
    "Отметьте, что удалить. Это необратимо, дальше будет план и подтверждение."
)
CLEANUP_BUSY: Final = "⏳ Сейчас идёт копирование, проверка копии или другая очистка."
CLEANUP_NEXT: Final = "Далее ▶"
CLEANUP_SELECT_ALL: Final = "Выбрать всё"
CLEANUP_CANCEL: Final = "Отмена"
CLEANUP_GO_ONE: Final = "Отметьте хотя бы один пункт."
CLEANUP_PLAN_REMOVE: Final = "<b>Будет удалено</b>"
CLEANUP_PLAN_KEEP: Final = "<b>Останется</b>"
CLEANUP_PLAN_MEANS: Final = "<b>Что это значит</b>"
CLEANUP_PLAN_EXPIRES: Final = "Подтверждение действует 10 минут."
CLEANUP_CONFIRM_BUTTON: Final = "❗ Да, удалить"
CLEANUP_PHRASE_ASK: Final = (
    "Вы удаляете всё. Чтобы подтвердить, пришлите фразу «{phrase}» одним сообщением. "
    "/cancel — отмена."
)
CLEANUP_PHRASE_WRONG: Final = "Фраза не совпала. Пришлите «{phrase}» ещё раз или /cancel."
CLEANUP_PHRASE_LOST: Final = "Подтверждение потеряно, начните заново: /cleanup."
CLEANUP_WORKING: Final = "Удаляю… Это может занять несколько минут."
CLEANUP_CANCELLED: Final = "Очистка отменена, ничего не удалено."
CLEANUP_STEP_OK: Final = "✅ {name}: удалено {size}, {items} {unit}"
CLEANUP_STEP_FAILED: Final = "❌ {name}: не удалось ({reason})"
CLEANUP_RESULT_TITLES: Final = {
    "ok": "<b>Очистка выполнена</b>",
    "partial": "<b>Очистка выполнена частично</b>",
    "failed": "<b>Очистка не удалась</b>",
}
CLEANUP_REASONS: Final = {
    "io_error": "ошибка при работе с файлами",
    "database_error": "ошибка базы данных",
    "bus_error": "ошибка шины сообщений",
    "collector_unavailable": "сборщик не отвечает",
    "collector_refused": "сборщик отказался",
    "collector_busy": "сборщик занят командой",
    "timeout": "не дождались ответа",
}
CLEANUP_CONSEQUENCES: Final = {
    "database_is_rebuilt_from_archive": (
        "База будет заново собрана из архива переписок, это займёт время."
    ),
    "search_empty_until_reindexed": "Поиск ничего не найдёт, пока архив не проиндексирован снова.",
    "enrichment_is_redone": (
        "Расшифровки, описания картинок и тексты страниц по ссылкам будут сделаны заново."
    ),
    "digests_and_conversations_lost": (
        "Дайджесты, разговоры с агентом и его кэш ответов пропадут."
    ),
    "search_loses_old_messages": (
        "Старые сообщения пропадут из поиска насовсем: восстановить их будет не из чего."
    ),
    "old_messages_only_in_database": (
        "Старые сообщения останутся только в базе: переиндексация их не вернёт."
    ),
    "collection_restarts_from_telegram": (
        "Сбор начнётся заново с Telegram, настолько глубоко, насколько он позволит."
    ),
    "collector_restarts": "Сборщик ненадолго остановится и запустится снова.",
    "no_backup_left": "Не останется ни одной резервной копии.",
    "no_way_back": "Не останется копии ничего: вернуть данные будет нельзя.",
    "old_logs_lost": "Сохранённые архивы логов пропадут.",
    "container_logs_stay": ("Собственные файлы логов Docker останутся: отсюда их удалить нельзя."),
    "exports_lost": "Выгруженные файлы пропадут.",
}
BACKUP_RUNNING: Final = "Делаю резервную копию и архив логов, это может занять несколько минут…"
EXPORT_RUNNING: Final = "Записываю заметки для Obsidian…"
EXPORT_DONE: Final = (
    "<b>Заметки для Obsidian</b>\n"
    "записано: {written}, без изменений: {unchanged}, не удалось: {failed}"
)
BACKUP_TITLE: Final = "<b>Резервная копия готова</b>"
BACKUP_LOGS_FAILED: Final = "Архив логов не получился: {reason}"
HOT_PERIOD_LABELS: Final = {"day": "День", "week": "Неделя", "month": "Месяц"}
TRIM_PERCENT_LABEL: Final = "{value}%"

# --- prompts ---
PROMPTS_TITLE: Final = "<b>Готовые запросы</b>\nНажмите — агент ответит сразу."
PROMPTS_EMPTY: Final = (
    "Готовых запросов нет. Добавьте их в файл presets.toml рядом с server.toml: "
    "изменения подхватываются без перезапуска."
)
PROMPTS_GROUP_LINE: Final = "\n<b>{group}</b>"
PROMPTS_PROBLEMS_TITLE: Final = (
    "⚠️ Файл presets.toml не принят, показан последний рабочий список. Что не так:"
)
PROMPTS_PROBLEMS_NONE_GOOD: Final = (
    "⚠️ Файл presets.toml не принят, готовых запросов пока нет. Что не так:"
)
PROMPTS_MORE_PROBLEMS: Final = "…и ещё {count}."
PRESET_PROBLEMS: Final = {
    "missing": "файл не найден",
    "unreadable": "файл не читается",
    "syntax": "ошибка синтаксиса TOML{where}",
    "not_a_list": "«preset» должен быть списком таблиц [[preset]]",
    "not_a_table": "запись №{index}: это не таблица [[preset]]",
    "bad_id": "запись №{index}{shown}: id — от 1 до 24 символов a-z, 0-9 и _",
    "duplicate_id": "запись №{index}: id «{id}» уже занят",
    "bad_title": "«{id}»: title обязателен, не длиннее 60 символов",
    "no_prompt": "«{id}»: prompt обязателен",
    "long_prompt": "«{id}»: prompt длиннее 4000 символов",
    "bad_group": "«{id}»: group — непустая строка не длиннее 40 символов",
}
PRESET_RUNNING: Final = "Запускаю: «{title}»…"
PRESET_GONE: Final = "Такого готового запроса больше нет. Откройте /prompts заново."


# --- reports ---

REPORT_PICK: Final = "<b>Отчёты системы</b>\nКакой показать?"
REPORT_MORNING_BUTTON: Final = "☀️ Утренний"
REPORT_WEEKLY_BUTTON: Final = "📈 Недельный"
REPORT_MORNING_NOW_BUTTON: Final = "🔄 Собрать утренний сейчас"
REPORT_WEEKLY_NOW_BUTTON: Final = "🔄 Собрать недельный сейчас"
REPORT_BUILDING: Final = "Собираю отчёт, это может занять минуту…"
REPORT_MORNING_TITLE: Final = "<b>Утренний отчёт</b> · {when}"
REPORT_WEEKLY_TITLE: Final = "<b>Недельный отчёт</b> · {from_} — {to}"
REPORT_VERDICT_FINE: Final = "✅ <b>Всё в порядке.</b>"
REPORT_VERDICT_LOOK: Final = "👀 <b>Стоит заглянуть:</b>"
REPORT_UNKNOWN_FINDING: Final = "❔ {code}{details}"

REPORT_REASONS: Final = {
    "service_down": "Служба {subject} не отвечает.",
    "disk_low": "На диске {subject} осталось мало места: {value}% свободно.",
    "disk_critical": "Диск {subject} почти полон: {value}% свободно.",
    "backup_missing": "Резервной копии ещё нет.",
    "backup_old": "Последней резервной копии уже {value} ч.",
    "backup_failed": "Последняя резервная копия не получилась.",
    "restore_check_failed": "Учебное восстановление из копии не удалось.",
    "restore_check_old": "Учебное восстановление давно не проверяли: {value} дн.",
    "jobs_failed": "Задач с ошибкой за сутки: {value}.",
    "processes_failing": "Процессов с ошибками за сутки: {value}.",
    "queue_backlog": "Очередь {subject} копится: {value} в ожидании.",
    "model_failures": "Модель {subject} часто отвечает ошибкой: {value}.",
    "collection_stopped": "Сбор сообщений остановлен.",
    "part_offline": "Диск части хранилища {subject} не подключён: его файлы ждут.",
    "spending_warn": "Расход токенов модели {subject} подходит к дневному лимиту: {value}%.",
    "spending_limit": (
        "Дневной лимит токенов модели {subject} исчерпан ({value}%): платные вызовы остановлены."
    ),
    "models_exhausted": (
        "Бесплатные модели {subject} исчерпаны или упёрлись в лимиты: ответы хуже обычного."
    ),
}
REPORT_OBSERVATIONS: Final = {
    "too_little_history": "Данных пока мало для сравнения: нужна хотя бы неделя с половиной.",
    "process_failing": "Процесс {subject} падает: {value}% запусков.",
    "process_slower": "Процесс {subject} стал медленнее в {value} раза.",
    "process_slow": "Процесс {subject} самый медленный: {value} с на запуск.",
    "failure_new": "Новая ошибка в процессе {subject}: {value} раз.",
    "tool_unused": "Инструмент {subject} не использовался.",
    "preset_unused": "Заготовка {subject} не использовалась.",
    "command_unused": "Команда {subject} не использовалась.",
    "answers_rated_worse": (
        "Ответы оценивают хуже, чем неделей раньше: доля хороших упала на {value} п.п."
    ),
    "fallbacks_high": "Модель {subject} часто заменяют запасной: {value}% ответов.",
    "tokens_up": "Расход токенов у {subject} вырос на {value}%.",
    "disk_full_soon": "Диск {subject} заполнится примерно через {value} дн.",
    "database_growing": "База растёт: {value}% за неделю.",
    "backups_growing": "Резервные копии растут: {value}% за неделю.",
    "messages_dropped": "Сообщений за неделю стало меньше на {value}%.",
    "limit_hit_often": (
        "Лимит токенов модели {subject} исчерпан в {value} днях недели: "
        "поднимите его или сократите расход."
    ),
}
REPORT_HEAD_SERVICES: Final = "<b>Службы</b>"
REPORT_HEAD_DISKS: Final = "<b>Диски</b>"
REPORT_HEAD_BACKUP: Final = "<b>Копии</b>"
REPORT_HEAD_FAILURES: Final = "<b>Ошибки за сутки</b>"
REPORT_HEAD_QUEUES: Final = "<b>Очереди</b>"
REPORT_HEAD_COLLECTED: Final = "<b>Собрано</b>"
REPORT_HEAD_MODELS: Final = "<b>Модели за сутки</b>"
REPORT_HEAD_SPENDING: Final = "<b>Токены за сегодня</b>"
REPORT_SPENDING_LINE: Final = "{alias}: {tokens} из {limit} ({percent}%) — {status}"
REPORT_SPENDING_LINE_PLAIN: Final = "{alias}: {tokens} ток. — {status}"
REPORT_SPENDING_CHAIN: Final = "{alias}: {state}"
REPORT_HEAD_NEXT: Final = "<b>Дальше по расписанию</b>"
REPORT_BACKUP_LINE: Final = "Последняя: {when}, {size}, итог: {result}; хранится копий: {kept}."
REPORT_BACKUP_NONE: Final = "Копий ещё не было."
REPORT_RESTORE_OK: Final = "Учебное восстановление: удалось ({when})."
REPORT_RESTORE_FAILED: Final = "Учебное восстановление: не удалось ({when})."
REPORT_RESTORE_NONE: Final = "Учебное восстановление ещё не проводилось."
REPORT_FAILURES_NONE: Final = "Ошибок не было."
REPORT_FAILED_JOBS: Final = "Задач с ошибкой: {count}"
REPORT_COLLECTED: Final = "Сообщений: {messages}, чатов: {chats}."
REPORT_MODELS_UNKNOWN: Final = "Расход моделей прочитать не удалось."
REPORT_MODEL_LINE: Final = "{model}: {requests} обращ., {tokens} ток., ошибок {failures}"
REPORT_RESULT_WORDS: Final = {"ok": "успешно", "failed": "с ошибкой"}
REPORT_WEEK_LOOK: Final = "<b>На что посмотреть</b>"
REPORT_WEEK_NOTHING: Final = "Ничего примечательного."
REPORT_WEEK_SLOWEST: Final = "<b>Самые медленные процессы</b>"
REPORT_WEEK_SLOWER: Final = "<b>Стали медленнее</b>"
REPORT_WEEK_FAILURES: Final = "<b>Частые ошибки</b>"
REPORT_WEEK_NEW_FAILURES: Final = "<b>Новые ошибки</b>"
REPORT_WEEK_USED: Final = "<b>Что используется</b>"
REPORT_WEEK_TOOLS: Final = "Инструменты"
REPORT_WEEK_COMMANDS: Final = "Команды"
REPORT_WEEK_PRESETS: Final = "Заготовки"
REPORT_WEEK_NEVER: Final = "ни разу: {names}"
REPORT_WEEK_IDLE: Final = "затихли: {names}"
REPORT_WEEK_MODELS: Final = "<b>Модели за неделю</b>"
REPORT_WEEK_RATINGS: Final = "<b>Оценки ответов</b>"
REPORT_WEEK_SPENDING: Final = "<b>Токены за неделю</b>"
REPORT_WEEK_SPENDING_LINE: Final = (
    "{alias}: {tokens} ток., у лимита дней {at_limit}, близко дней {warned}, "
    "отказов {refused}, слабых ответов {degraded}, без ответа {exhausted}"
)
REPORT_RATINGS_LINE: Final = (
    "👍 {up} · 👎 {down} · хороших {percent}% (неделей раньше: {before}) · ответов {answers}"
)
REPORT_RATINGS_GROUP: Final = "{alias}{cache}: 👍 {up} · 👎 {down}"
REPORT_RATINGS_CACHE: Final = " (из кэша)"
REPORT_WEEK_GROWTH: Final = "<b>Рост</b>"
REPORT_WEEK_FORECAST: Final = "<b>Прогноз по дискам</b>"
REPORT_SPEED_LINE: Final = "{process}: {runs} запусков, обычно {p50}, медленные {p95}"
REPORT_SPEED_WAS: Final = " (раньше {was})"
REPORT_FAILURE_LINE: Final = "{process} {error}: {count} из {runs} ({percent}%)"
REPORT_WEEK_MODEL_LINE: Final = (
    "{alias}: {calls} обращ., ошибок {failed}, запасная модель {fallbacks}, токенов {tokens}"
)
REPORT_GROWTH_LINE: Final = "{subject}: {current}{change}"
REPORT_GROWTH_NAMES: Final = {
    "messages_per_week": "Сообщений за неделю",
    "database": "База",
    "archive": "Архив",
    "exports": "Выгрузки",
    "backups": "Копии",
    "logs": "Логи",
}
REPORT_FORECAST_LINE: Final = "{volume}: свободно {free}, убывает {lost} в день, {left}"
REPORT_FORECAST_LEFT: Final = "хватит примерно на {days} дн."
REPORT_FORECAST_STABLE: Final = "не убывает"
REPORT_HISTORY: Final = "Истории: {days} дн."


# --- storage in parts ---
STORAGE_TITLE: Final = "<b>Диски хранилища</b>"
STORAGE_ONLINE: Final = "✅ на месте"
STORAGE_AWAY: Final = "⚠️ не найден"
STORAGE_DETACHED: Final = "⏏ отключён"
STORAGE_SEALED: Final = "только чтение"
STORAGE_WRITES: Final = "пишется: {kinds}"
STORAGE_PART_HEAD: Final = "<b>Часть {number}</b> {state} · {folder}"
STORAGE_PART_HELD: Final = "{chats} чатов, {messages} сообщений, {size}"
STORAGE_AWAY_NOTE: Final = (
    "⚠️ Диск части {parts} не найден: файлы оттуда (голосовые, картинки, старые копии) "
    "ждут его возвращения. Поиск и ответы работают."
)
STORAGE_BUSY: Final = "⏳ Сейчас идёт переключение, копирование, проверка копии или очистка."
STORAGE_KIND_NAMES: Final = {
    "archive": "архив переписок",
    "backups": "резервные копии",
    "exports": "экспорты",
}
STORAGE_PICK_BUTTON: Final = "Писать в часть {number}"
STORAGE_CONFIRM_BUTTON: Final = "✅ Да, переключить"
STORAGE_CANCEL_BUTTON: Final = "Отмена"
STORAGE_CANCELLED: Final = "Переключение отменено, ничего не изменилось."
STORAGE_WORKING: Final = "Переключаю… Копирование последних месяцев может занять несколько минут."
STORAGE_PLAN_TITLE: Final = "<b>Писать в часть {number}:</b> {kinds}"
STORAGE_CONSEQUENCES: Final = {
    "collection_pauses_for_a_minute": "Сбор сообщений остановится примерно на минуту.",
    "recent_months_are_copied": "Последние месяцы каждого чата будут скопированы в новую часть.",
    "the_old_archive_becomes_read_only": "Старый архив останется как есть и будет только читаться.",
    "new_backups_go_to_the_new_part": "Новые резервные копии пойдут в новую часть.",
    "new_exports_go_to_the_new_part": "Новые экспорты пойдут в новую часть.",
    "nothing_already_written_is_moved": "Уже записанное не переносится и не удаляется.",
}
STORAGE_RESULT_TITLES: Final = {
    "ok": "<b>Теперь пишем в часть {number}</b>",
    "partial": "<b>Переключение выполнено частично (часть {number})</b>",
    "failed": "<b>Переключение не удалось (часть {number})</b>",
}
STORAGE_STEP_OK: Final = "✅ {name}: {chats} чатов, {files} файлов, {size}"
STORAGE_STEP_NOT_RUN: Final = "⏸ {name}: не выполнялось, пока копирование не закончилось"
STORAGE_MAY_FINISH: Final = (
    "⏳ Сборщик не ответил вовремя и, возможно, ещё копирует архив. Он сам запишет результат; "
    "проверьте /storage через несколько минут."
)
STORAGE_STEP_FAILED: Final = "❌ {name}: не удалось ({reason})"
STORAGE_REASONS: Final = {
    "part_offline": "диск части не найден",
    "foreign_part": "диск другой установки",
    "part_in_use": "в части уже есть свои сообщения",
    "already_active": "уже пишется туда",
    "registry_unreadable": "файл реестра не читается",
    "collector_unavailable": "сборщик не отвечает",
    "timeout": "не дождались ответа",
    "state_unreadable": "состояние чата не читается",
    "archive_busy": "архив занят другим процессом",
    "switch_failed": "не получилось",
    "archive_may_still_finish": "архив ещё может копироваться",
    "registry_changed": "реестр изменился во время копирования",
}

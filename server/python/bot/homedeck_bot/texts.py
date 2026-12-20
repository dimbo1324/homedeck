"""Every string the bot says to the owner (Russian). Text with <angle brackets> is Telegram
HTML; anything that comes from a person, a chat or a model is escaped by the caller."""

from typing import Final

START: Final = (
    "<b>HomeDeck Server</b>\n"
    "Я слежу за сбором из Telegram, отвечаю на вопросы по архиву и публикую дайджесты.\n\n"
    "Просто напишите вопрос, чтобы спросить агента, или откройте /help."
)

HELP: Final = (
    "<b>Команды</b>\n"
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
    "/interests — профиль интересов\n"
    "/login — вход в Telegram (код вводить с пробелами)\n"
    "/logout — выйти из аккаунта сборщика\n"
    "/trim &lt;процент&gt; [чат] — урезать архив\n"
    "/logs &lt;сервис&gt; [N] — последние строки лога\n"
    "/settings — ключевые настройки\n"
    "/cancel — отменить текущий ввод"
)

CANCELLED: Final = "Отменено."
NOTHING_TO_CANCEL: Final = "Сейчас нечего отменять."
INTERNAL_ERROR: Final = "Внутренняя ошибка бота. Подробности в логе, ничего секретного там нет."
CONFIRM_EXPIRED: Final = "Подтверждение устарело"
CONFIRM_FOREIGN: Final = "Эта кнопка не для вас"
CONFIRM_CANCELLED: Final = "Действие отменено."
CONFIRM_YES: Final = "✅ Подтвердить"
CONFIRM_NO: Final = "❌ Отмена"
CONFIRM_NOTE: Final = "Кнопка действует 60 секунд."
STALE_BUTTON: Final = "Кнопка устарела, откройте список заново."
WORKING: Final = "Секунду…"
DONE: Final = "Готово."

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
TAGS_PROMPT: Final = "Пришлите теги через запятую (пустое сообщение «-» очистит теги). /cancel — отмена."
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
DIGEST_EDIT_PROMPT: Final = "Пришлите новый текст дайджеста в Markdown одним сообщением. /cancel — отмена."
DIGEST_EDIT_TOO_LONG: Final = "Текст слишком длинный (лимит 20000 символов)."
DIGEST_EDITED: Final = "Текст обновлён."
DIGEST_FEEDBACK_THANKS: Final = "Спасибо, учту"
DIGEST_NOT_DRAFT: Final = "С этим дайджестом так уже нельзя: он {status}."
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
DIGEST_PUBLISH_FAILED: Final = (
    "❌ Не удалось опубликовать дайджест №{id} в {target}: {reason}"
)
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
USAGE_TITLE: Final = "<b>Обращения к LLM</b>"
USAGE_EMPTY: Final = "обращений не было"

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
    "Нужен пароль 2FA. Бот его не запрашивает: выполните на сервере "
    "<code>hdctl telegram login</code>."
)
LOGIN_FAILED: Final = "Вход не удался: {problem}"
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
SETTINGS_TARGET_PROMPT: Final = "Пришлите канал для публикации: @username или числовой id. /cancel — отмена."
SETTINGS_TARGET_BAD: Final = "Нужен @username канала или числовой id."
SETTINGS_SAVED: Final = "Сохранено."

# --- alerts ---
ALERT_EMOJI: Final = {"info": "ℹ️", "warning": "⚠️", "critical": "🚨"}
ALERT_REPEATED: Final = "(повторялось ещё {count} р.)"

# --- strangers ---
STRANGER_ACTION: Final = "stranger"

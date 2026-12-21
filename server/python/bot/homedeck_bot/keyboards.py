"""Callback data and inline keyboards. Callback data is at most 64 bytes, so a chat is named by
a short key and long payloads wait in Valkey behind a token."""

import hashlib
from collections.abc import Sequence

from aiogram.filters.callback_data import CallbackData
from aiogram.types import InlineKeyboardButton, InlineKeyboardMarkup
from aiogram.utils.keyboard import InlineKeyboardBuilder

from homedeck_bot import texts
from homedeck_bot.fmt import truncate
from homedeck_bot.menu_tree import CHOICES, GROUP_ITEMS, HOME, HOME_ENTRIES, parent_of
from homedeck_bot.presets import Preset
from homedeck_common.api import ChatView, DigestView, JobView, Rating, SettingsView
from homedeck_common.events import DigestStatus
from homedeck_common.settings import DigestMode

CHATS_PER_PAGE = 8
CLEANUP_ORDER = ("database", "logs", "backups", "archive", "exports")


class ChatCb(CallbackData, prefix="ch"):
    action: str
    key: str = ""
    page: int = 0


class DigestCb(CallbackData, prefix="dg"):
    action: str
    id: int
    n: int = 0


class ConfirmCb(CallbackData, prefix="cf"):
    token: str
    yes: bool


class PageCb(CallbackData, prefix="sp"):
    token: str
    page: int


class JobCb(CallbackData, prefix="jb"):
    name: str


class AskCb(CallbackData, prefix="aq"):
    token: str


class RateCb(CallbackData, prefix="rt"):
    """A thumb under an answer: `action` is `up` or `down`, `id` the stored answer."""

    action: str
    id: int


class SettingsCb(CallbackData, prefix="st"):
    action: str


class InterestCb(CallbackData, prefix="in"):
    action: str
    idx: int = 0


class MenuCb(CallbackData, prefix="mn"):
    item: str
    arg: str = ""


class CleanupCb(CallbackData, prefix="cl"):
    """`tg` flips one target of the chosen set, `set` replaces the set, `go` asks the server for
    the plan, `ok` runs it, `no` drops it. The set is a bit mask of `CLEANUP_ORDER`."""

    action: str
    mask: int = 0
    idx: int = 0
    token: str = ""


class StorageCb(CallbackData, prefix="sg"):
    """`pick` asks the server for the plan of a switch to part `number`, `ok` runs it, `no`
    drops it."""

    action: str
    number: int = 0
    token: str = ""


class PresetCb(CallbackData, prefix="pr"):
    action: str
    id: str = ""
    page: int = 0
    menu: bool = False


def chat_key(chat: ChatView) -> str:
    """The short key a callback carries: the chat id, or a hash of an unresolved reference."""
    if chat.chat_id is not None:
        return str(chat.chat_id)
    return hashlib.sha1(chat.reference.encode(), usedforsecurity=False).hexdigest()[:12]


def api_key(chat: ChatView) -> str:
    """What the control API accepts as `{key}`: a chat id, else the library name, else the
    reference."""
    if chat.chat_id is not None:
        return str(chat.chat_id)
    return chat.name or chat.reference


def chat_label(chat: ChatView) -> str:
    return chat.title or chat.name or chat.reference


def find_by_key(chats: Sequence[ChatView], key: str) -> ChatView | None:
    return next((chat for chat in chats if chat_key(chat) == key), None)


def rating_row(answer_id: int, rating: Rating | None = None) -> list[InlineKeyboardButton]:
    """The two thumbs; the one the answer is rated with carries a mark."""
    up = texts.RATE_UP + (texts.RATE_MARK if rating is Rating.UP else "")
    down = texts.RATE_DOWN + (texts.RATE_MARK if rating is Rating.DOWN else "")
    return [
        InlineKeyboardButton(
            text=up, callback_data=RateCb(action=Rating.UP.value, id=answer_id).pack()
        ),
        InlineKeyboardButton(
            text=down, callback_data=RateCb(action=Rating.DOWN.value, id=answer_id).pack()
        ),
    ]


def answer_kb(answer_id: int, refresh_token: str | None = None) -> InlineKeyboardMarkup:
    """Under every answer: the thumbs, and for a cached one the button that asks again."""
    rows = [rating_row(answer_id)]
    if refresh_token is not None:
        rows.append(
            [
                InlineKeyboardButton(
                    text=texts.ASK_REFRESH, callback_data=AskCb(token=refresh_token).pack()
                )
            ]
        )
    return InlineKeyboardMarkup(inline_keyboard=rows)


def with_rating(
    markup: InlineKeyboardMarkup | None, answer_id: int, rating: Rating | None
) -> InlineKeyboardMarkup:
    """`markup` with its thumbs row redrawn for `rating`; the other rows stay as they were."""
    rows = [list(row) for row in markup.inline_keyboard] if markup is not None else []
    thumbs = rating_row(answer_id, rating)
    for index, row in enumerate(rows):
        if any((button.callback_data or "").startswith("rt:") for button in row):
            rows[index] = thumbs
            break
    else:
        rows.insert(0, thumbs)
    return InlineKeyboardMarkup(inline_keyboard=rows)


def confirm_kb(token: str) -> InlineKeyboardMarkup:
    builder = InlineKeyboardBuilder()
    builder.button(text=texts.CONFIRM_YES, callback_data=ConfirmCb(token=token, yes=True))
    builder.button(text=texts.CONFIRM_NO, callback_data=ConfirmCb(token=token, yes=False))
    builder.adjust(2)
    return builder.as_markup()


def chats_list_kb(chats: Sequence[ChatView], page: int) -> InlineKeyboardMarkup:
    pages = max((len(chats) + CHATS_PER_PAGE - 1) // CHATS_PER_PAGE, 1)
    page = min(max(page, 0), pages - 1)
    builder = InlineKeyboardBuilder()
    for chat in chats[page * CHATS_PER_PAGE : (page + 1) * CHATS_PER_PAGE]:
        mark = "⏸ " if chat.paused else ("🔒 " if chat.local_only else "")
        builder.button(
            text=truncate(mark + chat_label(chat), 40),
            callback_data=ChatCb(action="open", key=chat_key(chat), page=page),
        )
    builder.adjust(1)
    if pages > 1:
        nav: list[InlineKeyboardButton] = []
        if page > 0:
            nav.append(
                InlineKeyboardButton(
                    text="◀", callback_data=ChatCb(action="page", page=page - 1).pack()
                )
            )
        nav.append(InlineKeyboardButton(text=f"{page + 1}/{pages}", callback_data="noop"))
        if page < pages - 1:
            nav.append(
                InlineKeyboardButton(
                    text="▶", callback_data=ChatCb(action="page", page=page + 1).pack()
                )
            )
        builder.row(*nav)
    return builder.as_markup()


def chat_card_kb(chat: ChatView, page: int) -> InlineKeyboardMarkup:
    key = chat_key(chat)
    builder = InlineKeyboardBuilder()
    pause = ("▶ Продолжить", "resume") if chat.paused else ("⏸ Пауза", "pause")
    builder.button(text=pause[0], callback_data=ChatCb(action=pause[1], key=key, page=page))
    builder.button(
        text="🔍 Перепроверить", callback_data=ChatCb(action="recheck", key=key, page=page)
    )
    builder.button(text="🏷 Теги", callback_data=ChatCb(action="tags", key=key, page=page))
    local = "🔓 Снять local_only" if chat.local_only else "🔒 Включить local_only"
    builder.button(text=local, callback_data=ChatCb(action="local", key=key, page=page))
    builder.button(text="🗑 Удалить", callback_data=ChatCb(action="delete", key=key, page=page))
    builder.button(text="◀ К списку", callback_data=ChatCb(action="page", page=page))
    builder.adjust(2, 2, 1, 1)
    return builder.as_markup()


def pager_kb(token: str, page: int, pages: int) -> InlineKeyboardMarkup | None:
    if pages <= 1:
        return None
    row: list[InlineKeyboardButton] = []
    if page > 0:
        row.append(
            InlineKeyboardButton(
                text="◀ Назад", callback_data=PageCb(token=token, page=page - 1).pack()
            )
        )
    row.append(InlineKeyboardButton(text=f"{page + 1}/{pages}", callback_data="noop"))
    if page < pages - 1:
        row.append(
            InlineKeyboardButton(
                text="Вперёд ▶", callback_data=PageCb(token=token, page=page + 1).pack()
            )
        )
    return InlineKeyboardMarkup(inline_keyboard=[row])


def digest_kb(view: DigestView) -> InlineKeyboardMarkup:
    """Buttons under a draft: the five actions, one remove button per visible item, and a
    thumbs pair per item."""
    builder = InlineKeyboardBuilder()
    identifier = view.id
    builder.button(
        text=texts.DIGEST_BTN_PUBLISH, callback_data=DigestCb(action="publish", id=identifier)
    )
    builder.button(
        text=texts.DIGEST_BTN_REWRITE, callback_data=DigestCb(action="rewrite", id=identifier)
    )
    builder.button(text=texts.DIGEST_BTN_EDIT, callback_data=DigestCb(action="edit", id=identifier))
    builder.button(
        text=texts.DIGEST_BTN_REJECT, callback_data=DigestCb(action="reject", id=identifier)
    )
    builder.adjust(2, 2)
    visible = [item for item in view.items if not item.removed]
    if visible:
        remove = InlineKeyboardBuilder()
        for item in visible:
            remove.button(
                text=texts.DIGEST_REMOVE_ITEM.format(n=item.no),
                callback_data=DigestCb(action="rm", id=identifier, n=item.no),
            )
        remove.adjust(2)
        builder.attach(remove)
        for item in visible:
            feedback = InlineKeyboardBuilder()
            feedback.button(
                text=f"№{item.no} 👍", callback_data=DigestCb(action="up", id=identifier, n=item.no)
            )
            feedback.button(
                text=f"№{item.no} 👎",
                callback_data=DigestCb(action="down", id=identifier, n=item.no),
            )
            feedback.adjust(2)
            builder.attach(feedback)
    return builder.as_markup()


def digests_list_kb(views: Sequence[DigestView], mode: DigestMode) -> InlineKeyboardMarkup:
    builder = InlineKeyboardBuilder()
    for view in views:
        status = texts.DIGEST_STATUS_NAMES.get(view.status.value, view.status.value)
        builder.button(
            text=f"№{view.id} · {status}", callback_data=DigestCb(action="open", id=view.id)
        )
    builder.adjust(1)
    toggle = "Переключить на manual" if mode is DigestMode.AUTO else "Переключить на auto"
    builder.row(InlineKeyboardButton(text=toggle, callback_data=SettingsCb(action="mode").pack()))
    return builder.as_markup()


def jobs_kb(jobs: Sequence[JobView]) -> InlineKeyboardMarkup:
    builder = InlineKeyboardBuilder()
    for job in jobs:
        builder.button(text=f"▶ {truncate(job.name, 30)}", callback_data=JobCb(name=job.name))
    builder.adjust(1)
    return builder.as_markup()


def settings_kb(view: SettingsView) -> InlineKeyboardMarkup:
    builder = InlineKeyboardBuilder()
    toggle = "Режим → manual" if view.digest_mode is DigestMode.AUTO else "Режим → auto"
    builder.button(text=toggle, callback_data=SettingsCb(action="mode"))
    builder.button(text="Авто −1 ч", callback_data=SettingsCb(action="hours_down"))
    builder.button(text="Авто +1 ч", callback_data=SettingsCb(action="hours_up"))
    builder.button(text="Порог −0.05", callback_data=SettingsCb(action="thr_down"))
    builder.button(text="Порог +0.05", callback_data=SettingsCb(action="thr_up"))
    builder.button(text="Канал публикации", callback_data=SettingsCb(action="target"))
    builder.adjust(1, 2, 2, 1)
    return builder.as_markup()


def is_draft(view: DigestView) -> bool:
    return view.status is DigestStatus.DRAFT


def open_menu_kb() -> InlineKeyboardMarkup:
    builder = InlineKeyboardBuilder()
    builder.button(text=texts.MENU_OPEN_BUTTON, callback_data=MenuCb(item=HOME))
    return builder.as_markup()


def _menu_label(item: str) -> str:
    return texts.MENU_GROUP_TITLES.get(item) or texts.MENU_ITEM_LABELS.get(item, item)


def home_kb() -> InlineKeyboardMarkup:
    builder = InlineKeyboardBuilder()
    for entry in HOME_ENTRIES:
        builder.button(text=_menu_label(entry), callback_data=MenuCb(item=entry))
    builder.adjust(2)
    return builder.as_markup()


def group_kb(group: str) -> InlineKeyboardMarkup:
    builder = InlineKeyboardBuilder()
    for item in GROUP_ITEMS[group]:
        builder.button(text=_menu_label(item), callback_data=MenuCb(item=item))
    builder.adjust(1)
    builder.row(InlineKeyboardButton(text=texts.MENU_BACK, callback_data=MenuCb(item=HOME).pack()))
    return builder.as_markup()


def choice_label(item: str, value: str) -> str:
    if item == "hot":
        return texts.HOT_PERIOD_LABELS.get(value, value)
    if item == "trim":
        return texts.TRIM_PERCENT_LABEL.format(value=value)
    return value


def choices_kb(item: str) -> InlineKeyboardMarkup:
    choices = CHOICES[item]
    builder = InlineKeyboardBuilder()
    for value in choices.options:
        builder.button(text=choice_label(item, value), callback_data=MenuCb(item=item, arg=value))
    builder.adjust(choices.per_row)
    builder.row(
        InlineKeyboardButton(
            text=texts.MENU_BACK, callback_data=MenuCb(item=parent_of(item)).pack()
        )
    )
    return builder.as_markup()


def presets_kb(
    presets: Sequence[Preset], page: int, per_page: int, in_menu: bool
) -> InlineKeyboardMarkup:
    pages = max((len(presets) + per_page - 1) // per_page, 1)
    page = min(max(page, 0), pages - 1)
    builder = InlineKeyboardBuilder()
    for preset in presets[page * per_page : (page + 1) * per_page]:
        builder.button(
            text=truncate(preset.title, 60),
            callback_data=PresetCb(action="run", id=preset.id, page=page, menu=in_menu),
        )
    builder.adjust(1)
    if pages > 1:
        nav: list[InlineKeyboardButton] = []
        if page > 0:
            nav.append(
                InlineKeyboardButton(
                    text="◀",
                    callback_data=PresetCb(action="page", page=page - 1, menu=in_menu).pack(),
                )
            )
        nav.append(InlineKeyboardButton(text=f"{page + 1}/{pages}", callback_data="noop"))
        if page < pages - 1:
            nav.append(
                InlineKeyboardButton(
                    text="▶",
                    callback_data=PresetCb(action="page", page=page + 1, menu=in_menu).pack(),
                )
            )
        builder.row(*nav)
    if in_menu:
        builder.row(
            InlineKeyboardButton(
                text=texts.MENU_HOME_BUTTON, callback_data=MenuCb(item=HOME).pack()
            )
        )
    return builder.as_markup()


def cleanup_select_kb(mask: int) -> InlineKeyboardMarkup:
    builder = InlineKeyboardBuilder()
    for index, target in enumerate(CLEANUP_ORDER):
        mark = "☑" if mask & (1 << index) else "☐"
        builder.button(
            text=f"{mark} {texts.CLEANUP_TARGET_NAMES[target]}",
            callback_data=CleanupCb(action="tg", mask=mask, idx=index),
        )
    builder.adjust(1)
    everything = (1 << len(CLEANUP_ORDER)) - 1
    builder.row(
        InlineKeyboardButton(
            text=texts.CLEANUP_SELECT_ALL,
            callback_data=CleanupCb(action="set", mask=everything).pack(),
        ),
        InlineKeyboardButton(
            text=texts.CLEANUP_NEXT, callback_data=CleanupCb(action="go", mask=mask).pack()
        ),
    )
    builder.row(
        InlineKeyboardButton(text=texts.CLEANUP_CANCEL, callback_data=CleanupCb(action="no").pack())
    )
    return builder.as_markup()


def storage_pick_kb(parts: Sequence[int]) -> InlineKeyboardMarkup:
    builder = InlineKeyboardBuilder()
    for number in parts:
        builder.button(
            text=texts.STORAGE_PICK_BUTTON.format(number=number),
            callback_data=StorageCb(action="pick", number=number),
        )
    builder.adjust(1)
    return builder.as_markup()


def storage_plan_kb(token: str) -> InlineKeyboardMarkup:
    builder = InlineKeyboardBuilder()
    builder.button(
        text=texts.STORAGE_CONFIRM_BUTTON, callback_data=StorageCb(action="ok", token=token)
    )
    builder.button(text=texts.STORAGE_CANCEL_BUTTON, callback_data=StorageCb(action="no"))
    builder.adjust(1)
    return builder.as_markup()


def cleanup_plan_kb(token: str) -> InlineKeyboardMarkup:
    builder = InlineKeyboardBuilder()
    builder.button(
        text=texts.CLEANUP_CONFIRM_BUTTON, callback_data=CleanupCb(action="ok", token=token)
    )
    builder.button(text=texts.CLEANUP_CANCEL, callback_data=CleanupCb(action="no"))
    builder.adjust(1)
    return builder.as_markup()


class ReportCb(CallbackData, prefix="rp"):
    action: str


def report_kb() -> InlineKeyboardMarkup:
    builder = InlineKeyboardBuilder()
    builder.button(text=texts.REPORT_MORNING_BUTTON, callback_data=ReportCb(action="m"))
    builder.button(text=texts.REPORT_WEEKLY_BUTTON, callback_data=ReportCb(action="w"))
    builder.button(text=texts.REPORT_MORNING_NOW_BUTTON, callback_data=ReportCb(action="mf"))
    builder.button(text=texts.REPORT_WEEKLY_NOW_BUTTON, callback_data=ReportCb(action="wf"))
    builder.adjust(2, 1, 1)
    return builder.as_markup()

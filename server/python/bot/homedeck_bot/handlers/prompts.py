"""`/prompts`: the owner's ready questions as buttons. A press is a new `/ask`: the prompt goes
to the agent at once through the same code, and only the preset's id is ever logged."""

from typing import Final

from aiogram import Router
from aiogram.filters import Command
from aiogram.types import CallbackQuery, Message

from homedeck_bot import texts
from homedeck_bot.context import BotContext
from homedeck_bot.fmt import esc
from homedeck_bot.handlers.ask import answer_question
from homedeck_bot.keyboards import PresetCb, presets_kb
from homedeck_bot.presets import PresetList, PresetProblem
from homedeck_bot.replies import callback_message, edit_html, reply, toast

router = Router(name="prompts")
PER_PAGE: Final = 8
MAX_PROBLEMS_SHOWN: Final = 5


def describe_problem(problem: PresetProblem) -> str:
    template = texts.PRESET_PROBLEMS.get(problem.code, problem.code)
    where = f", строка {problem.line}" if problem.line else ""
    shown = f" «{esc(problem.preset_id)}»" if problem.preset_id else ""
    return template.format(
        where=where,
        index=problem.index or 0,
        shown=shown,
        id=esc(problem.preset_id or f"№{problem.index or 0}"),
    )


def render_list(current: PresetList) -> str:
    lines = [texts.PROMPTS_TITLE]
    if current.problems:
        head = texts.PROMPTS_PROBLEMS_TITLE if current.presets else texts.PROMPTS_PROBLEMS_NONE_GOOD
        shown = [f"• {describe_problem(item)}" for item in current.problems[:MAX_PROBLEMS_SHOWN]]
        extra = len(current.problems) - MAX_PROBLEMS_SHOWN
        if extra > 0:
            shown.append(texts.PROMPTS_MORE_PROBLEMS.format(count=extra))
        lines = [head, *shown, "", *lines]
    if not current.presets:
        lines.append(texts.PROMPTS_EMPTY)
        return "\n".join(lines)
    group: str | None = None
    for preset in current.presets:
        if preset.group and preset.group != group:
            lines.append(texts.PROMPTS_GROUP_LINE.format(group=esc(preset.group)))
        group = preset.group
        lines.append(f"• {esc(preset.title)}")
    return "\n".join(lines)


async def show_prompts(
    message: Message, ctx: BotContext, page: int = 0, in_menu: bool = False, edit: bool = False
) -> None:
    current = ctx.presets.current()
    text = render_list(current)
    keyboard = presets_kb(current.presets, page, PER_PAGE, in_menu)
    if edit:
        await edit_html(message, text, keyboard)
    else:
        await reply(message, text, keyboard)


@router.message(Command("prompts"))
async def prompts_command(message: Message, ctx: BotContext) -> None:
    await show_prompts(message, ctx)


@router.callback_query(PresetCb.filter())
async def on_preset_button(query: CallbackQuery, callback_data: PresetCb, ctx: BotContext) -> None:
    message = callback_message(query)
    if message is None:
        await toast(query, texts.STALE_BUTTON, alert=True)
        return
    if callback_data.action == "page":
        await toast(query)
        await show_prompts(message, ctx, callback_data.page, callback_data.menu, edit=True)
        return
    preset = ctx.presets.current().get(callback_data.id) if callback_data.action == "run" else None
    if preset is None:
        await toast(query, texts.PRESET_GONE, alert=True)
        return
    await toast(query, texts.WORKING)
    await reply(message, texts.PRESET_RUNNING.format(title=esc(preset.title)))
    await answer_question(
        ctx, message.chat.id, query.from_user.id, preset.prompt, new_conversation=True, fresh=False
    )

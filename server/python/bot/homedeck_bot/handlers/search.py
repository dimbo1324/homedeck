"""`/search`: results come back once (up to 50, the tool's ceiling), wait in Valkey for an
hour and are shown ten to a page."""

from typing import Any, Final, cast

from aiogram import Router
from aiogram.filters import Command, CommandObject
from aiogram.types import CallbackQuery, Message

from homedeck_bot import texts, views
from homedeck_bot.context import BotContext
from homedeck_bot.keyboards import PageCb, pager_kb
from homedeck_bot.parsing import split_search
from homedeck_bot.replies import callback_message, edit_html, reply, toast
from homedeck_common.api import SearchHit, SearchPage
from homedeck_common.logging import note, skipped

router = Router(name="search")
PAGE_SIZE: Final = 10
FETCH_LIMIT: Final = 50


def _render(hits: list[SearchHit], page: int, ctx: BotContext) -> tuple[str, int]:
    pages = max((len(hits) + PAGE_SIZE - 1) // PAGE_SIZE, 1)
    page = min(max(page, 0), pages - 1)
    chunk = hits[page * PAGE_SIZE : (page + 1) * PAGE_SIZE]
    return views.search_page(chunk, page * PAGE_SIZE + 1, ctx.tz, len(hits)), pages


async def run_search(message: Message, ctx: BotContext, user_id: int, text: str) -> None:
    if not text.strip():
        await reply(message, texts.SEARCH_USAGE)
        return
    query, period = split_search(text)
    args: dict[str, Any] = {"query": query, "limit": FETCH_LIMIT, "hide_duplicates": True}
    if period:
        args["period"] = period
    page: SearchPage = await ctx.agent_for(user_id).search_messages(args)
    note("hits", len(page.hits))
    if not page.hits:
        skipped()
        await reply(message, texts.SEARCH_EMPTY)
        return
    token = await ctx.search_pages.put(
        [hit.model_dump(mode="json", by_alias=True) for hit in page.hits]
    )
    text, pages = _render(page.hits, 0, ctx)
    await reply(message, text, pager_kb(token, 0, pages))


@router.message(Command("search"))
async def search_command(message: Message, command: CommandObject, ctx: BotContext) -> None:
    user_id = message.from_user.id if message.from_user else 0
    await run_search(message, ctx, user_id, command.args or "")


@router.callback_query(PageCb.filter())
async def search_page(query: CallbackQuery, callback_data: PageCb, ctx: BotContext) -> None:
    message = callback_message(query)
    stored = await ctx.search_pages.get(callback_data.token)
    if message is None or not isinstance(stored, list):
        await toast(query, texts.SEARCH_EXPIRED, alert=True)
        return
    hits = [SearchHit.model_validate(item) for item in cast("list[Any]", stored)]
    text, pages = _render(hits, callback_data.page, ctx)
    page = min(max(callback_data.page, 0), pages - 1)
    await edit_html(message, text, pager_kb(callback_data.token, page, pages))
    await toast(query)

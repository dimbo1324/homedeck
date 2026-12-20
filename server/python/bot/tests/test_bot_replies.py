import pytest
from aiogram.enums import ParseMode
from aiogram.exceptions import TelegramBadRequest, TelegramForbiddenError
from aiogram.methods import EditMessageText, SendMessage
from aiogram.types import InlineKeyboardMarkup, LinkPreviewOptions
from bot_helpers import FakeBot, make_callback, make_message

from homedeck_bot import replies


def bad_request(text: str) -> TelegramBadRequest:
    return TelegramBadRequest(method=SendMessage(chat_id=1, text="x"), message=text)


async def test_html_is_sent_with_previews_off_by_default(bot: FakeBot) -> None:
    sent = await replies.send_html(bot, 5, "<b>hi</b>")
    call = bot.sent[0]
    assert (call.chat_id, call.text, call.parse_mode) == (5, "<b>hi</b>", ParseMode.HTML)
    assert isinstance(call.link_preview_options, LinkPreviewOptions)
    assert call.link_preview_options.is_disabled is True
    assert len(sent) == 1


async def test_a_preview_can_be_asked_for(bot: FakeBot) -> None:
    await replies.send_html(bot, 5, "x", preview=True)
    assert bot.sent[0].link_preview_options is None


async def test_a_long_text_is_split_and_the_keyboard_goes_under_the_last_part(bot: FakeBot) -> None:
    markup = InlineKeyboardMarkup(inline_keyboard=[])
    text = "\n".join("line " + "x" * 90 for _ in range(150))
    await replies.send_html(bot, 5, text, markup)
    assert len(bot.sent) > 2
    assert all(len(call.text) <= 4096 for call in bot.sent)
    assert [call.reply_markup for call in bot.sent[:-1]] == [None] * (len(bot.sent) - 1)
    assert bot.sent[-1].reply_markup == markup


async def test_empty_text_still_sends_something(bot: FakeBot) -> None:
    await replies.send_html(bot, 5, "")
    assert bot.texts == ["…"]


async def test_html_telegram_cannot_parse_is_resent_as_plain_text(bot: FakeBot) -> None:
    bot.fail(SendMessage, bad_request("Bad Request: can't parse entities: Unsupported start tag"))
    await replies.send_html(bot, 5, "<b>a &amp; b</b>")
    assert len(bot.sent) == 2
    assert bot.sent[1].text == "a & b"
    assert bot.sent[1].parse_mode is None


async def test_other_bad_requests_are_not_swallowed(bot: FakeBot) -> None:
    bot.fail(SendMessage, bad_request("Bad Request: chat not found"))
    with pytest.raises(TelegramBadRequest):
        await replies.send_html(bot, 5, "x")


async def test_forbidden_propagates(bot: FakeBot) -> None:
    bot.fail(
        SendMessage,
        TelegramForbiddenError(method=SendMessage(chat_id=1, text="x"), message="blocked"),
    )
    with pytest.raises(TelegramForbiddenError):
        await replies.send_html(bot, 5, "x")


async def test_reply_answers_in_the_messages_chat(bot: FakeBot) -> None:
    await replies.reply(make_message(bot, "/x", user_id=7), "ok")
    assert bot.sent[0].chat_id == 7


async def test_edit_replaces_the_text_and_keeps_the_keyboard(bot: FakeBot) -> None:
    markup = InlineKeyboardMarkup(inline_keyboard=[])
    await replies.edit_html(make_message(bot), "<b>new</b>", markup)
    edit = bot.edits[0]
    assert edit.text == "<b>new</b>"
    assert edit.parse_mode == ParseMode.HTML
    assert edit.reply_markup == markup


async def test_not_modified_is_not_an_error(bot: FakeBot) -> None:
    bot.fail(EditMessageText, bad_request("Bad Request: message is not modified"))
    await replies.edit_html(make_message(bot), "same")
    assert len(bot.edits) == 1
    assert bot.sent == []


async def test_edit_falls_back_to_plain_text_on_a_parse_error(bot: FakeBot) -> None:
    bot.fail(EditMessageText, bad_request("can't parse entities"))
    await replies.edit_html(make_message(bot), "<b>x</b>")
    assert [e.text for e in bot.edits] == ["<b>x</b>", "x"]
    assert bot.edits[1].parse_mode is None


async def test_edit_of_a_long_text_sends_the_rest_below_with_the_keyboard(bot: FakeBot) -> None:
    markup = InlineKeyboardMarkup(inline_keyboard=[])
    text = "\n".join("line " + "y" * 90 for _ in range(150))
    await replies.edit_html(make_message(bot), text, markup)
    assert bot.edits[0].reply_markup is None
    assert bot.sent
    assert bot.sent[-1].reply_markup == markup


async def test_other_edit_errors_propagate(bot: FakeBot) -> None:
    bot.fail(EditMessageText, bad_request("Bad Request: message to edit not found"))
    with pytest.raises(TelegramBadRequest):
        await replies.edit_html(make_message(bot), "x")


async def test_toast_cuts_the_text_to_telegrams_limit(bot: FakeBot) -> None:
    await replies.toast(make_callback(bot, "x"), "z" * 500, alert=True)
    assert len(bot.answers[0].text or "") == 190
    assert bot.answers[0].show_alert is True


async def test_callback_message(bot: FakeBot) -> None:
    query = make_callback(bot, "x")
    assert replies.callback_message(query) is query.message
    assert replies.callback_message(query.model_copy(update={"message": None})) is None

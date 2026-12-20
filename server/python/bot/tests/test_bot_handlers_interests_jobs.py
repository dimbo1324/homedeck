from typing import Any

from aiogram.types import InlineKeyboardMarkup
from bot_helpers import FakeBot, make_callback, make_message

from homedeck_bot import texts
from homedeck_bot.handlers import interests, jobs
from homedeck_bot.keyboards import InterestCb, JobCb
from homedeck_bot.states import InterestFlow
from homedeck_common.api import AddInterestExample, InterestsView, JobView

VIEW = InterestsView.model_validate(
    {
        "threshold": 0.45,
        "topics": [
            {
                "name": "banks",
                "description": "Bank accounts and fees",
                "positive": ["a"],
                "negative": [],
            },
            {"name": "visas", "description": "Residence permits"},
        ],
    }
)


def keyboard_data(markup: object) -> list[str | None]:
    assert isinstance(markup, InlineKeyboardMarkup)
    return [button.callback_data for row in markup.inline_keyboard for button in row]


class TestInterestsCommand:
    async def test_the_profile_is_shown_with_an_add_button(
        self, bot: FakeBot, ctx: Any, control: Any
    ) -> None:
        control.interests.return_value = VIEW
        await interests.interests_command(make_message(bot), ctx)
        assert "banks" in bot.texts[0]
        assert keyboard_data(bot.sent[0].reply_markup) == [InterestCb(action="add").pack()]

    async def test_an_empty_profile_has_no_button(
        self, bot: FakeBot, ctx: Any, control: Any
    ) -> None:
        control.interests.return_value = InterestsView(threshold=0.4)
        await interests.interests_command(make_message(bot), ctx)
        assert bot.texts == [texts.INTERESTS_EMPTY]
        assert bot.sent[0].reply_markup is None


class TestAddingAnExample:
    async def press(self, bot: FakeBot, ctx: Any, state: Any, action: str, idx: int = 0) -> None:
        query = make_callback(bot, "in")
        await interests.on_interest_button(query, InterestCb(action=action, idx=idx), ctx, state)

    async def test_add_lists_the_topics_and_remembers_their_names(
        self, bot: FakeBot, ctx: Any, control: Any, state: Any
    ) -> None:
        control.interests.return_value = VIEW
        await self.press(bot, ctx, state, "add")
        assert await state.get_state() == InterestFlow.topic.state
        assert (await state.get_data())["topics"] == ["banks", "visas"]
        assert keyboard_data(bot.sent[0].reply_markup) == [
            InterestCb(action="topic", idx=0).pack(),
            InterestCb(action="topic", idx=1).pack(),
        ]

    async def test_picking_a_topic_asks_for_the_text(
        self, bot: FakeBot, ctx: Any, state: Any
    ) -> None:
        await state.update_data(topics=["banks", "visas"])
        await self.press(bot, ctx, state, "topic", idx=1)
        assert await state.get_state() == InterestFlow.text.state
        assert (await state.get_data())["topic"] == "visas"
        assert bot.texts == [texts.INTEREST_TEXT_PROMPT]

    async def test_a_topic_index_out_of_range_is_stale(
        self, bot: FakeBot, ctx: Any, state: Any
    ) -> None:
        await state.update_data(topics=["banks"])
        await self.press(bot, ctx, state, "topic", idx=5)
        assert bot.answers[0].text == texts.STALE_BUTTON
        assert bot.sent == []

    async def test_the_text_is_trimmed_clipped_and_followed_by_the_polarity_question(
        self, bot: FakeBot, state: Any
    ) -> None:
        await state.set_state(InterestFlow.text)
        await interests.on_example_text(make_message(bot, "  " + "t" * 2000 + "  "), state)
        assert await state.get_state() == InterestFlow.polarity.state
        assert len((await state.get_data())["text"]) == interests.MAX_EXAMPLE_CHARS
        assert keyboard_data(bot.sent[0].reply_markup) == [
            InterestCb(action="pol", idx=1).pack(),
            InterestCb(action="pol", idx=0).pack(),
        ]

    async def test_the_polarity_button_saves_the_owners_example(
        self, bot: FakeBot, ctx: Any, control: Any, state: Any
    ) -> None:
        await state.update_data(topic="banks", text="free account opening")
        await self.press(bot, ctx, state, "pol", idx=0)
        control.add_interest_example.assert_awaited_once_with(
            AddInterestExample(topic="banks", text="free account opening", polarity="negative")
        )
        assert await state.get_state() is None
        assert bot.texts == [texts.INTEREST_SAVED]

    async def test_the_positive_button(
        self, bot: FakeBot, ctx: Any, control: Any, state: Any
    ) -> None:
        await state.update_data(topic="banks", text="x")
        await self.press(bot, ctx, state, "pol", idx=1)
        assert control.add_interest_example.call_args.args[0].polarity == "positive"

    async def test_nothing_is_saved_when_the_dialogue_lost_its_data(
        self, bot: FakeBot, ctx: Any, control: Any, state: Any
    ) -> None:
        await self.press(bot, ctx, state, "pol", idx=1)
        control.add_interest_example.assert_not_called()
        assert bot.answers[0].text == texts.STALE_BUTTON

    async def test_an_unknown_action_is_stale(self, bot: FakeBot, ctx: Any, state: Any) -> None:
        await self.press(bot, ctx, state, "bogus")
        assert bot.answers[0].text == texts.STALE_BUTTON


JOB = JobView.model_validate(
    {
        "name": "digest weekly",
        "cron": "0 9 * * 1",
        "timezone": "UTC",
        "enabled": True,
        "misfire": "skip",
        "last_run_at": None,
        "next_run_at": "2026-12-21T09:00:00Z",
        "last_result": "ok",
    }
)


class TestJobs:
    async def test_the_schedule_has_a_run_button_per_job(
        self, bot: FakeBot, ctx: Any, control: Any
    ) -> None:
        control.jobs.return_value = [JOB]
        await jobs.jobs_command(make_message(bot), ctx)
        assert "digest weekly" in bot.texts[0]
        assert keyboard_data(bot.sent[0].reply_markup) == [JobCb(name="digest weekly").pack()]

    async def test_an_empty_schedule_has_no_keyboard(
        self, bot: FakeBot, ctx: Any, control: Any
    ) -> None:
        control.jobs.return_value = []
        await jobs.jobs_command(make_message(bot), ctx)
        assert bot.texts == [texts.JOBS_EMPTY]
        assert bot.sent[0].reply_markup is None

    async def test_run_now_starts_the_job_and_says_so(
        self, bot: FakeBot, ctx: Any, control: Any
    ) -> None:
        await jobs.run_job(make_callback(bot, "jb"), JobCb(name="digest weekly"), ctx)
        control.for_actor.assert_called_with("tg:1")
        control.run_job.assert_awaited_once_with("digest weekly")
        assert bot.answers[0].text == texts.JOB_STARTED.format(name="digest weekly")
        assert bot.texts == [texts.JOB_STARTED.format(name="digest weekly")]

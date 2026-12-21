from aiogram.fsm.state import State, StatesGroup


class LoginFlow(StatesGroup):
    phone = State()
    code = State()


class TagsFlow(StatesGroup):
    tags = State()


class DigestEditFlow(StatesGroup):
    text = State()


class DigestRewriteFlow(StatesGroup):
    instructions = State()


class InterestFlow(StatesGroup):
    topic = State()
    text = State()
    polarity = State()


class SettingsFlow(StatesGroup):
    target = State()


class MenuFlow(StatesGroup):
    search = State()
    ask = State()
    add = State()


class CleanupFlow(StatesGroup):
    phrase = State()

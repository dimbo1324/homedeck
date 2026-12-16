// Help topics of the Telegram module: one per slide and one for each thing that needs an
// explanation.
export const helpTelegramEn = {
  "help.slide.telegram.overview.short": "Which archive is read, and what is in it.",
  "help.slide.telegram.overview.body":
    "Shows the folder the archive is read from, the chats in it with their number of records and the dates of their oldest and newest messages, how far the search index has come, and what the collector is doing. With no archive you can open the demo or choose a folder. Telegram is contacted only when collection is on.",

  "help.slide.telegram.search.short": "Find messages in the archive.",
  "help.slide.telegram.search.body":
    'Type words, a "phrase", or -word to leave a word out. Narrow the search by chat, period, links, media, replies or deleted messages. A result opens with the messages around it, and a link opens it in Telegram. Search works on this computer only.',

  "help.slide.telegram.data.short": "Chats, the check, the JSON export and the index.",
  "help.slide.telegram.data.body":
    "A table of the chats with their size and dates, a read-only check of the archive, an export of one chat as a JSON file, and a button to rebuild the search index. Nothing here changes a message.",

  "help.slide.telegram.library.short": "The chats the collector reads.",
  "help.slide.telegram.library.body":
    "Every group or channel the collector reads appears here with a switch. A switched-off chat is not read again and keeps what is already on disk; a removed one leaves the list only. Adding needs a link, an @name, a numeric id or the exact title, and an invitation link is shown cut short.",

  "help.telegram.collector.short": "What collection is doing right now.",
  "help.telegram.collector.body":
    "Shows whether the collector runs, the chats it reads with their older-history progress, the free space on the archive's disk, and any wait Telegram asked for. Collection starts only when Start collection is pressed, and only then survives a restart of the application.",

  "help.telegram.login.short": "Signing in with your own application keys.",
  "help.telegram.login.body":
    "homedeck asks for the phone number, the code Telegram sends and, when the account has one, the two-step password. The code and the password are used once and never stored. Telegram is only read: nothing is sent, edited, deleted or joined.",

  "help.telegram.apikeys.short": "Your own api_id and api_hash from my.telegram.org.",
  "help.telegram.apikeys.body":
    "homedeck embeds no keys of its own. api_id is an ordinary number in the settings; api_hash goes into the operating system's credential store and is never shown again. Create an application at my.telegram.org to get both.",

  "help.slide.telegram.settings.short": "Where the archive is.",
  "help.slide.telegram.settings.body":
    "Choose the folder that holds the archive, go back to the default place, or use the demo archive. homedeck only reads the folder.",

  "help.telegram.demo.short": "Three chats of invented messages.",
  "help.telegram.demo.body":
    'The demo archive is made on this computer from invented text in English, Spanish and Russian, with replies, edits, a deletion, links and media marks. No real person, number or message is in it. Its dates are counted back from now, so "yesterday" and "last week" find something. Its messages are not in Telegram, so they have no links.',

  "help.telegram.query.short": "Words, phrases, exclusions and filters.",
  "help.telegram.query.body":
    'A space means "and". "a phrase" in quotes must appear as written. -word leaves messages with that word out. OR or | means either. chat:name, period:7d, has:link, has:media, is:reply, is:edited and is:deleted narrow the search; the filters under the box do the same. Letter case and accents do not matter.',

  "help.telegram.period.short": "The dates are worked out by the program, in your time zone.",
  "help.telegram.period.body":
    '"Last 7 days" is the seven days up to now. "Last week" is the calendar week before this one, Monday to Sunday. Other periods can be typed in words or as dates, such as 2026-11 or 2026-11-01..2026-11-10. The exact bounds are shown with the results.',

  "help.telegram.index.short": "A copy of the archive made for fast search.",
  "help.telegram.index.body":
    "The search index is built in the background the first time an archive is opened and kept up to date afterwards. While it is being built, search works on what is ready and says that the results are incomplete. The index can be deleted at any time; the archive stays the truth.",

  "help.telegram.names.short": "Sender names stay out of the file unless you switch this on.",
  "help.telegram.names.body":
    "An export without names is safer to share: senders' names and usernames are blank, and the raw data of Telegram is left out. With names, each line is copied as it is in the archive.",

  "help.telegram.check.short": "Compares the archive's files with each other.",
  "help.telegram.check.body":
    "The check compares the parts, the state file and the media of every chat. It reports a missing or extra part, a count that does not add up, or a damaged file. It only reads, so it is safe to run at any time, even beside another program that writes to the archive.",

  "help.telegram.floor.short": "Older messages can be missing on purpose.",
  "help.telegram.floor.body":
    "When the oldest messages of a chat were cut, the archive remembers why: trimmed by hand, stopped because the disk was full, or files deleted by hand. Messages older than that point are not collected again until you dig deeper on the Data slide.",

  "help.telegram.dialogs.short": "Add a chat from the account's own list.",
  "help.telegram.dialogs.body":
    "With collection running, homedeck can list the account's groups and channels. Adding one puts its @name, or its numeric id when it has none, into the library under its title. Nothing is joined: a chat the account is not in cannot be collected.",
  "help.telegram.upkeep.short": "Trim, recheck, dig deeper, repair.",
  "help.telegram.upkeep.body":
    "A trim deletes the oldest share of the stored history and is always shown first. A recheck compares the recent days with Telegram. Digging deeper lowers the floor so older history, a trimmed part included, is fetched again. A repair rebuilds the state files from the parts. While collection runs, each goes through the collector; otherwise homedeck locks the archive for its duration.",
  "help.telegram.media.short": "Which media files the collector saves.",
  "help.telegram.media.body":
    "Media is off by default. When it is on, only the chosen kinds are downloaded, one file at a time, never above the size limit and never when the size is unknown. A file is hidden until it is complete and gets a neutral extension, so nothing downloaded is opened by accident.",
  "help.telegram.import.short": "Taking over the settings of the Python ChatImport.",
  "help.telegram.import.body":
    "homedeck reads ChatImport's config.toml, its chats.toml and the folder of its archive, shows what it would take over and what it leaves out, and writes only after you confirm. The archive itself is used where it is, in the same format. ChatImport's session file is never read: sign in here, then end the old session in Telegram and delete its file.",
} as const;

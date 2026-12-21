# Changelog

What changed in HomeDeck Server, release by release, newest first. A program reads this file
(`python/bot/tests/test_bot_whats_new.py` checks its shape), so keep the form:

- a release heading is exactly `## [X.Y.Z] - YYYY-MM-DD`;
- under it, one bullet per change, each line starting with `- `;
- the version is the one in `Cargo.toml` (`[workspace.package] version`), which every Rust
  crate inherits; the Python packages (`__version__` in each `__init__.py`, `version` in each
  `pyproject.toml`) must equal it, and the tests fail when they do not.

The bot's short Russian text for each release is data in
`python/bot/homedeck_bot/release_notes.py`; after an update the bot says it once. To release:
change the version in all of those places, add the section here, add its Russian text there,
and update the lock files with `cargo update -w` and `uv lock`.

## [0.1.0] - 2026-12-21

- The collector, indexer, transcriber, analytics, agent and control API over the Telegram
  archive; the bot, the enricher, vision and the linker.
- Backups in zip volumes of at most 4 GB, a monthly restore drill, storage watch and cleanup
  from the bot.
- The morning and weekly reports, answer ratings, the spending guard, prompt presets.
- Memory limits for every container and a light machine profile.
- One `[retention]` section of `server.toml` and a daily retention job.
- The server's version in `/status`, `hdctl status` and the logs, and this file.

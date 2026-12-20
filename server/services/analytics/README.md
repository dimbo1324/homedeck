# analytics

HomeDeck Server's analytics service (spec §6.8).

- **MSG consumer** `analytics-msg`: exact duplicates (`text_hash`), near duplicates (SimHash, four 16-bit bands,
  Hamming <= 3, +-30 days), discussions (`threads`, `thread_members`, `messages.thread_id`) and streaming
  counters. Analytics owns `messages.simhash` and the `simhash_bands` rows.
- **Sketches** (`src/sketch`): Count-Min (eps 0.001, delta 0.01), Space-Saving top-K (K=1000), HyperLogLog (p=12).
  Deltas are flushed every 60 s and on shutdown into `sketches`, `term_daily` (top-K only) and `chat_daily`.
- **JOBS consumer** `analytics-jobs`: `job.rollups` (week/month `term_rollups`, missing `chat_daily` lines) and
  `job.hot` (hot items for the last day/7/30 days into `hot_items`, plus the weight fit from digest feedback).
- `hot_items.features` layout: `{"features": Features, "chat_ids": [..], "members": [[chat, msg]..], "label", "terms"}`.
  Digest items must store a `features` object (and `no`) so the fit can read them.

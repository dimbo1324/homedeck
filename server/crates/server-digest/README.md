# server-digest

Builds and rewrites digests (spec §6.11 steps 2-7, 9-11). The agent service calls `build` and `rewrite`.

1. Scope: the job's chats plus chats with its tags; empty means every enabled chat.
2. Candidates: `hot_items` of the matching period (written by analytics), else computed from threads,
   duplicate clusters and topics.
3. Ranking: the score from `knowledge_core::hot`, then MMR over mean member embeddings.
4. Per item: the members closest to the centroid, their media texts and link summaries go to the `smart`
   alias (`smart-local` when a chat is `local_only`); the reply is sanitised and checked against copying
   private chats.
5. Editorial pass for the title, order and rubrics; fallback to score order.
6. Stored in `digests` (status building, then draft) with `items` carrying `features`, `chat_ids`, `members`
   and `score`; `digest.draft` is emitted. A failure sets status `failed` and raises the `digest_failed` alert.

Prompts and model output are never logged.

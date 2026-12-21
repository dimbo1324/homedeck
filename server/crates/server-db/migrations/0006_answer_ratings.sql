-- Ratings of the agent's answers (Q73 item 10).
--
-- An answer is an `assistant` row of `agent_turns`; it gets a number of its own, which is what
-- the bot's buttons, `POST /v1/answers/{id}/rating` and `hdctl rate` carry. `alias` and `cached`
-- say how the answer came about (the model alias that wrote it; whether it was the semantic
-- cache), so the weekly report can group ratings by them. Neither holds a text.
ALTER TABLE agent_turns ADD COLUMN id bigserial UNIQUE;
ALTER TABLE agent_turns ADD COLUMN alias text;
ALTER TABLE agent_turns ADD COLUMN cached boolean NOT NULL DEFAULT false;

-- At most one rating per answer: `1` for a thumb up, `-1` for a thumb down. Withdrawing a rating
-- deletes the row. `rated_at` is the last change, which is what the weekly report counts by.
CREATE TABLE answer_ratings (
    answer_id  bigint PRIMARY KEY REFERENCES agent_turns (id) ON DELETE CASCADE,
    rating     smallint NOT NULL CHECK (rating IN (-1, 1)),
    rated_at   timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX answer_ratings_rated_at ON answer_ratings (rated_at);

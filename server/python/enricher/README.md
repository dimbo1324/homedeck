# homedeck-enricher

Run with `python -m homedeck_enricher`.

- Embeddings: BAAI/bge-m3 on the CPU (1024 dimensions, normalised), loaded once; cache in Valkey
  (`emb:<model>:<sha256>`, 90 days); stored as `halfvec` through pgvector text literals.
- `rpc.embed` answers the agent's `EmbedRequest` on core NATS.
- `enricher-msg` (`msg.ingested.>`, `msg.edited.>`): level 1, micro-batched (32 messages or 2 s).
- `enricher-enrich` (transcript, ocr, vision, document, link): embeddings of kind `media` and `link`.
- Relevance (level 4): cosine to the interests profile (`interests.toml` + `interest_examples`), then at most
  one model call per message above the threshold.
- `enricher-jobs` (`job.topics`): BERTopic over a period, at most 50,000 messages.

# transcriber

Voice messages, video notes and audio to text (spec §6.4), one recording at a time on the GPU.
Consumes `media.voice`, `media.video_note` and `media.audio` (durable `transcriber`, concurrency 1,
`in_progress` every 60 s while a job runs) and publishes `enrich.done.transcript`.

## What it does with a job
1. **Reuse** (F-TR-5): a transcript already in `media_blobs` for the file's SHA-256 is copied to
   `message_media` (status `done`) and announced; no GPU work.
2. **Night queue** (F-TR-4): a recording longer than `gpu.voice_max_minutes_daytime` (`server.toml`)
   outside `gpu.night_window` (owner's zone) gets `message_media.status = 'deferred'` and is acknowledged.
   A loop inside the window takes deferred rows oldest first and stops starting new ones when it ends.
   Duration comes from the job, else `ffprobe`.
3. **Convert** (F-TR-3): ffmpeg makes a 16 kHz mono WAV in a temporary folder, removed afterwards.
4. **GPU** (F-TR-6): the `gpu` lock is taken only around the engine run and released right after.
5. **Engine**: CrispASR, run directly with the arguments homedeck-transcribe builds (`--backend`, `-m`,
   `-f`, `-l`, `-t`, `--vad -vm`, `-pp -ojf -of`); the child is killed on shutdown. No network, no downloads.
6. **Result** (F-TR-7): text, status `done`, model, time to `message_media`; `media_blobs` upsert; then
   `enrich.done.transcript`. A missing file or model, or an engine failure on the 3rd delivery, sets
   status `failed`, publishes `enrich.done.failed` and fails the job. Transient problems are retried.

## Models the owner must place in `/data/models` (flat, no network in the container)
| Use | File (default) | Override |
|---|---|---|
| Russian (GigaAM-Multilingual-v2, backend `gigaam-mlv2`) | `gigaam-multilingual-v2-e2e-rnnt-q8_0.gguf` | `TRANSCRIBER_MODEL_RU` |
| Spanish, English, others (Whisper, backend `whisper`) | `ggml-large-v3-q5_0.bin` | `TRANSCRIBER_MODEL_GENERAL` |
| Voice activity detection (Silero) | `ggml-silero-v6.2.0.bin` | `TRANSCRIBER_VAD_MODEL` |

The spec names Whisper large-v3-turbo; homedeck's catalog ships large-v3 q5_0, which is the default.
To use turbo, place its ggml file and set `TRANSCRIBER_MODEL_GENERAL`. The language comes from
`MediaJob.lang_hint`, else `chats.lang_hint`; none means Whisper's own detection.

## Environment
`CRISPASR_BIN` (`/opt/crispasr/crispasr`, a CUDA build), `FFMPEG_BIN` (`/usr/bin/ffmpeg`), `FFPROBE_BIN`
(beside ffmpeg), `TRANSCRIBER_THREADS` (4), `TRANSCRIBER_TMP_DIR` (system temp).
`/readyz` checks NATS, Postgres, the engine binary and ffmpeg.

import type {
  TranscribeDiscoveredInput,
  TranscribeDiscovery,
  TranscribeModelEntry,
  TranscribeModelStatus,
  TranscribeSettings,
  TranscribeToolsStatus,
  TranscribeUpdateCheck,
} from "../../types";
import { baseName } from "../context";
import { MOCK_DESKTOP, MOCK_HOME } from "./app";

export const MOCK_MEDIA_DIR = `${MOCK_HOME}\\Recordings`;
export const MOCK_MEDIA_FILES = [
  `${MOCK_MEDIA_DIR}\\interview.mp3`,
  `${MOCK_MEDIA_DIR}\\lecture.mp4`,
  `${MOCK_MEDIA_DIR}\\meeting.wav`,
];
export const MOCK_TOOLS_DIR = `${MOCK_HOME}\\AppData\\Local\\homedeck\\transcribe-tools`;
export const MOCK_BATCH_NAME = "transcription_2026-12-10_12-00-00";
export const MOCK_BATCH_FOLDER = `${MOCK_DESKTOP}\\${MOCK_BATCH_NAME}`;

export function transcribeSettings(): TranscribeSettings {
  return {
    schema_version: 1,
    tools_dir: null,
    language: "ru",
    model_preferences: {},
    speakers: { mode: "auto", max: 6 },
    speech_detection: "standard",
    clean_audio: false,
    device: "auto",
    formats: ["markdown", "text", "pdf", "json"],
    recursive: true,
    parallel: 1,
    threads_per_job: null,
    destination: null,
  };
}

const model = (
  id: string,
  title: string,
  layer: TranscribeModelStatus["layer"],
  languages: string[] | null,
  size: number,
  hotwords: boolean,
): TranscribeModelStatus => ({
  id,
  title,
  layer,
  file: `${id}.gguf`,
  present: true,
  size_bytes: size,
  languages,
  hotwords,
  license: "MIT",
  approx_ram_mb: Math.round(size / 1_000_000) + 400,
  compatible: true,
  problem: null,
  has_previous: false,
});

export function transcribeStatus(): TranscribeToolsStatus {
  return {
    tools_dir: MOCK_TOOLS_DIR,
    tools_dir_source: "default",
    tools_dir_ascii: true,
    engines: [
      {
        build: "gpu",
        executable: `${MOCK_TOOLS_DIR}\\engine-gpu\\crispasr.exe`,
        version: "0.4.2",
        managed: true,
        previous_version: "0.4.1",
        backends: ["vulkan", "cpu"],
        problem: null,
      },
      {
        build: "cpu",
        executable: `${MOCK_TOOLS_DIR}\\engine-cpu\\crispasr.exe`,
        version: "0.4.2",
        managed: false,
        previous_version: null,
        backends: ["cpu"],
        problem: null,
      },
    ],
    models: [
      {
        ...model("whisper-large", "Whisper Large", "built_in", null, 1_100_000_000, false),
        has_previous: true,
      },
      model("gigaam-ru", "GigaAM Russian", "remote", ["ru"], 480_000_000, true),
      model("distil-en", "Distil English", "local", ["en"], 320_000_000, false),
    ],
    companions: [
      {
        id: "silero-vad",
        role: "vad",
        title: "Silero VAD",
        layer: "built_in",
        file: "silero.bin",
        present: true,
        size_bytes: 2_000_000,
        license: "MIT",
      },
      {
        id: "speaker-embedder",
        role: "speaker_embedder",
        title: "Speaker embedder",
        layer: "built_in",
        file: "speakers.bin",
        present: true,
        size_bytes: 25_000_000,
        license: "Apache-2.0",
      },
    ],
    ffmpeg: { path: "C:\\Tools\\ffmpeg\\ffmpeg.exe", version: "7.1" },
    ffprobe: { path: "C:\\Tools\\ffmpeg\\ffprobe.exe", version: "7.1" },
    pdf_browser: "C:\\Program Files\\Browser\\browser.exe",
    effective_models: {
      ru: "gigaam-ru",
      en: "distil-en",
      de: "whisper-large",
      es: "whisper-large",
      pt: "whisper-large",
    },
    catalog_problems: [],
    logical_cpus: 16,
    total_memory_bytes: 32 * 1024 ** 3,
    available_memory_bytes: 8 * 1024 ** 3,
    ready: true,
  };
}

export function discoverInputs(inputs: string[]): TranscribeDiscovery {
  const found: TranscribeDiscoveredInput[] = [];
  const entry = (path: string, index: number): TranscribeDiscoveredInput => {
    const name = baseName(path);
    const media = /\.(mp3|wav|mp4|m4a|flac|mkv)$/i.test(name);
    return {
      path,
      name,
      size_bytes: 8_000_000 + index * 12_000_000,
      duration_secs: media ? 540 + index * 780 : null,
      audio_tracks: media ? 1 : null,
      problem: media ? null : { code: "not_media" },
    };
  };
  inputs.forEach((path, index) => {
    if (/\.[A-Za-z0-9]{2,4}$/.test(path)) found.push(entry(path, index));
    else {
      found.push(entry(`${path}\\standup.mp3`, found.length));
      found.push(entry(`${path}\\workshop.mp4`, found.length));
    }
  });
  return {
    inputs: found,
    searched_folders: inputs.filter((path) => !/\.[A-Za-z0-9]{2,4}$/.test(path)),
  };
}

export function transcribeUpdateCheck(): TranscribeUpdateCheck {
  return {
    checked_utc: "2026-12-10T12:00:00Z",
    engines: [
      {
        build: "gpu",
        state: "update_available",
        installed_version: "0.4.2",
        latest_version: "0.5.0",
        asset: "crispasr-gpu.zip",
        size_bytes: 64_000_000,
        sha256: "a".repeat(64),
        published_utc: "2026-12-05T09:30:00Z",
        release_url: "https://github.com/example/engine/releases/tag/v0.5.0",
        error: null,
      },
      {
        build: "cpu",
        state: "up_to_date",
        installed_version: "0.4.2",
        latest_version: "0.4.2",
        asset: null,
        size_bytes: null,
        sha256: null,
        published_utc: null,
        release_url: null,
        error: null,
      },
    ],
    files: [
      {
        id: "gigaam-ru",
        title: "GigaAM Russian",
        kind: "model",
        role: null,
        file: "gigaam-ru.gguf",
        state: "update_available",
        installed_sha256: "1".repeat(64),
        latest_sha256: "2".repeat(64),
        size_bytes: 480_000_000,
        revision: "9f8e7d6c5b4a",
        last_modified_utc: "2026-12-01T10:00:00Z",
        error: null,
      },
      {
        id: "silero-vad",
        title: "Silero VAD",
        kind: "companion",
        role: "vad",
        file: "silero.bin",
        state: "up_to_date",
        installed_sha256: "3".repeat(64),
        latest_sha256: "3".repeat(64),
        size_bytes: null,
        revision: null,
        last_modified_utc: null,
        error: null,
      },
    ],
    catalog: {
      state: "update_available",
      installed_sha256: "4".repeat(64),
      latest_sha256: "5".repeat(64),
      added_models: ["whisper-turbo"],
      error: null,
    },
    news: [
      {
        kind: "model_repository",
        title: "example/whisper-turbo-gguf",
        url: "https://huggingface.co/example/whisper-turbo-gguf",
        published_utc: "2026-12-08T08:00:00Z",
      },
      {
        kind: "engine_release",
        title: "Engine 0.5.0",
        url: "https://github.com/example/engine/releases/tag/v0.5.0",
        published_utc: "2026-12-05T09:30:00Z",
      },
    ],
  };
}

export function localModelStatus(entry: TranscribeModelEntry): TranscribeModelStatus {
  return {
    id: entry.id,
    title: entry.title,
    layer: "local",
    file: entry.source.file,
    present: false,
    size_bytes: entry.size_bytes ?? null,
    languages: entry.languages ?? null,
    hotwords: entry.hotwords,
    license: entry.license,
    approx_ram_mb: entry.approx_ram_mb,
    compatible: false,
    problem: "not_installed",
    has_previous: false,
  };
}

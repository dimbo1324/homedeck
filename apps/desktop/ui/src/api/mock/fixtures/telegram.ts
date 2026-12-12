import type { TelegramArchiveStatus, TelegramChatSummary } from "../../types";

const DAY = 86_400;

export const MOCK_DEMO_ROOT = "C:\\Users\\orbit\\AppData\\Local\\homedeck\\telegram\\demo-archive";
export const MOCK_ARCHIVE_ROOT = "D:\\chats\\archive";

/** A message of an invented chat, as the mock index holds it. */
export interface MockMessage {
  chat_id: number;
  msg_id: number;
  date: number;
  text: string;
  edited: boolean;
  deleted: boolean;
  reply_to: number | null;
  media_type: string | null;
}

interface ChatScript {
  chat_id: number;
  title: string;
  texts: string[];
}

const SCRIPTS: ChatScript[] = [
  {
    chat_id: -1001999000001,
    title: "Demo: Hiking club",
    texts: [
      "Who is coming to the ridge trail on Saturday?",
      "The forecast says rain after noon, so we start at seven.",
      "Route description and elevation profile: https://example.org/demo/ridge-trail",
      "Yes, count me in, I will bring the stove.",
      "Remember water: the spring at the second hut is dry in autumn.",
      "Photo of the summit cairn",
      "Trail report: the bridge is fine, the lower path is muddy.",
      "Please send me your phone number",
      "We saw two deer near the lake this morning.",
      "Bring layers, the wind on the ridge is strong.",
    ],
  },
  {
    chat_id: -1001999000002,
    title: "Demo: Club de ajedrez",
    texts: [
      "\u00bfQui\u00e9n juega el torneo del s\u00e1bado?",
      "Yo llevo los tableros y los relojes.",
      "Tabla de resultados del torneo: https://example.org/demo/torneo",
      "La apertura siciliana me est\u00e1 dando problemas.",
      "S\u00ed, cuenta conmigo para el s\u00e1bado.",
      "Foto del tablero al final de la partida",
      "Propongo un torneo suizo de cinco rondas.",
      "Gracias por organizar la simult\u00e1nea.",
    ],
  },
  {
    chat_id: -1001999000003,
    title: "\u041a\u043d\u0438\u0436\u043d\u044b\u0439 \u043a\u043b\u0443\u0431 (demo)",
    texts: [
      "\u041a\u0442\u043e \u0443\u0436\u0435 \u0434\u043e\u0447\u0438\u0442\u0430\u043b \u043a\u043d\u0438\u0433\u0443 \u043c\u0435\u0441\u044f\u0446\u0430?",
      "\u0412\u0441\u0442\u0440\u0435\u0447\u0430\u0435\u043c\u0441\u044f \u0432 \u0431\u0438\u0431\u043b\u0438\u043e\u0442\u0435\u043a\u0435 \u0432 \u0441\u0435\u043c\u044c \u0432\u0435\u0447\u0435\u0440\u0430.",
      "\u0421\u043f\u0438\u0441\u043e\u043a \u0447\u0442\u0435\u043d\u0438\u044f \u043d\u0430 \u043e\u0441\u0435\u043d\u044c: https://example.org/demo/spisok",
      "\u041e\u0442\u043b\u0438\u0447\u043d\u043e, \u0442\u043e\u0433\u0434\u0430 \u0432 \u043f\u044f\u0442\u043d\u0438\u0446\u0443.",
      "Reading list for the autumn, in English for the guests",
    ],
  },
];

const MEDIA = new Set(["Photo of the summit cairn", "Foto del tablero al final de la partida"]);

/** Invented messages dated back from `now`: one a day for three weeks, then sparser. */
export function mockMessages(now: number): MockMessage[] {
  const all: MockMessage[] = [];
  for (const script of SCRIPTS) {
    let id = 100;
    for (let day = 0; day < 40; day += 1) {
      const text = script.texts[(day * 3 + (script.chat_id % 7)) % script.texts.length] ?? "";
      const age = day < 21 ? day : 21 + (day - 21) * 5;
      id += 1;
      all.push({
        chat_id: script.chat_id,
        msg_id: id,
        date: now - age * DAY - 3_600 * (1 + (day % 9)),
        text,
        edited: day % 11 === 4,
        deleted: day % 17 === 6,
        reply_to: day % 4 === 3 ? id - 1 : null,
        media_type: MEDIA.has(text) ? "photo" : null,
      });
    }
  }
  return all.sort((a, b) => a.date - b.date || a.msg_id - b.msg_id);
}

export function mockChats(now: number, root: string): TelegramChatSummary[] {
  const messages = mockMessages(now);
  const byTitle = [...SCRIPTS].sort((a, b) =>
    a.title.toLowerCase().localeCompare(b.title.toLowerCase()),
  );
  return byTitle.map((script, index) => {
    const own = messages.filter((message) => message.chat_id === script.chat_id);
    return {
      chat_id: script.chat_id,
      title: script.title,
      folder: `demo_${-script.chat_id}`,
      records: own.length + 6,
      parts: 2 + index,
      bytes: 90_000 * (index + 1) + root.length,
      oldest: own[0]?.date ?? null,
      newest: own.at(-1)?.date ?? null,
      phase: "live",
      floor_reason: index === 1 ? "manual_trim_50" : null,
    };
  });
}

export function mockArchive(
  source: "demo" | "setting" | "default",
  now: number,
): TelegramArchiveStatus {
  const root = source === "demo" ? MOCK_DEMO_ROOT : MOCK_ARCHIVE_ROOT;
  const chats = source === "default" ? [] : mockChats(now, root);
  return {
    root: source === "default" ? "C:\\Users\\orbit\\Desktop\\ChatImport" : root,
    source,
    is_demo: source === "demo",
    exists: source !== "default",
    cloud_synced: false,
    chats,
    records: chats.reduce((sum, chat) => sum + chat.records, 0),
    bytes: chats.reduce((sum, chat) => sum + chat.bytes, 0),
    unreadable_chats: 0,
  };
}

// What the pages that make a bot, and the notices of folders, stand on: the design's own examples, laid over a scenario.
import { BotId, ChannelId, ClientId, FolderName, FolderNoticeId, MessageId, Timestamp, type Bot, type Channel, type Look } from "@foldbots/client-contract";
import { OWNER, type MockSeed } from "./service.ts";

const BLUE = "Telefone azul";
/** The bots that another device put in folders of the owner's, one after another. */
const placed: readonly { readonly id: string; readonly name: string; readonly job: string; readonly look: Look; readonly folder: string }[] = [
  { id: "bot-nuno", name: "Nuno", job: "Cartazes", look: { shape: "sheet", color: "mint", eyes: "oval", mouth: "smile", cheek: "plain", temperament: "curious" }, folder: "Projetos/cartazes" },
  { id: "bot-mel", name: "Mel", job: "Contratos", look: { shape: "pebble", color: "sun", eyes: "round", mouth: "smirk", cheek: "plain", temperament: "calm" }, folder: "Documentos/Contratos" },
  { id: "bot-beto", name: "Beto", job: "Portão", look: { shape: "tent", color: "grape", eyes: "block", mouth: "smile", cheek: "plain", temperament: "calm" }, folder: "Imagens/Portão" },
];

/** The first `count` of them, with what was asked there and the notice of each. `moved`: it put the first one in as many folders after that. `by`: the device that did. */
export function withPlaced(seed: MockSeed, count: number, moved = 0, by = ClientId("client-blue"), now: Date = new Date()): MockSeed {
  const at = (minute: number) => Timestamp(new Date(now.getFullYear(), now.getMonth(), now.getDate(), 14, minute).toISOString());
  const bots = placed.slice(0, count);
  const channelId = (id: string) => `channel-${id}` as Channel["channelId"];
  return {
    ...seed,
    bots: [...seed.bots, ...bots.map(({ id, name, job, look }): Bot => ({ botId: BotId(id), name, job, look, role: job, pinned: false, activity: "idle" }))],
    channels: [...seed.channels, ...bots.map(({ id }) => ({ channelId: channelId(id), name: null, botIds: [BotId(id)], unread: 0, readUpTo: null }))],
    messages: [
      ...seed.messages,
      ...bots.flatMap(({ id }) => [
        { messageId: MessageId(`message-${id}-1`), channelId: channelId(id), author: { kind: "person", personId: OWNER } as const, sentAt: at(21), text: "Liste o que há nesta pasta.", attachments: [], state: "complete" as const },
        { messageId: MessageId(`message-${id}-2`), channelId: channelId(id), author: { kind: "bot", botId: BotId(id) } as const, sentAt: at(22), text: "São 14 arquivos. Mando a lista já.", attachments: [], state: "complete" as const },
      ]),
    ],
    folders: { ...seed.folders, ...Object.fromEntries(bots.map(({ id, folder }) => [id, folder])) },
    notices: Object.fromEntries(
      bots.map(({ id, folder }, i) => [
        id,
        [folder, ...(i === 0 ? ["Recibos", "Jardim"].slice(0, moved) : [])].map((path, n) => ({
          noticeId: FolderNoticeId(`notice-${id}-${n}`),
          clientId: by,
          deviceName: BLUE,
          folderName: FolderName(path.split("/").at(-1) ?? ""),
          at: at(20 + n),
        })),
      ]),
    ),
  };
}

/** As many more bots, or channels, as there can be. */
export function filled(seed: MockSeed, with_: "bots" | "conversations"): MockSeed {
  const [bot] = seed.bots;
  const [channel] = seed.channels;
  if (bot === undefined || channel === undefined) return seed;
  if (with_ === "bots") return { ...seed, bots: [...seed.bots, ...Array.from({ length: 50 - seed.bots.length }, (_, i) => ({ ...bot, botId: BotId(`bot-more-${i}`), name: `Bot ${i + 1}`, activity: "idle" as const }))] };
  return { ...seed, channels: [...seed.channels, ...Array.from({ length: 100 - seed.channels.length }, (_, i) => ({ ...channel, channelId: `channel-more-${i}` as Channel["channelId"], name: `canal ${i + 1}`, unread: 0, readUpTo: null }))] };
}

/** The owner wrote to Coral this many minutes ago, who gave no sign since. */
export function asked(seed: MockSeed, minutes: number): MockSeed {
  const sentAt = Timestamp(new Date(Date.now() - minutes * 60_000).toISOString());
  return { ...seed, messages: [...seed.messages, { messageId: MessageId("message-asked"), channelId: ChannelId("channel-bot-coral"), author: { kind: "person", personId: OWNER }, sentAt, text: "Rotule as issues de hoje.", attachments: [], state: "complete" }] };
}

/** Those of the bots called `ids` as `over` has them. */
export const having = (seed: MockSeed, ids: readonly BotId[], over: Partial<Bot>): MockSeed => ({ ...seed, bots: seed.bots.map((bot) => (ids.includes(bot.botId) ? { ...bot, ...over } : bot)) });

const LONG_NAME = "Bartolomeu Montenegro Cavalcanti Pereira";
/** The first three bots of the list as an owner can call them at most. */
export const longNames = (seed: MockSeed): MockSeed => ({ ...seed, bots: seed.bots.map((bot, i) => (i < 5 ? { ...bot, name: LONG_NAME, job: "Acompanhamento de prazos" } : bot)) });

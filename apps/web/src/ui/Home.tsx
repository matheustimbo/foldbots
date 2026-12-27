// The home: one list with floating glass controls, pinned favorites at top, grouped by what each conversation needs of
// the owner, and an always-visible bottom search field. A row is a sign only: what a bot asks is answered in its
// conversation.
import type { AwayNotice, Bot, Channel, ChannelId, Timestamp } from "@foldbots/client-contract";
import { Children, useId, useLayoutEffect, useRef, useState, type CSSProperties, type KeyboardEvent, type ReactNode } from "react";
import { canMakeBots } from "../core/bots.ts";
import { canMakeChannels } from "../core/channels.ts";
import { SILENT_MS, hasRowMenu, isWithoutFolder, removedIn, silentSince } from "../core/edit-bot.ts";
import { offers, type ClientState } from "../core/model.ts";
import { t } from "../i18n/index.ts";
import { Avatar } from "./Avatar.tsx";
import { ChannelFaces } from "./ChannelFaces.tsx";
import { channelName, channelOfBot, directBot, writerIn } from "./channels.ts";
import { useClient } from "./client-context.ts";
import { Aloud } from "./Confirm.tsx";
import { useConfirm } from "./confirming.ts";
import { colorOf, faceOf } from "./face.ts";
import { groupsOf, namesOf, type TalkRow, type WaitingRow, type WorkingRow } from "./groups.ts";
import { Icon } from "./Icon.tsx";
import { shortWords } from "./marks.ts";
import { ActionsButton, DrawerButton } from "./Places.tsx";
import { useHold } from "./RowMenu.tsx";
import { BotName, Said, calledBy, inFull, isolate, spokenName } from "./text.tsx";
import { agoTime, shortTime, useNow, useOnceAfter } from "./time.ts";
import { activityText, awayText, refusalText } from "./words.ts";

type Group = "waiting" | "working" | "talks";

/** What the home comes back to, after a conversation took its place. */
export interface HomeMemory {
  readonly open: Readonly<Record<Group, boolean>>;
  readonly scroll: number;
  /** The conversation the owner went to from here. */
  readonly from: ChannelId | null;
}

export const freshHome: HomeMemory = { open: { waiting: true, working: true, talks: true }, scroll: 0, from: null };

export interface HomeProps {
  state: ClientState;
  /** The plus button in the floating header. */
  plus: ReactNode;
  /** Beside the list. Null when nothing is open there, or when there is no room for it. */
  openChannel: ChannelId | null;
  memory: HomeMemory;
  onMemory: (memory: HomeMemory) => void;
  onOpen: (channelId: ChannelId, source?: HTMLElement | null) => void;
  /** The owner asks for the menu of a row. */
  onMenu: (channelId: ChannelId) => void;
  onOpenDrawer: (from: HTMLElement) => void;
  onOpenActions: (from: HTMLElement) => void;
  searchRef?: React.RefObject<HTMLInputElement | null>;
  /** What the app says above everything, such as a lost connection. */
  notice: ReactNode;
  /** What another device did, over the list. */
  strip: ReactNode;
  /** In place of the groups, while there is no bot. */
  empty: ReactNode;
}

export function Home({
  state,
  plus,
  openChannel,
  memory,
  onMemory,
  onOpen,
  onMenu,
  onOpenDrawer,
  onOpenActions,
  searchRef,
  notice,
  strip,
  empty,
}: HomeProps) {
  const client = useClient();
  const now = useNow();
  const [query, setQuery] = useState("");
  const [unfolding, setUnfolding] = useState<Group | null>(null);
  const title = useRef<HTMLElement>(null);
  const localSearch = useRef<HTMLInputElement>(null);
  const searchInput = searchRef ?? localSearch;
  const list = useRef<HTMLDivElement>(null);

  const [arrived] = useState(memory);
  useLayoutEffect(() => {
    if (list.current === null) return;
    list.current.scrollTop = arrived.scroll;
    // A conversation the owner answered may have gone to a closed group, with no row to come back to.
    if (arrived.from !== null) (rowOf(list.current, arrived.from) ?? title.current)?.focus({ preventScroll: true });
  }, [arrived]);

  // The open conversation's row is drawn anew in another group, and leaves a closed one when the conversation
  // closes: the focus that was on it would be lost.
  const focused = useRef<string | undefined>(undefined);
  const lastOpen = useRef(openChannel);
  useLayoutEffect(() => {
    const channelId = openChannel ?? lastOpen.current;
    lastOpen.current = openChannel;
    if (list.current === null || channelId === null || focused.current !== channelId || document.activeElement !== document.body) return;
    (rowOf(list.current, channelId) ?? title.current)?.focus({ preventScroll: true });
  });

  const wanted = query.replace(/^[@#]/, "").trim().toLocaleLowerCase(t.locale);
  const match = ({ bot, channel }: { bot: Bot | undefined; channel: Channel }) =>
    [bot?.job, bot?.name, channel.name].some((name) => (name ?? "").toLocaleLowerCase(t.locale).includes(wanted));
  const all = groupsOf(state);
  const waiting = all.waiting.filter(match);
  const working = all.working.filter(match);
  const talks = all.talks.filter(match);

  const favorites =
    wanted !== "" || empty
      ? []
      : state.bots
          .filter((bot) => bot.pinned)
          .flatMap((bot) => {
            const ch = channelOfBot(state, bot.botId);
            return ch === undefined ? [] : [{ bot, channelId: ch.channelId }];
          });

  const open = (channelId: ChannelId, source?: HTMLElement | null) => {
    onMemory({ ...memory, scroll: list.current?.scrollTop ?? 0, from: channelId });
    onOpen(channelId, source);
  };

  const toggle = (group: Group) => {
    const nextOpen = !memory.open[group];
    if (nextOpen) setUnfolding(group);
    onMemory({ ...memory, open: { ...memory.open, [group]: nextOpen } });
  };

  const section = (group: Group, name: string, count: number | null, inside: string, rows: ReactNode) => (
    <GroupOfRows
      key={group}
      group={group}
      name={name}
      count={count}
      inside={inside}
      open={memory.open[group] || wanted !== ""}
      unfold={unfolding === group}
      onToggle={() => toggle(group)}
    >
      {rows}
    </GroupOfRows>
  );
  const selected = (channelId: ChannelId) => channelId === openChannel;
  /** A closed group still shows the conversation that is open beside the list. */
  const shownOf = <T extends { channel: Channel }>(group: Group, rows: readonly T[]) =>
    memory.open[group] || wanted !== "" ? rows : rows.filter((row) => selected(row.channel.channelId));
  const each = (channelId: ChannelId) => ({ state, now, selected: selected(channelId), onOpen: open, onMenu });

  return (
    <>
      <header className="top home-top">
        <DrawerButton onOpen={onOpenDrawer} />
        <Said as="h1" ref={title} tabIndex={-1} className="top-name fb-text-space ellipsis">
          {state.space?.name}
        </Said>
        {plus}
      </header>

      <div
        className="list"
        ref={list}
        onKeyDown={walk}
        onFocus={(e) => (focused.current = e.target.dataset.channel)}
        onBlur={(e) => {
          // When the whole window loses the focus, the row is still the active element.
          if (document.activeElement !== e.target) focused.current = undefined;
        }}
      >
        {notice}
        {strip}
        {state.spaceFull === true && openChannel === null && (
          <p className="notice fb-text-hint" role="status">
            {t.app.spaceFull}
          </p>
        )}
        {state.away && !state.away.dismissed && (
          <Away
            away={state.away}
            onDismiss={() => {
              client.dismissAway();
              title.current?.focus();
            }}
          />
        )}

        {favorites.length > 0 && (
          <div className="pins" role="group" aria-label={t.places.favorites}>
            {favorites.map(({ bot, channelId }, i) => (
              <button
                key={bot.botId}
                type="button"
                className="pin"
                data-pin={channelId}
                data-bot-id={bot.botId}
                aria-label={spokenName(bot)}
                style={{ "--lag": `${-(i * 1.63)}s` } as CSSProperties}
                onClick={(e) => open(channelId, e.currentTarget)}
              >
                <span className="pin-face">
                  <Avatar bot={bot} size={55} />
                </span>
                <Said className="pin-label ellipsis">{calledBy(bot)}</Said>
              </button>
            ))}
          </div>
        )}

        {empty}
        {!empty && all.waiting.length === 0 && wanted === "" && <p className="none-waiting fb-text-hint">{t.home.noneWaiting}</p>}
        {waiting.length > 0 &&
          section(
            "waiting",
            t.home.waiting,
            waiting.length,
            named(waiting),
            shownOf("waiting", waiting).map((row) => <Waiting key={`${row.channel.channelId} ${row.bot.botId}`} row={row} {...each(row.channel.channelId)} />),
          )}
        {working.length > 0 &&
          section(
            "working",
            t.home.working,
            working.length,
            [named(working), unreadIn(working)].filter((part) => part !== "").join(", "),
            shownOf("working", working).map((row) => <Working key={row.channel.channelId} row={row} {...each(row.channel.channelId)} />),
          )}
        {talks.length > 0 &&
          section(
            "talks",
            t.home.talks,
            talks.length,
            newsIn(talks),
            <>
              {shownOf("talks", talks).map((row) => (
                <Talk key={row.channel.channelId} row={row} {...each(row.channel.channelId)} />
              ))}
              {state.olderRemoved && offers(state, "removeBots") && wanted === "" && memory.open.talks && (
                <li>
                  <button type="button" className="older-removed link fb-text-hint" onClick={() => client.readOlderRemoved()}>
                    {t.conversation.older}
                  </button>
                </li>
              )}
            </>,
          )}
        {waiting.length + working.length + talks.length === 0 && wanted !== "" && <p className="none-waiting fb-text-hint wraps">{t.home.noMatch(isolate(query))}</p>}
      </div>

      <div className="bottom home-bottom">
        <ActionsButton onOpen={onOpenActions} />
        <search
          className="search-field glass"
          onKeyDown={(e) => {
            if (e.key !== "Escape") return;
            e.preventDefault();
            e.stopPropagation();
            setQuery("");
            title.current?.focus({ preventScroll: true });
          }}
        >
          <Icon name="search" size={19} stroke={1.75} />
          <input
            ref={searchInput}
            type="search"
            className="fb-text-body"
            aria-label={t.home.search}
            placeholder={t.home.openSearch}
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            autoComplete="off"
          />
          {query !== "" && (
            <button
              type="button"
              className="search-clear"
              aria-label={t.home.closeSearch}
              onClick={() => {
                setQuery("");
                searchInput.current?.focus({ preventScroll: true });
              }}
            >
              <Icon name="close" size={17} stroke={1.9} />
            </button>
          )}
        </search>
      </div>
    </>
  );
}

const rowOf = (list: HTMLElement, channelId: ChannelId) => [...list.querySelectorAll<HTMLElement>("[data-channel]")].find((row) => row.dataset.channel === channelId);

/** The arrows go from one button of the list to the next. */
function walk(e: KeyboardEvent<HTMLElement>) {
  if (e.altKey || e.ctrlKey || e.metaKey || e.shiftKey || !(e.target instanceof HTMLButtonElement)) return;
  const buttons = [...e.currentTarget.querySelectorAll<HTMLButtonElement>("button")];
  const at = buttons.indexOf(e.target);
  const to = { ArrowDown: at + 1, ArrowUp: at - 1, Home: 0, End: buttons.length - 1 }[e.key];
  if (to === undefined) return;
  e.preventDefault();
  buttons[to]?.focus();
}

const named = (rows: readonly { bot: Bot }[]) => namesOf([...new Map(rows.map(({ bot }) => [bot.botId, isolate(calledBy(bot))])).values()]);

const hasFinished = ({ bot, channel }: TalkRow) => bot?.activity === "done" && channel.unread > 0;

/** "3 novas" in all of them, or nothing. */
function unreadIn(rows: readonly { channel: Channel }[]): string {
  const unread = rows.reduce((sum, { channel }) => sum + channel.unread, 0);
  return unread > 0 ? t.home.newCount(unread) : "";
}

/** "1 terminou, 3 novas": what the closed group of conversations has to say. */
function newsIn(talks: readonly TalkRow[]): string {
  const finished = talks.filter(hasFinished).length;
  return [finished > 0 ? t.home.finishedCount(finished) : "", unreadIn(talks.filter((row) => !hasFinished(row)))].filter((part) => part !== "").join(", ");
}

function GroupOfRows({
  group,
  name,
  count,
  inside,
  open,
  unfold,
  onToggle,
  children,
}: {
  group: Group;
  name: string;
  count: number | null;
  /** What it holds, said while it is closed. */
  inside: string;
  open: boolean;
  unfold: boolean;
  onToggle: () => void;
  /** The rows to show: while it is closed, none or those of the open conversation. */
  children: ReactNode;
}) {
  const id = useId();
  return (
    <section className="group" aria-labelledby={id}>
      <h2 className="group-head" data-head={group}>
        <button type="button" className="group-button" aria-expanded={open} onClick={onToggle}>
          <span id={id} className="group-name fb-text-group">
            {name}
          </span>
          {count !== null && <span className="count group-count fb-text-note">{count}</span>}
          {!open && <span className="group-inside fb-text-situation ellipsis">{inside}</span>}
          <Icon name="chevronDown" size={16} stroke={2} className="group-arrow" />
        </button>
      </h2>
      {Children.count(children) > 0 && (
        <ul className={unfold ? "rows unfold" : "rows"} data-rows={group}>
          {children}
        </ul>
      )}
    </section>
  );
}

interface RowProps<T> {
  row: T;
  state: ClientState;
  now: Date;
  selected: boolean;
  onOpen: (channelId: ChannelId, source?: HTMLElement | null) => void;
  onMenu: (channelId: ChannelId) => void;
}

function Row({
  state,
  channel,
  bot,
  selected,
  quiet = false,
  tone,
  hint,
  dot = false,
  meta,
  aloud,
  onOpen,
  onMenu,
}: {
  state: ClientState;
  channel: Channel;
  /** Undefined for a channel: it shows its bots. */
  bot: Bot | undefined;
  selected: boolean;
  /** Nothing happens in it now. */
  quiet?: boolean;
  tone?: "waiting" | "working" | "stopped" | "finished" | undefined;
  hint: string;
  /** 6 px brand dot next to the timestamp. */
  dot?: boolean;
  /** Right-aligned timestamp or status text. */
  meta: ReactNode;
  /** Extra label read aloud (e.g. "Pergunta", "2 mensagens não lidas"). */
  aloud?: ReactNode;
  onOpen: (channelId: ChannelId, source?: HTMLElement | null) => void;
  onMenu: (channelId: ChannelId) => void;
}) {
  const own = directBot(state, channel);
  const removed = removedIn(state, channel.channelId) !== undefined;
  const hasMenu = own !== undefined && (removed ? offers(state, "removeBots") : hasRowMenu(state, own));
  const hold = useHold(hasMenu ? () => onMenu(channel.channelId) : null);
  return (
    <li>
      <button
        type="button"
        className={`row${quiet ? " row-quiet" : ""}${tone ? ` row-${tone}` : ""}`}
        data-channel={channel.channelId}
        data-bot={bot ? colorOf(bot.look) : "channel"}
        data-bot-id={bot?.botId}
        data-removed={removed ? "" : undefined}
        data-menu={hasMenu ? "" : undefined}
        data-unread={channel.unread > 0 ? String(channel.unread) : undefined}
        aria-current={selected ? "true" : undefined}
        onClick={(e) => onOpen(channel.channelId, e.currentTarget)}
        {...hold}
      >
        <span className="row-face">{bot ? <Avatar bot={bot} size={39} /> : <ChannelFaces state={state} channel={channel} />}</span>
        <span className="row-text">
          <span className="row-head">
            {bot ? <BotName bot={bot} className="row-name fb-text-strong ellipsis" /> : <Said className="row-name fb-text-strong ellipsis">{channelName(state, channel)}</Said>}
            <span className="row-meta fb-text-note">
              {dot && <span className="unread-dot" aria-hidden="true" />}
              {meta}
            </span>
          </span>
          <Said className="row-hint fb-text-hint ellipsis">{hint}</Said>
          {aloud}
        </span>
      </button>
    </li>
  );
}

/** Screen-reader unread count, paired visually with the 6 px dot. */
function UnreadAloud({ count }: { count: number }) {
  return (
    <span className="unread visually-hidden">
      <span>{t.home.unreadLabel(count)}</span>
    </span>
  );
}

function When({ at, now, ago = false }: { at: Timestamp; now: Date; ago?: boolean }) {
  return <time dateTime={at}>{ago ? agoTime(at, now) : shortTime(at, now)}</time>;
}

/** The most of a message a preview has: the contract's `PREVIEW_MAX`. */
const PREVIEW_MAX = 200;

/** The newest message as the row says it: who wrote it, when that is not the row's own bot. With none yet, that the bot is ready. */
function lastWords(state: ClientState, channel: Channel): string {
  const last = channel.lastMessage;
  if (!last) {
    if (directBot(state, channel) !== undefined) return canMakeBots(state) ? t.home.ready : "";
    return canMakeChannels(state) ? t.conversation.empty : "";
  }
  if (last.author.kind === "person") return last.author.personId === state.owner ? t.home.you(last.text) : last.text;
  if (last.author.kind !== "bot") return last.text;
  const words = shortWords(last.text, Array.from(last.text).length >= PREVIEW_MAX);
  if (directBot(state, channel) !== undefined) return words;
  const author = writerIn(state, last.author.botId);
  return author === undefined ? words : t.conversation.said(calledBy(author), words);
}

function Waiting({ row: { bot, channel, requests }, state, now, ...rest }: RowProps<WaitingRow>) {
  const [first] = requests;
  const unread = channel.unread > 0 && <UnreadAloud count={channel.unread} />;
  if (first === undefined) {
    const last = channel.lastMessage;
    return (
      <Row
        state={state}
        channel={channel}
        bot={bot}
        {...rest}
        tone="stopped"
        hint={isWithoutFolder(bot) ? t.noFolder.hint : lastWords(state, channel)}
        meta={
          <>
            <span className="row-badge danger">{t.home.stopped}</span>
            {last && <When at={last.sentAt} now={now} ago />}
          </>
        }
        aloud={unread}
      />
    );
  }
  const answer = state.answers.get(first.requestId);
  const asks = directBot(state, channel) === undefined ? t.home.inChannel(channelName(state, channel), inFull(first.summary)) : inFull(first.summary);
  const hint =
    answer === undefined ? asks : answer.status === "failed" ? t.request.notAnswered(refusalText(answer.refusal)) : answer.status === "sending" ? t.request.sending : t.request.accepted;
  const stopped = bot.activity === "error";
  return (
    <Row
      state={state}
      channel={channel}
      bot={bot}
      {...rest}
      tone={stopped ? "stopped" : "waiting"}
      dot={!stopped}
      hint={hint}
      meta={
        <>
          {stopped && <span className="row-badge danger">{t.home.stopped}</span>}
          {!stopped && requests.length > 1 && <span className="row-badge">{t.home.requestCount(requests.length)}</span>}
          <When at={first.openedAt} now={now} ago />
        </>
      }
      aloud={
        <>
          {!stopped && <span className="visually-hidden">{t.home.question}</span>}
          {unread}
        </>
      }
    />
  );
}

function Working({ row: { bot, channel }, state, now, ...rest }: RowProps<WorkingRow>) {
  const working = faceOf(bot.activity) === "rateLimited" ? activityText(bot.activity) : null;
  return (
    <Row
      state={state}
      channel={channel}
      bot={bot}
      {...rest}
      tone="working"
      dot={channel.unread > 0}
      hint={lastWords(state, channel)}
      meta={
        <>
          {working !== null && <span className="row-badge">{working}</span>}
          {channel.lastMessage && <When at={channel.lastMessage.sentAt} now={now} />}
        </>
      }
      aloud={
        <>
          <span className="visually-hidden">{activityText(bot.activity)}</span>
          {channel.unread > 0 && <UnreadAloud count={channel.unread} />}
        </>
      }
    />
  );
}

function Talk({ row, state, now, ...rest }: RowProps<TalkRow>) {
  const client = useClient();
  const { bot, channel } = row;
  const { unread, lastMessage } = channel;
  const when = lastMessage && <When at={lastMessage.sentAt} now={now} />;
  const finished = hasFinished(row);
  const removed = row.removed === true;
  const paused = bot?.activity === "paused" && !removed;
  const isSilent = useOnceAfter(bot === undefined ? null : silentSince(state, bot, channel.channelId), SILENT_MS, client.serviceNow);
  return (
    <Row
      state={state}
      channel={channel}
      bot={bot}
      {...rest}
      quiet
      tone={finished ? "finished" : undefined}
      dot={unread > 0 && !finished}
      hint={isSilent ? t.silent.hint : lastWords(state, channel)}
      meta={
        <>
          {finished ? (
            <span className="row-badge row-finished">{t.home.finished}</span>
          ) : paused ? (
            <span className="row-badge">{t.activity.paused}</span>
          ) : removed ? (
            <span className="row-badge">{t.removedBot.sign}</span>
          ) : null}
          {when}
        </>
      }
      aloud={unread > 0 && <UnreadAloud count={unread} />}
    />
  );
}

/**
 * No device shows it again once it is dismissed, so it asks first: beside the cross, where the notice's own text was.
 * Each text has its room from the start.
 */
function Away({ away, onDismiss }: { away: AwayNotice; onDismiss: () => void }) {
  const { asking, withdrawn, control } = useConfirm(`${away.since} ${awayText(away)}`, onDismiss);
  return (
    <div className="notice away">
      <p className="away-text" role="status">
        <span data-shown={asking === null} aria-hidden={asking !== null}>
          <span className="fb-text-hint-strong">{t.away.since(shortTime(away.since))}</span> <span className="fb-text-hint">{awayText(away)}</span>
        </span>
        <span className="danger" data-shown={asking !== null} aria-hidden>
          <span className="fb-text-hint-strong">{t.confirm.asks(t.away.dismiss)}</span> <span className="fb-text-hint">{t.confirm.awayDoes}</span>
        </span>
      </p>
      <Aloud asking={asking} withdrawn={withdrawn} does={t.confirm.awayDoes} />
      <button type="button" className="icon-button confirm" aria-label={asking ? t.confirm.asks(t.away.dismiss) : t.away.dismiss} {...control}>
        <Icon name="close" size={18} />
      </button>
    </div>
  );
}

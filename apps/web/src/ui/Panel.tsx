// Profile of a bot or channel: over the conversation below 1200 px, and as the third column from 1200 px on.
// Keeps every real fact, edit entry, request detail, and channel member link.
import type { Bot, Channel, ChannelId } from "@foldbots/client-contract";
import { useEffect, useId, useRef, useSyncExternalStore, type ReactNode } from "react";
import { hasEditPage, removedIn } from "../core/edit-bot.ts";
import { botById, offeredAnswers, type ClientState } from "../core/model.ts";
import { t } from "../i18n/index.ts";
import { subscribeTheme, themeChoice } from "../theme/theme.ts";
import { Avatar } from "./Avatar.tsx";
import { ChannelFaces } from "./ChannelFaces.tsx";
import { channelName, channelOfBot, directBot } from "./channels.ts";
import { useClient } from "./client-context.ts";
import { colorOf } from "./face.ts";
import { FolderTrail } from "./FolderPath.tsx";
import { Icon, type IconName } from "./Icon.tsx";
import { onlyQuestion, readOf } from "./Letter.tsx";
import { Sign } from "./Sign.tsx";
import { BotName, Said, calledBy, displayName, inFull, isolate, spokenName } from "./text.tsx";
import { onDay, since, useNow } from "./time.ts";
import { activityText, situationText } from "./words.ts";

export interface PanelProps {
  state: ClientState;
  channel: Channel;
  onOpen: (channelId: ChannelId) => void;
  /** Present when shown over the conversation (<1200 px). */
  onClose?: (() => void) | undefined;
  /** Opens EditBot when the owner can edit this bot. */
  onEdit?: ((bot: Bot) => void) | undefined;
  /** Opens Appearance from the profile. */
  onLook?: (() => void) | undefined;
}

export function Panel({ state, channel, onOpen, onClose, onEdit, onLook }: PanelProps) {
  const closeRef = useRef<HTMLButtonElement>(null);
  const bot = directBot(state, channel);
  useEffect(() => {
    if (onClose !== undefined) closeRef.current?.focus({ preventScroll: true });
  }, [onClose]);

  if (bot) {
    return (
      <AboutBot
        state={state}
        channel={channel}
        bot={bot}
        onOpen={onOpen}
        onClose={onClose}
        closeRef={closeRef}
        onEdit={onEdit}
        onLook={onLook}
      />
    );
  }
  return (
    <aside
      className={onClose === undefined ? "panel" : "panel profile-over"}
      data-talk="channel"
      aria-label={t.bot.details(channelName(state, channel))}
    >
      {onClose !== undefined && (
        <div className="top profile-top">
          <button ref={closeRef} type="button" className="round glass" aria-label={t.profile.close} onClick={onClose}>
            <Icon name="close" size={20} stroke={1.8} />
          </button>
        </div>
      )}
      <div className="profile-center">
        <div className="panel-bot">
          <ChannelFaces state={state} channel={channel} />
          <Said as={onClose === undefined ? "h2" : "h1"} className="profile-role wraps">
            {channelName(state, channel)}
          </Said>
          <p className="profile-name fb-text-hint">{t.channel.members(channel.botIds.length)}</p>
        </div>
        <Section name={t.channel.here}>
          <ul className="box">
            {channel.botIds.map((botId) => {
              const member = botById(state, botId);
              return member && <Member key={botId} state={state} bot={member} onOpen={onOpen} />;
            })}
          </ul>
        </Section>
      </div>
    </aside>
  );
}

function Section({ name, children }: { name: string; children: ReactNode }) {
  const id = useId();
  return (
    <section className="profile-section" aria-labelledby={id}>
      <h2 id={id} className="panel-heading fb-text-group">
        {name}
      </h2>
      {children}
    </section>
  );
}

/** A bot of the channel. It opens the bot's own conversation, where it has one. */
function Member({ state, bot, onOpen }: { state: ClientState; bot: Bot; onOpen: (channelId: ChannelId) => void }) {
  const own = channelOfBot(state, bot.botId);
  const asks = state.requests.find((r) => r.botId === bot.botId);
  const stopped = bot.activity === "error";
  const row = (
    <>
      <Avatar bot={bot} size={35} />
      <span className="panel-row-text">
        <BotName bot={bot} className="fb-text-hint-strong ellipsis" beside="fb-text-situation" />
        <Said className="quiet fb-text-hint ellipsis">{asks ? inFull(asks.summary) : activityText(bot.activity)}</Said>
      </span>
      {stopped ? <Sign kind="stopped" /> : asks && <Sign kind="question" />}
    </>
  );
  return (
    <li>
      {own ? (
        <button type="button" className="panel-row" onClick={() => onOpen(own.channelId)}>
          {row}
        </button>
      ) : (
        <span className="panel-row">{row}</span>
      )}
    </li>
  );
}

function AboutBot({
  state,
  channel,
  bot,
  onOpen,
  onClose,
  closeRef,
  onEdit,
  onLook,
}: PanelProps & { bot: Bot; closeRef: React.RefObject<HTMLButtonElement | null> }) {
  const client = useClient();
  const now = useNow();
  const theme = useSyncExternalStore(subscribeTheme, themeChoice);
  const removed = removedIn(state, channel.channelId);
  useEffect(() => {
    if (removed === undefined && !state.settings.has(bot.botId)) client.readSettings(bot.botId);
  }, [client, bot.botId, removed, state.settings]);

  const request = state.requests.find((r) => r.channelId === channel.channelId);
  const read = request && readOf(state, request.requestId);
  const channels = state.channels.filter((c) => c.channelId !== channel.channelId && c.botIds.includes(bot.botId) && directBot(state, c) === undefined);
  const answers = read === undefined ? [] : whatAnswersDo(read);
  const folder = state.settings.get(bot.botId)?.settings?.folder ?? null;
  const canEdit = removed === undefined && onEdit !== undefined && hasEditPage(state, bot);
  const themeLabel = theme === "device" ? t.theme.asDevice : t.theme[theme];
  const stateLabel = removed !== undefined ? t.removedBot.on(onDay(removed.removedAt, now)) : request ? since(request.openedAt, now) : situationText(bot);

  return (
    <aside
      className={onClose === undefined ? "panel" : "panel profile-over"}
      data-talk={colorOf(bot.look)}
      aria-label={t.bot.details(spokenName(bot))}
    >
      {onClose !== undefined && (
        <div className="top profile-top">
          <button ref={closeRef} type="button" className="round glass" aria-label={t.profile.close} onClick={onClose}>
            <Icon name="close" size={20} stroke={1.8} />
          </button>
        </div>
      )}
      <div className="profile-center">
        <div className="panel-bot">
          <span className="profile-face" data-profile-face={bot.botId}>
            <Avatar bot={bot} size={80} />
          </span>
          <Said as={onClose === undefined ? "h2" : "h1"} className="profile-role wraps">
            {calledBy(bot)}
          </Said>
          {bot.job !== undefined && (
            <Said as="p" className="profile-name fb-text-hint">
              {bot.name}
            </Said>
          )}
          {bot.role !== "" && (
            <Said as="p" className="profile-about fb-text-hint">
              {bot.role}
            </Said>
          )}
          {canEdit && (
            <button type="button" className="pill profile-edit" onClick={() => onEdit(bot)}>
              <Icon name="pencil" size={17} stroke={1.8} />
              <span>{t.editBot.open(isolate(bot.name))}</span>
            </button>
          )}
        </div>

        <div className="box">
          {folder !== null && <FactRow icon="folder" label={t.profile.folder} value={<FolderTrail path={folder} />} />}
          <FactRow icon="bots" label={t.profile.state} value={stateLabel} />
          {removed === undefined && <FactRow icon="star" label={t.profile.favorite} value={bot.pinned ? t.profile.yes : t.profile.no} />}
        </div>

        {onLook !== undefined && (
          <div className="box">
            <button type="button" className="profile-row" onClick={onLook}>
              <Icon name="settings" size={19} stroke={1.75} />
              <span className="profile-row-label">{t.settings.look}</span>
              <span className="profile-row-value fb-text-hint ellipsis">{themeLabel}</span>
              <Icon name="chevronRight" size={15} stroke={2} className="profile-row-arrow" />
            </button>
          </div>
        )}

        {request && (
          <Section name={t.bot.request}>
            <div className="box">
              <Item title={inFull(request.summary)}>
                {since(request.openedAt, now)}
                {read && (
                  <>
                    <br />
                    {t.request.machine(isolate(displayName(read.request.machine)))}
                  </>
                )}
              </Item>
            </div>
          </Section>
        )}
        {answers.length > 0 && (
          <Section name={t.bot.answers}>
            <div className="box">
              {answers.map(([answer, does]) => (
                <Item key={answer} title={answer}>
                  {does}
                </Item>
              ))}
            </div>
          </Section>
        )}
        {channels.length > 0 && (
          <Section name={t.bot.channels}>
            <ul className="box">
              {channels.map((c) => (
                <li key={c.channelId}>
                  <button type="button" className="panel-row" onClick={() => onOpen(c.channelId)}>
                    <ChannelFaces state={state} channel={c} />
                    <Said className="fb-text-hint-strong ellipsis">{channelName(state, c)}</Said>
                  </button>
                </li>
              ))}
            </ul>
          </Section>
        )}
      </div>
    </aside>
  );
}

function FactRow({ icon, label, value }: { icon: IconName; label: string; value: ReactNode }) {
  return (
    <div className="profile-row">
      <Icon name={icon} size={19} stroke={1.75} />
      <span className="profile-row-label">{label}</span>
      <span className="profile-row-value fb-text-hint wraps">{value}</span>
    </div>
  );
}

function Item({ title, children }: { title: string; children: ReactNode }) {
  return (
    <div className="panel-item">
      <Said as="p" className="fb-text-hint-strong">
        {title}
      </Said>
      <Said as="p" className="quiet fb-text-hint">
        {children}
      </Said>
    </div>
  );
}

/** Each answer the letter offers, and what the bot does with it. The options of a question say it themselves. */
function whatAnswersDo(read: NonNullable<ReturnType<typeof readOf>>): [answer: string, does: string][] {
  const { approvals, refusals } = offeredAnswers(read.request);
  const only = onlyQuestion(read);
  return [
    ...(only === undefined
      ? approvals.map((a): [string, string] => [t.request.approve[a], t.request.does[a]])
      : only.options.filter((o) => o.description !== "").map((o): [string, string] => [inFull(o.label), inFull(o.description)])),
    ...refusals.map((r): [string, string] => [t.request.refuse[r], t.request.does[r]]),
  ];
}

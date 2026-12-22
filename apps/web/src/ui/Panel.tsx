// The third column: who is in the open conversation, and what the request that waits involves. The
// answers themselves stay in the letter.
import type { Bot, Channel, ChannelId } from "@foldbots/client-contract";
import { useId, type ReactNode } from "react";
import { botById, offeredAnswers, type ClientState } from "../core/model.ts";
import { t } from "../i18n/index.ts";
import { Avatar } from "./Avatar.tsx";
import { ChannelFaces } from "./ChannelFaces.tsx";
import { channelName, channelOfBot, directBot } from "./channels.ts";
import { colorOf } from "./face.ts";
import { onlyQuestion, readOf } from "./Letter.tsx";
import { Sign } from "./Sign.tsx";
import { BotName, Said, displayName, inFull, isolate, spokenName } from "./text.tsx";
import { since, useNow } from "./time.ts";
import { activityText } from "./words.ts";

export interface PanelProps {
  state: ClientState;
  channel: Channel;
  onOpen: (channelId: ChannelId) => void;
}

export function Panel({ state, channel, onOpen }: PanelProps) {
  const bot = directBot(state, channel);
  if (bot) return <AboutBot state={state} channel={channel} bot={bot} onOpen={onOpen} />;
  return (
    <aside className="panel" data-talk="channel" aria-label={t.bot.details(channelName(state, channel))}>
      <Section name={t.channel.here}>
        <ul>
          {channel.botIds.map((botId) => {
            const member = botById(state, botId);
            return member && <Member key={botId} state={state} bot={member} onOpen={onOpen} />;
          })}
        </ul>
      </Section>
    </aside>
  );
}

function Section({ name, children }: { name: string; children: ReactNode }) {
  const id = useId();
  return (
    <section aria-labelledby={id}>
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
      <Avatar bot={bot} size={36} />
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

function AboutBot({ state, channel, bot, onOpen }: PanelProps & { bot: Bot }) {
  const now = useNow();
  const request = state.requests.find((r) => r.channelId === channel.channelId);
  const read = request && readOf(state, request.requestId);
  const channels = state.channels.filter((c) => c.channelId !== channel.channelId && c.botIds.includes(bot.botId) && directBot(state, c) === undefined);
  const answers = read === undefined ? [] : whatAnswersDo(read);
  return (
    <aside className="panel" data-talk={colorOf(bot.look)} aria-label={t.bot.details(spokenName(bot))}>
      <div className="panel-bot">
        <Avatar bot={bot} size={76} />
        {bot.role !== "" && (
          <Said as="p" className="fb-text-hint">
            {bot.role}
          </Said>
        )}
      </div>
      {request && (
        <Section name={t.bot.request}>
          <Item title={inFull(request.summary)}>
            {since(request.openedAt, now)}
            {read && (
              <>
                <br />
                {t.request.machine(isolate(displayName(read.request.machine)))}
              </>
            )}
          </Item>
        </Section>
      )}
      {answers.length > 0 && (
        <Section name={t.bot.answers}>
          {answers.map(([answer, does]) => (
            <Item key={answer} title={answer}>
              {does}
            </Item>
          ))}
        </Section>
      )}
      {channels.length > 0 && (
        <Section name={t.bot.channels}>
          <ul>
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
    </aside>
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

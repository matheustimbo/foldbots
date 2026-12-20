// The kinds a decoded envelope holds, as one line. Mirrors label.rs in crates/client-contract:
// every union tag and enum value on the way down, with `?` in front of an unknown one.
//
// Every switch is exhaustive and ends in `exhaustive`, so a new kind in the contract stops this
// file from compiling. `client-contract-check` proves it by compiling it against a grown schema.

import {
  BotId,
  ChannelId,
  type Author,
  type CommandEnvelope,
  type Decision,
  type EventEnvelope,
  type SuspendReason,
  type TaskState,
} from "../src/index.ts";

const exhaustive = (value: never): never => {
  throw new Error(`unhandled ${JSON.stringify(value)}`);
};

const unknown = (raw: Readonly<Record<string, unknown>>, tag: string): string => `?${String(raw[tag] ?? "")}`;

export function describeCommand(envelope: CommandEnvelope): string {
  const command = envelope.command;
  switch (command.type) {
    case "postMessage":
      return "postMessage";
    case "answerAuthorization":
      return `answerAuthorization ${decision(command.decision)}`;
    case "renameBot":
      return "renameBot";
    case "$unknown":
      return unknown(command.raw, "type");
    default:
      return exhaustive(command);
  }
}

export function describeEvent(envelope: EventEnvelope): string {
  const event = envelope.event;
  switch (event.type) {
    case "messageAdded":
      return `messageAdded ${author(event.author)}`;
    case "messageDelta":
      return "messageDelta";
    case "taskStateChanged":
      return `taskStateChanged ${taskState(event.state)}`;
    case "authorizationPending":
      return "authorizationPending";
    case "$unknown":
      return unknown(event.raw, "type");
    default:
      return exhaustive(event);
  }
}

function author(value: Author): string {
  switch (value.kind) {
    case "person":
    case "bot":
      return value.kind;
    case "$unknown":
      return unknown(value.raw, "kind");
    default:
      return exhaustive(value);
  }
}

function taskState(state: TaskState): string {
  switch (state.state) {
    case "waiting":
    case "running":
    case "finished":
      return state.state;
    case "suspended":
      return `suspended ${reason(state.reason)}`;
    case "$unknown":
      return unknown(state.raw, "state");
    default:
      return exhaustive(state);
  }
}

function decision(value: Decision): string {
  if (typeof value !== "string") return `?${value.raw}`;
  switch (value) {
    case "approve":
    case "deny":
      return value;
    default:
      return exhaustive(value);
  }
}

function reason(value: SuspendReason): string {
  if (typeof value !== "string") return `?${value.raw}`;
  switch (value) {
    case "awaitingAuthorization":
    case "rateLimited":
    case "serverOffline":
      return value;
    default:
      return exhaustive(value);
  }
}

// Ids are distinct types. Each `@ts-expect-error` fails the build if its line compiles.
export function idsAreDistinct(rename: (bot: BotId) => void): void {
  rename(BotId("bot_1"));
  // @ts-expect-error a ChannelId is not a BotId
  rename(ChannelId("ch_1"));
  // @ts-expect-error a plain string is not a BotId
  rename("bot_1");
}

// Where the page is. It lives in the URL hash, so the device's back and a reload both work, and no address ever holds
// what a link does. A place above another one is its parent: going back leads there.
import { useSyncExternalStore } from "react";
import { ChannelId } from "@foldbots/client-contract";

export type Route = { readonly at: "talk"; readonly channelId: ChannelId } | { readonly at: keyof typeof HASHES };

export const HOME: Route = { at: "home" };
export const SETTINGS: Route = { at: "settings" };
export const DEVICES: Route = { at: "devices" };
export const ADD_DEVICE: Route = { at: "addDevice" };
export const UPDATE: Route = { at: "update" };
export const NEW_BOT: Route = { at: "newBot" };
export const BOT_FACE: Route = { at: "botFace" };
export const BOT_FOLDER: Route = { at: "botFolder" };
export const NOT_MINE: Route = { at: "notMine" };

const HASHES = {
  home: "#/",
  settings: "#/ajustes",
  devices: "#/ajustes/aparelhos",
  addDevice: "#/ajustes/aparelhos/adicionar",
  update: "#/ajustes/atualizacao",
  newBot: "#/novo-bot",
  botFace: "#/novo-bot/rosto",
  botFolder: "#/novo-bot/pasta",
  notMine: "#/pasta-sua",
} as const;
const PARENTS = { talk: HOME, home: HOME, settings: HOME, devices: SETTINGS, addDevice: DEVICES, update: SETTINGS, newBot: HOME, botFace: NEW_BOT, botFolder: NEW_BOT, notMine: HOME } as const;

const hashOf = (route: Route): string => (route.at === "talk" ? `#/c/${encodeURIComponent(route.channelId)}` : HASHES[route.at]);

function routeOf(hash: string): Route {
  const talk = /^#\/c\/(.+)$/.exec(hash)?.[1];
  if (talk !== undefined) return { at: "talk", channelId: ChannelId(decodeURIComponent(talk)) };
  return [SETTINGS, DEVICES, ADD_DEVICE, UPDATE, NEW_BOT, BOT_FACE, BOT_FOLDER, NOT_MINE].find((route) => hashOf(route) === hash) ?? HOME;
}

export const isSettings = ({ at }: Route): boolean => at === "settings" || at === "devices" || at === "addDevice" || at === "update";

/** The page that makes a bot, and what opens over it. */
export const isMaking = ({ at }: Route): boolean => at === "newBot" || at === "botFace" || at === "botFolder";

const subscribe = (notify: () => void) => {
  window.addEventListener("hashchange", notify);
  window.addEventListener("popstate", notify);
  return () => {
    window.removeEventListener("hashchange", notify);
    window.removeEventListener("popstate", notify);
  };
};

/** Where the page is now, for what happens outside a render. */
export const routeNow = (): Route => routeOf(window.location.hash);

export function useRoute(): Route {
  const hash = useSyncExternalStore(subscribe, () => window.location.hash);
  return routeOf(hash);
}

/** What a history entry holds: the hash of the entry before it, when the app went from there. */
const cameFrom = () => window.history.state as unknown;

function moved() {
  window.dispatchEvent(new PopStateEvent("popstate", { state: cameFrom() }));
}

/** On a phone a place is a step, which the device's back undoes. Beside the list it is not: `beside` takes the entry's own place. */
export function goTo(route: Route, beside: boolean) {
  if (beside) window.history.replaceState(cameFrom(), "", hashOf(route));
  else window.history.pushState(hashOf(routeOf(window.location.hash)), "", hashOf(route));
  moved();
}

/** Back to the place above: by the browser's own back when that is the entry before this one. */
export function goUp() {
  const parent = hashOf(PARENTS[routeOf(window.location.hash).at]);
  if (cameFrom() === parent) {
    window.history.back();
    return;
  }
  window.history.replaceState(cameFrom(), "", parent);
  moved();
}

/** The address names nothing of the space any more. */
export function leaveAll() {
  if (window.location.hash !== "") window.history.replaceState(null, "", HASHES.home);
}

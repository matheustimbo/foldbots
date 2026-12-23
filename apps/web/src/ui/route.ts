// Where the page is. It lives in the URL hash, so the device's back and a reload both work, and no address ever holds
// what a link does. A place above another one is its parent: going back leads there.
import { useSyncExternalStore } from "react";
import { ChannelId } from "@foldbots/client-contract";

export type Route = { readonly at: "talk" | "editChannel"; readonly channelId: ChannelId } | { readonly at: keyof typeof HASHES };

export const HOME: Route = { at: "home" };
export const SETTINGS: Route = { at: "settings" };
export const DEVICES: Route = { at: "devices" };
export const ADD_DEVICE: Route = { at: "addDevice" };
export const UPDATE: Route = { at: "update" };
export const NEW_BOT: Route = { at: "newBot" };
export const BOT_FACE: Route = { at: "botFace" };
export const BOT_FOLDER: Route = { at: "botFolder" };
export const NOT_MINE: Route = { at: "notMine" };
export const LOOK: Route = { at: "look" };
export const NEW_CHANNEL: Route = { at: "newChannel" };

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
  look: "#/ajustes/aparencia",
  newChannel: "#/novo-canal",
} as const;
const PARENTS = { talk: HOME, home: HOME, settings: HOME, devices: SETTINGS, addDevice: DEVICES, update: SETTINGS, newBot: HOME, botFace: NEW_BOT, botFolder: NEW_BOT, notMine: HOME, look: SETTINGS, newChannel: HOME } as const;
/** The page that changes a channel is over its conversation. */
const parentOf = (route: Route): Route => (route.at === "editChannel" ? { at: "talk", channelId: route.channelId } : PARENTS[route.at]);

const EDIT = "/editar";
function hashOf(route: Route): string {
  if (route.at !== "talk" && route.at !== "editChannel") return HASHES[route.at];
  return `#/c/${encodeURIComponent(route.channelId)}${route.at === "editChannel" ? EDIT : ""}`;
}

function routeOf(hash: string): Route {
  // An id is written with no slash of its own.
  const [, id, edit] = /^#\/c\/(.+?)(\/editar)?$/.exec(hash) ?? [];
  if (id !== undefined) return { at: edit === undefined ? "talk" : "editChannel", channelId: ChannelId(decodeURIComponent(id)) };
  return [SETTINGS, DEVICES, ADD_DEVICE, UPDATE, NEW_BOT, BOT_FACE, BOT_FOLDER, NOT_MINE, LOOK, NEW_CHANNEL].find((route) => hashOf(route) === hash) ?? HOME;
}

export const isSettings = ({ at }: Route): boolean => at === "settings" || at === "devices" || at === "addDevice" || at === "update" || at === "look";

/** The page of a channel: of a new one, or of one that is there. */
export const isChannelPage = ({ at }: Route): boolean => at === "newChannel" || at === "editChannel";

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

/** Back to the place above, or to the list that the page of a channel was opened from. */
export function goUp() {
  if (routeNow().at === "editChannel" && cameFrom() === HASHES.home) window.history.back();
  else goToAbove();
}

/** To the place above: by the browser's own back when that is the entry before this one. */
export function goToAbove() {
  const parent = hashOf(parentOf(routeNow()));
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

// The shell. A phone shows the home, the settings or one page over them. From 600 px the list and what it opens
// stand side by side, from 840 the list holds its fixed column, and from 1200 a third column says who the owner talks
// to. Where the page is lives in the URL hash (route.ts).
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, useSyncExternalStore, type KeyboardEvent, type ReactNode } from "react";
import type { Bot, ChannelId, ClientId } from "@foldbots/client-contract";
import { canMakeBots } from "../core/bots.ts";
import { canMakeChannels, editable } from "../core/channels.ts";
import { editedOf, hasEditPage, isAtWork, mayPause, removedIn } from "../core/edit-bot.ts";
import { newcomers, offers, type ClientState } from "../core/model.ts";
import { noticeQueue, type HeldNotice } from "../core/notices.ts";
import { canUpdate, isChanging, updateView } from "../core/update.ts";
import { t } from "../i18n/index.ts";
import { AddDevice } from "./AddDevice.tsx";
import { Avatar } from "./Avatar.tsx";
import { Band, type BandKind } from "./Band.tsx";
import { BotFace } from "./BotFace.tsx";
import { BotFolder } from "./BotFolder.tsx";
import { useChannelPages } from "./channel-page.ts";
import { ChannelPage } from "./ChannelPage.tsx";
import { channelOfBot, directBot, talkIn } from "./channels.ts";
import { useClient, useClientPart, useClientState } from "./client-context.ts";
import { Confirm } from "./Confirm.tsx";
import { Conversation } from "./Conversation.tsx";
import { CreateButton, CreateMenu } from "./CreateMenu.tsx";
import { Devices } from "./Devices.tsx";
import { EditBot, type EditFold } from "./EditBot.tsx";
import { allowedEdit, homeRow, useEditingPage } from "./editing.ts";
import { EmptySide } from "./EmptySide.tsx";
import { EntryPage, NoContact } from "./EntryPage.tsx";
import { NoBotYet } from "./FirstBot.tsx";
import { groupsOf } from "./groups.ts";
import { Home, freshHome } from "./Home.tsx";
import { MemoryContext, hasUnsent, newMemory, type Memory } from "./memory.ts";
import { carryFace, currentFlightRect, expandFromRow, partHomeRows, resetAllMotion } from "./motion.ts";
import { Look } from "./Look.tsx";
import { useNewPage } from "./new-page.ts";
import { NewBot } from "./NewBot.tsx";
import { Notices, NoticesAloud, type FolderNotices } from "./Notices.tsx";
import { NotMine } from "./NotMine.tsx";
import { Panel } from "./Panel.tsx";
import { ActionsMenu, NewRequest, PlacesDrawer, type OpenPlace } from "./Places.tsx";
import { useStateReactions } from "./reactions.ts";
import { reloadPage } from "./reload.ts";
import {
  ADD_DEVICE,
  BOT_FACE,
  BOT_FOLDER,
  DEVICES,
  HOME,
  NEW_BOT,
  NEW_CHANNEL,
  LOOK,
  NOT_MINE,
  SETTINGS,
  UPDATE,
  aboveRoute,
  goTo,
  goUp,
  isChannelPage,
  isEditing,
  isMaking,
  isSettings,
  leaveAll,
  routeNow,
  useRoute,
  type Route,
} from "./route.ts";
import { RowMenu, type RowAction } from "./RowMenu.tsx";
import { Settings } from "./Settings.tsx";
import { BotName, displayName, forDisplay, isolate, spokenName } from "./text.tsx";
import { TOAST_MS, ToastContext, useToast, type Say } from "./toast.ts";
import { Update, useVersionDates } from "./Update.tsx";
import { useUpdateNews } from "./update-news.ts";
import { closedText } from "./words.ts";

/** The least width of each layout after the phone's, as in app.css. */
const HALVES = "(min-width: 600px)";
const SIDE = "(min-width: 840px)";
const THREE = "(min-width: 1200px)";

function useMedia(query: string): boolean {
  const subscribe = useCallback(
    (notify: () => void) => {
      const media = window.matchMedia(query);
      media.addEventListener("change", notify);
      return () => media.removeEventListener("change", notify);
    },
    [query],
  );
  return useSyncExternalStore(subscribe, () => window.matchMedia(query).matches);
}

function Splash({ text, reload = false }: { text: string; reload?: boolean }) {
  return (
    <main className="splash">
      <div>
        <p className="fb-text-body" role="status">
          {text}
        </p>
        {/* Nothing was read or written yet: there is nothing to lose. */}
        {reload && (
          <button type="button" className="link fb-text-hint-strong" onClick={reloadPage}>
            {t.app.reload}
          </button>
        )}
      </div>
    </main>
  );
}

/** An installation that does not say where its service is. */
export const NoAddress = () => <Splash text={t.app.noAddress} />;

/** Until the browser gives the key that the client needs. */
export const Starting = () => <Splash text={t.app.connecting} />;

export function App() {
  const isOut = useClientPart((s) => s.entry?.step === "refused");
  const [toast, setToast] = useState<{ readonly text: string; readonly ms: number } | null>(null);
  const say = useCallback<Say>((text, ms = TOAST_MS) => setToast({ text, ms }), []);
  useEffect(() => {
    if (toast === null) return;
    const timer = setTimeout(() => setToast(null), toast.ms);
    return () => clearTimeout(timer);
  }, [toast]);
  // A device that is out shows nothing of the space, not even in passing.
  if (isOut && toast !== null) setToast(null);
  return (
    <ToastContext value={say}>
      <Screen />
      <p className={toast === null ? "visually-hidden" : "toast fb-text-hint-strong"} role="status">
        {toast?.text}
      </p>
    </ToastContext>
  );
}

function Screen() {
  const entry = useClientPart((s) => s.entry);
  const status = useClientPart((s) => s.status);
  const closed = useClientPart((s) => s.closed);
  const hasSpace = useClientPart((s) => s.space !== null);
  const say = useToast();
  const isOut = entry?.step === "refused";
  useEffect(() => {
    if (isOut) leaveAll();
  }, [isOut]);
  /** What this device is called, from when it got in until the space is there to say so over. */
  const called = useRef<string | null>(null);
  useEffect(() => {
    if (entry?.step === "paired") called.current = entry.name;
    if (!hasSpace || called.current === null) return;
    say(t.entry.paired(isolate(displayName(called.current))));
    called.current = null;
  }, [entry, hasSpace, say]);
  if (entry !== null && entry.step !== "paired") return <EntryPage entry={entry} />;
  if (hasSpace) return <Space />;
  if (status === "outdated") return <Splash text={t.app.outdated} reload />;
  const why = closedText(closed);
  if (why !== null) return <Splash text={why} />;
  if (entry !== null) return <EntryPage entry={{ step: "pairing", name: entry.name }} />;
  return status === "offline" ? <NoContact /> : <Starting />;
}

/** Where the page can be with what this service has: an address may ask for what an older one does not. */
function allowed(state: ClientState, asked: Route, notices: FolderNotices | undefined): Route {
  if (asked.at === "update") return canUpdate(state) ? asked : SETTINGS;
  if ((asked.at === "devices" || asked.at === "addDevice") && state.devices === null) return SETTINGS;
  if (isMaking(asked) && !canMakeBots(state)) return HOME;
  // A bot that is being made stays as it was asked for.
  if (isMaking(asked) && state.making?.status === "sending") return NEW_BOT;
  if (asked.at === "botFolder" && !offers(state, "existingFolders")) return NEW_BOT;
  if (asked.at === "notMine" && notices === undefined) return HOME;
  if (isEditing(asked)) return allowedEdit(state, asked);
  if (asked.at === "newChannel" && !canMakeChannels(state)) return HOME;
  if (asked.at === "editChannel" && editable(state, asked.channelId) === undefined) return HOME;
  return asked;
}

/** The page that makes a bot opens on what was filled in, keeps it when the owner leaves, and goes to the bot once it is there. */
function useMakingPage(state: ClientState, on: boolean, memory: Memory) {
  const client = useClient();
  const say = useToast();
  const { making } = state;
  const isOver = making?.status === "made";
  const hasDraft = state.draft !== null;
  const wasOn = useRef(false);
  useEffect(() => {
    if (on === wasOn.current) return;
    wasOn.current = on;
    const { draft, making: now } = client.getState();
    if (on) {
      if (draft?.touched === true && now === null) say(t.newBot.resumed);
    } else if (now?.status === "sending") client.leaveDraft();
    else if (client.leaveDraft()) say(t.newBot.kept);
  }, [client, on, say]);
  useEffect(() => {
    if (on && !hasDraft && !isOver) client.openDraft();
  }, [client, on, hasDraft, isOver]);
  const isThere = making?.status === "made" && state.channels.some((c) => c.channelId === making.channelId);
  useEffect(() => {
    if (making?.status !== "made" || (on && !isThere)) return;
    if (making.folder !== null) memory.arrived.set(making.botId, making.folder);
    if (isMaking(routeNow())) {
      if (making.command.folder.kind === "use" && (client.getState().devices?.length ?? 0) > 1) say(t.newBot.othersAreTold);
      goTo({ at: "talk", channelId: making.channelId }, true); // back goes to the list, and not to a page for one more
    }
    client.leaveMade();
  }, [client, on, making, isThere, memory, say]);
}

/**
 * The page of what to do about a bot that the owner did not put in a folder, and how it ends: the notices leave every
 * device, which only the service can say. Until it does, the page stays on them, and it stays when they do.
 */
function useNotMine(state: ClientState, first: FolderNotices | undefined) {
  const client = useClient();
  const say = useToast();
  const words = t.folderNotice.page;
  /** What the service was last asked to dismiss, and whether the owner still has to hear what came of it. */
  const [asked, setAsked] = useState<FolderNotices | null>(null);
  const isToTell = useRef(false);
  const ids = new Set(asked?.held.map((h) => h.notice.noticeId));
  const solving = [...state.pending.values()].some((c) => c.type === "noticeBots" && c.notices.some((n) => ids.has(n.noticeId)));
  const isRefused = [...ids].some((id) => state.noticesRefused.has(id));
  useEffect(() => {
    if (asked === null || solving || !isToTell.current) return;
    isToTell.current = false;
    say(isRefused ? words.refused : words.dismissed);
    if (!isRefused && routeNow().at === "notMine") goUp();
  }, [asked, solving, isRefused, say, words]);
  const solve = (held: readonly HeldNotice[]) => {
    if (solving || first === undefined) return;
    if (client.getState().status !== "live") {
      say(words.noContact);
      return;
    }
    client.noticeBots(held);
    isToTell.current = true;
    setAsked(first);
  };
  return { notices: solving && asked !== null ? asked : first, solving, solve };
}

/** What the row of updates says in the settings, where the service updates from here. */
function updateRow(state: ClientState, running: string): { readonly says: string; readonly fresh: boolean } | null {
  const { now } = state.update;
  if (now === null || !canUpdate(state)) return null;
  const { row, version } = t.update;
  const { phase, offer } = now;
  if (phase === "idle" || phase === "looking") return { says: version(running), fresh: offer !== undefined };
  if (phase === "changing") return { says: row.changing, fresh: false };
  const is = updateView(state.update, false)?.is;
  return { says: is === "leaving" ? row.leaving : is === "preparing" ? row.preparing : row.underWay, fresh: false };
}

/** The space, and all that the page remembers of it: that goes with this when the device is shut out. */
function Space() {
  const client = useClient();
  const say = useToast();
  const raw = useClientState();
  const state = useMemo(() => forDisplay(raw, t.bot.unnamed, t.devices.unnamed), [raw]);
  useStateReactions(raw);
  const beside = useMedia(HALVES);
  const side = useMedia(SIDE);
  const three = useMedia(THREE);
  const asked = useRoute();
  const firstNotice = useMemo(() => noticeQueue(state, newcomers(state)).find((n) => n.kind === "folder"), [state]);
  const notMine = useNotMine(state, firstNotice);
  const route = allowed(state, asked, notMine.notices);
  const [home, setHome] = useState(freshHome);
  const [memory] = useState(newMemory);
  const [openDevice, setOpenDevice] = useState<ClientId | null>(null);
  /** The plus button, while its menu is open. */
  const [menuOf, setMenuOf] = useState<HTMLElement | null>(null);
  /** The navigation drawer opener, while open. */
  const [drawerFrom, setDrawerFrom] = useState<HTMLElement | null>(null);
  /** The actions menu opener, while open. */
  const [actionsFrom, setActionsFrom] = useState<HTMLElement | null>(null);
  /** The conversation whose row has its menu open. */
  const [rowMenu, setRowMenu] = useState<ChannelId | null>(null);
  /** The row that is open on the page that edits a bot. */
  const [fold, setFold] = useState<EditFold | null>(null);
  const [parting, setParting] = useState<Animation | null>(null);
  const [previewHome, setPreviewHome] = useState(false);
  const appRef = useRef<HTMLDivElement>(null);
  const sideRef = useRef<HTMLElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);
  const pendingOpen = useRef<{ readonly channelId: ChannelId; readonly source: DOMRect; readonly original: HTMLElement | null; readonly face: DOMRect | null } | null>(null);
  const openedPin = useRef<ChannelId | null>(null);
  const pendingReturn = useRef<{ readonly channelId: ChannelId; readonly face: DOMRect } | null>(null);

  useMakingPage(state, isMaking(route), memory);
  useEditingPage(state, asked, route);
  useChannelPages(state, route, memory);
  const { running } = useVersionDates(state);
  useUpdateNews(state, route.at === "update", running);
  const waitsForText = useNewPage(raw, memory);
  const changing = isChanging(state);
  // On the page of updates the card says how the change goes. That the owner's text holds the new page back it does not.
  const band: BandKind | null = waitsForText ? "back" : !changing || route.at === "update" ? null : state.update.late ? "late" : "changing";
  /** Where the page was before. The settings give the focus back to the row of what was open, whatever led back. */
  const [[here, last], setHere] = useState<readonly [Route, Route | null]>([route, null]);
  if (here.at !== route.at || (isEditing(here) && isEditing(route) && here.botId !== route.botId)) {
    setHere([route, here]);
    // A menu or drawer belongs to the page that opened it: leaving that page closes it.
    setMenuOf(null);
    setDrawerFrom(null);
    setActionsFrom(null);
    setRowMenu(null);
  }
  const [at, before] = [here.at, last?.at ?? null];
  // The page of a channel that was removed goes, and the focus with it.
  useEffect(() => {
    if (at === "home" && (before === "editChannel" || before === "newChannel") && document.activeElement === document.body) {
      document.querySelector<HTMLElement>(".home h1[tabindex], .home [type=search]")?.focus({ preventScroll: true });
    }
  }, [at, before]);
  useEffect(() => client.holdsUnsent(() => hasUnsent(memory, client)), [client, memory]);
  useEffect(
    () =>
      client.subscribe(() => {
        // React holds the last field in focus until the focus leaves it, and through it all that was on screen.
        if (client.getState().space === null && document.activeElement instanceof HTMLElement) document.activeElement.blur();
      }),
    [client],
  );
  // Reset any in-flight Motion+ transitions when layout breakpoints or reduced-motion preference change.
  useEffect(() => {
    pendingOpen.current = null;
    pendingReturn.current = null;
    resetAllMotion(appRef.current);
  }, [beside, side, three]);
  // Detached elements no longer report their animations. Cancel them while the space is still mounted.
  useLayoutEffect(() => {
    const root = appRef.current;
    const media = window.matchMedia("(prefers-reduced-motion: reduce)");
    const onChange = () => {
      pendingOpen.current = null;
      pendingReturn.current = null;
      resetAllMotion(appRef.current);
    };
    media.addEventListener("change", onChange);
    return () => {
      media.removeEventListener("change", onChange);
      resetAllMotion(root);
    };
  }, []);

  const noLink = route.at === "addDevice" && state.link === null;
  useEffect(() => {
    if (route.at !== "addDevice") client.leaveLink();
    // The page was loaded again there, or the owner went back to it: a link is made only when they ask.
    else if (noLink) goUp();
  }, [client, route.at, noLink]);

  const closed = closedText(state.closed);
  const channel = route.at === "talk" ? talkIn(state, route.channelId) : undefined;
  const openChannelId = channel?.channelId ?? null;

  useLayoutEffect(() => {
    if (route.at === "talk" && openChannelId !== null && pendingOpen.current?.channelId === openChannelId) {
      const entry = pendingOpen.current;
      pendingOpen.current = null;
      expandFromRow(appRef.current, sideRef.current, entry.source);
      const dest = sideRef.current?.querySelector<HTMLElement>(".conversation-header .conversation-face") ?? null;
      carryFace(appRef.current, entry.face, dest, [entry.original, dest], 380);
    } else if (route.at === "home" && pendingReturn.current !== null) {
      const ret = pendingReturn.current;
      pendingReturn.current = null;
      const row = homeRow(ret.channelId)?.querySelector<HTMLElement>(".row-face");
      const pin = [...document.querySelectorAll<HTMLElement>(".home [data-pin]")]
        .find((el) => el.dataset.pin === ret.channelId)?.querySelector<HTMLElement>(".pin-face");
      const choices = openedPin.current === ret.channelId ? [pin, row] : [row, pin];
      const dest = choices.find((el) => {
        const box = el?.getBoundingClientRect();
        return box && box.width > 0 && box.bottom > 76 && box.top < window.innerHeight - 94;
      }) ?? null;
      openedPin.current = null;
      carryFace(appRef.current, ret.face, dest, [dest], 340);
    }
  }, [route.at, openChannelId]);

  const favorites = useMemo(
    () =>
      state.bots
        .filter((bot) => bot.pinned)
        .flatMap((bot) => {
          const ch = channelOfBot(state, bot.botId);
          return ch === undefined ? [] : [{ bot, channelId: ch.channelId }];
        }),
    [state],
  );

  // While the version changes, the band says why there is no connection, between two tries and during each.
  const banner = state.status !== "live" && !(changing && closed === null) && (
    <div className="notice connection-banner fb-text-hint">
      <span role="status">{state.status === "outdated" ? t.app.outdated : (closed ?? t.app.reconnecting)}</span>
      {/* What was written and not sent lives in the page. */}
      {state.status === "outdated" && (
        <Confirm className="link fb-text-hint-strong" of="page" says={t.app.reload} does={t.confirm.reloadDoes} loses={() => hasUnsent(memory, client)} onConfirm={reloadPage} />
      )}
    </div>
  );
  const go = (to: Route) => goTo(to, beside);
  const openTalk = (channelId: ChannelId, sourceEl?: HTMLElement | null) => {
    openedPin.current = sourceEl?.dataset.pin === channelId ? channelId : null;
    if (sourceEl != null) {
      const faceEl = sourceEl.querySelector<HTMLElement>(".row-face, .pin-face");
      if (!beside) {
        const sourceRect = sourceEl.getBoundingClientRect();
        const faceRect = currentFlightRect() ?? (faceEl !== null ? faceEl.getBoundingClientRect() : null);
        const leaving = partHomeRows(appRef.current?.querySelector<HTMLElement>(".home .list") ?? null, sourceRect, false, null);
        if (leaving) {
          setParting(leaving);
          const finish = () => setParting((current) => current === leaving ? null : current);
          void leaving.finished.then(finish, finish);
        }
        pendingOpen.current = { channelId, source: sourceRect, original: faceEl, face: faceRect };
      } else {
        partHomeRows(null, null, true, faceEl);
      }
    }
    go({ at: "talk", channelId });
  };
  const backFromTalk = () => {
    if (!beside && channel !== undefined) {
      const faceEl = appRef.current?.querySelector<HTMLElement>(".conversation-header .conversation-face");
      const faceRect = currentFlightRect() ?? (faceEl != null ? faceEl.getBoundingClientRect() : null);
      if (faceRect !== null && faceRect.width > 0) pendingReturn.current = { channelId: channel.channelId, face: faceRect };
    }
    goUp();
  };
  const goToPlace = (place: OpenPlace) => {
    if (place === "bots") {
      if (route.at === "settings") goUp();
      else if (isSettings(route)) go(HOME);
      return;
    }
    if (route.at === "settings") return;
    // The home comes back where it was, and with the focus where the owner put it.
    setHome({ ...home, scroll: document.querySelector(".home .list")?.scrollTop ?? 0, from: null });
    go(SETTINGS);
  };
  const leaveHome = (from: ChannelId, to: Route) => {
    setHome({ ...home, scroll: document.querySelector(".home .list")?.scrollTop ?? 0, from });
    go(to);
  };
  const toDevices = (open: ClientId | null) => {
    setOpenDevice(open);
    go(DEVICES);
  };
  const strip = <Notices state={state} onUnknown={toDevices} onNotMine={() => go(NOT_MINE)} onUpdate={() => go(UPDATE)} />;
  const makes = canMakeBots(state);
  const makesChannels = canMakeChannels(state);
  const hasMenu = makes || makesChannels;
  const noBotYet = makes && state.bots.length + state.channels.length === 0;
  const plus = hasMenu ? <CreateButton menu={!noBotYet} onOpen={(from) => (noBotYet ? go(NEW_BOT) : setMenuOf(from))} /> : <NewRequest />;
  const firstCard = noBotYet && (
    <NoBotYet
      state={state}
      onMake={() => go(NEW_BOT)}
      onAgain={() => {
        if (client.dropDraft()) say(t.newBot.dropped);
      }}
    />
  );

  const { draft } = state;
  const editing = isEditing(route) ? route : null;
  const edit = editing && (state.edit?.botId === editing.botId ? state.edit : { botId: editing.botId, changes: {} });
  const edited = edit && editedOf(state, edit);
  const openEdit = (bot: Bot, back: ChannelId | null, open: EditFold | null) => {
    setFold(open);
    go({ at: "editBot", botId: bot.botId, back });
  };
  const lookAbove = route.at === "look" ? aboveRoute() : null;
  const lookFromOutside = lookAbove !== null && !isSettings(lookAbove);
  const inSettings = isSettings(route) && !lookFromOutside;
  const lookBackLabel =
    lookAbove?.at === "home" ? t.conversation.back : lookAbove?.at === "settings" ? t.devices.back : t.newBot.back;

  const behind = !beside && channel !== undefined && (previewHome || parting !== null);
  const page: ReactNode =
    channel !== undefined ? (
      <Conversation
        key={channel.channelId}
        state={state}
        channelId={channel.channelId}
        wide={beside}
        three={three}
        onBack={backFromTalk}
        onPreviewHome={setPreviewHome}
        onOpen={(channelId) => go({ at: "talk", channelId })}
        onLook={() => go(LOOK)}
        notice={!beside && banner}
        strip={!beside && strip}
        onEdit={(bot, folder) => openEdit(bot, channel.channelId, folder ? "folder" : null)}
        edited={last !== null && isEditing(last) && last.botId === directBot(state, channel)?.botId}
      />
    ) : editing?.at === "editFace" && edited !== null ? (
      <BotFace
        key="editFace"
        bot={edited}
        paused={edited.bot.paused === true}
        onLook={(look) => client.changeEdit(() => ({ look }))}
        onBack={goUp}
        notice={!beside && banner}
      />
    ) : editing?.at === "editFolder" && edit !== null ? (
      <BotFolder
        key="editFolder"
        state={state}
        pick={edit.changes.folder ?? null}
        face={edited?.look}
        moves={{ botId: editing.botId, from: state.settings.get(editing.botId)?.settings?.folder ?? null }}
        onPick={(folder) => {
          client.changeEdit(() => ({ folder }));
          setFold("folder");
          goUp();
        }}
        onBack={goUp}
        notice={!beside && banner}
      />
    ) : editing !== null && edit !== null ? (
      <EditBot
        key={`editBot ${editing.botId}`}
        state={state}
        edit={edit}
        from={before === "editFace" || before === "editFolder" ? before : null}
        open={fold}
        onOpen={setFold}
        onBack={goUp}
        onFace={() => go({ ...editing, at: "editFace" })}
        onFolder={() => go({ ...editing, at: "editFolder" })}
        notice={!beside && banner}
      />
    ) : route.at === "devices" ? (
      <Devices
        key="devices"
        state={state}
        beside={beside}
        open={openDevice}
        onOpen={setOpenDevice}
        onBack={goUp}
        onAdd={() => {
          client.askForLink();
          go(ADD_DEVICE);
        }}
        notice={!beside && banner}
      />
    ) : route.at === "addDevice" ? (
      <AddDevice
        key="add"
        state={state}
        onBack={(open) => {
          setOpenDevice(open ?? null);
          goUp();
        }}
        notice={!beside && banner}
      />
    ) : route.at === "update" ? (
      <Update key="update" state={state} beside={beside} onBack={goUp} notice={!beside && banner} />
    ) : route.at === "newBot" || (isMaking(route) && draft === null) ? (
      <NewBot
        key="newBot"
        state={state}
        beside={beside}
        from={before === "botFace" || before === "botFolder" ? before : null}
        onBack={goUp}
        onFace={() => go(BOT_FACE)}
        onFolder={() => go(BOT_FOLDER)}
        notice={!beside && banner}
      />
    ) : route.at === "botFace" && draft !== null ? (
      <BotFace
        key="botFace"
        bot={draft}
        onLook={(look) => client.changeDraft((d) => ({ ...d, look }))}
        onBack={goUp}
        notice={!beside && banner}
      />
    ) : route.at === "botFolder" && draft !== null ? (
      <BotFolder
        key="botFolder"
        state={state}
        pick={draft.folder}
        face={draft.look}
        onPick={(folder) => {
          client.changeDraft((d) => ({ ...d, folder }));
          goUp();
        }}
        onBack={goUp}
        notice={!beside && banner}
      />
    ) : route.at === "notMine" && notMine.notices !== undefined ? (
      <NotMine
        key="notMine"
        state={state}
        notices={notMine.notices}
        solving={notMine.solving}
        onSolved={notMine.solve}
        onBack={goUp}
        onDevice={toDevices}
        onTalk={(channelId) => go({ at: "talk", channelId })}
        notice={!beside && banner}
      />
    ) : route.at === "look" ? (
      <Look key="look" back={lookBackLabel} onBack={beside && !lookFromOutside ? null : goUp} notice={!beside && banner} />
    ) : route.at === "newChannel" || route.at === "editChannel" ? (
      <ChannelPage
        key={route.at === "editChannel" ? `edit ${route.channelId}` : "newChannel"}
        state={state}
        channelId={route.at === "editChannel" ? route.channelId : null}
        onBack={goUp}
        onNewBot={makes ? () => goTo(NEW_BOT, true) : null}
        notice={!beside && banner}
      />
    ) : null;

  const menuTalk = rowMenu === null ? undefined : talkIn(state, rowMenu);
  const menuBot = menuTalk && directBot(state, menuTalk);
  const actionsOf = (bot: Bot, channelId: ChannelId): readonly RowAction[] => {
    const open: RowAction = { icon: "talk", name: t.rowMenu.open, onPress: () => leaveHome(channelId, { at: "talk", channelId }) };
    if (removedIn(state, channelId) !== undefined) return [open];
    const paused = bot.paused === true;
    const words = paused ? t.editBot.resume : t.editBot.pause;
    const back = !beside ? null : channel !== undefined ? channel.channelId : (editing?.back ?? null);
    return [
      open,
      ...(hasEditPage(state, bot)
        ? [
            {
              icon: "pencil",
              name: t.rowMenu.edit,
              onPress: () => {
                setFold(null);
                leaveHome(channelId, { at: "editBot", botId: bot.botId, back });
              },
            } as const,
          ]
        : []),
      ...(mayPause(state) ? [{ icon: paused ? "play" : "pause", name: words.name, says: !paused && isAtWork(bot) ? t.editBot.pause.atWork : "", stays: true, onPress: () => client.setPaused(bot.botId, !paused) } as const] : []),
    ];
  };

  /** Escape goes back, as far as it goes: beside the list, from a conversation first to the open row. What is open in a page closes before it. */
  const onKeyDown = (e: KeyboardEvent<HTMLElement>) => {
    if (e.key !== "Escape" || e.defaultPrevented) return;
    if (inSettings) {
      if ((route.at === "devices" || route.at === "update" || route.at === "look") && beside) go(HOME);
      else goUp();
      return;
    }
    if (lookFromOutside || isMaking(route) || isEditing(route) || isChannelPage(route) || route.at === "notMine") {
      goUp();
      return;
    }
    if (channel === undefined) return;
    const row = beside ? e.currentTarget.querySelector<HTMLElement>(".row[aria-current]") : null;
    if (row === null || row === document.activeElement) backFromTalk();
    else row.focus();
  };

  return (
    <MemoryContext value={memory}>
      <div className="with-band">
        <Band is={band} state={state} memory={memory} />
        <div ref={appRef} className="app" data-width={three ? "three" : side ? "side" : beside ? "halves" : "phone"} onKeyDown={onKeyDown}>
          {(beside || page === null || behind) && (
            <div key="home" className="home" inert={behind || undefined} role={beside ? undefined : "main"}>
              {inSettings ? (
                <Settings
                  key={route.at === "settings" ? "settings" : "beside"}
                  devices={state.devices?.length ?? null}
                  update={updateRow(state, running)}
                  open={route.at === "look" || route.at === "update" ? route.at : route.at === "settings" ? null : "devices"}
                  back={before === "devices" || before === "update" || before === "look" ? before : null}
                  onBack={() => go(HOME)}
                  onDevices={() => toDevices(null)}
                  onUpdate={() => go(UPDATE)}
                  onLook={() => go(LOOK)}
                  notice={banner}
                />
              ) : (
                <Home
                  state={state}
                  plus={plus}
                  openChannel={
                    !beside
                      ? null
                      : editing !== null
                        ? (channelOfBot(state, editing.botId)?.channelId ?? null)
                        : route.at === "talk" || route.at === "editChannel"
                          ? route.channelId
                          : null
                  }
                  memory={home}
                  onMemory={setHome}
                  onOpen={openTalk}
                  onMenu={setRowMenu}
                  onOpenDrawer={setDrawerFrom}
                  onOpenActions={setActionsFrom}
                  searchRef={searchRef}
                  notice={banner}
                  strip={strip}
                  empty={noBotYet && (beside ? <p className="none-waiting fb-text-hint">{state.hadBots === false ? t.newBot.first.noneYet : t.newBot.emptySpace.says}</p> : firstCard)}
                />
              )}
            </div>
          )}
          {/* The same element at every width: a device that opens or closes keeps the page and its text. */}
          {(beside || page !== null) && (
            <main ref={sideRef} key="side" className="side">
              {page ??
                (inSettings ? (
                  <section className="empty-side">
                    <p className="fb-text-empty-side">{t.settings.choose}</p>
                  </section>
                ) : noBotYet ? (
                  <section className="empty-side">{firstCard}</section>
                ) : (
                  <EmptySide state={state} size={side ? 52 : 42} onOpen={(channelId) => go({ at: "talk", channelId })} />
                ))}
            </main>
          )}
          {three && channel !== undefined && (
            <Panel
              key="panel"
              state={state}
              channel={channel}
              onOpen={(channelId) => go({ at: "talk", channelId })}
              onEdit={(bot) => openEdit(bot, channel.channelId, null)}
              onLook={() => go(LOOK)}
            />
          )}
          {rowMenu !== null && menuBot !== undefined && !inSettings && (beside || page === null) && (
            <RowMenu
              key={rowMenu}
              opener={() => homeRow(rowMenu)}
              label={spokenName(menuBot)}
              head={
                <>
                  <Avatar bot={menuBot} size={42} />
                  <BotName bot={menuBot} className="fb-text-strong ellipsis" />
                </>
              }
              actions={actionsOf(menuBot, rowMenu)}
              onClose={() => setRowMenu(null)}
            />
          )}
          {menuOf !== null && hasMenu && (
            <CreateMenu
              from={menuOf}
              onClose={() => setMenuOf(null)}
              onBot={
                makes
                  ? () => {
                      setMenuOf(null);
                      go(NEW_BOT);
                    }
                  : null
              }
              onChannel={
                makesChannels
                  ? () => {
                      setMenuOf(null);
                      go(NEW_CHANNEL);
                    }
                  : null
              }
            />
          )}
          {drawerFrom !== null && (
            <PlacesDrawer
              from={drawerFrom}
              spaceName={state.space?.name ?? t.entry.app}
              here={inSettings ? "settings" : "bots"}
              waiting={groupsOf(state).waiting.length}
              favorites={favorites}
              onGo={goToPlace}
              onOpenBot={(channelId) => openTalk(channelId)}
              onClose={() => setDrawerFrom(null)}
            />
          )}
          {actionsFrom !== null && (
            <ActionsMenu
              from={actionsFrom}
              onClose={() => setActionsFrom(null)}
              onBot={
                makes
                  ? () => {
                      setActionsFrom(null);
                      go(NEW_BOT);
                    }
                  : null
              }
              onChannel={
                makesChannels
                  ? () => {
                      setActionsFrom(null);
                      go(NEW_CHANNEL);
                    }
                  : null
              }
              onSearch={() => searchRef.current?.focus()}
              onLook={() => go(LOOK)}
            />
          )}
        </div>
      </div>
      <NoticesAloud state={state} shown={!inSettings && (beside || page === null || channel !== undefined)} />
    </MemoryContext>
  );
}

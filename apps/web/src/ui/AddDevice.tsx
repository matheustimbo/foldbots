// The link that lets another device in: its code to point a camera at, and its address to copy. What it says is a
// secret, so it is only drawn and copied from here: no log, no address of the app and nothing the browser keeps has it.
import type { ClientId } from "@foldbots/client-contract";
import { useEffect, useRef, type ComponentProps, type ReactNode } from "react";
import { linkAt } from "../core/devices.ts";
import type { ClientState, DeviceLink, LinkEnding } from "../core/model.ts";
import { qrPath } from "../core/qr.ts";
import { t } from "../i18n/index.ts";
import { Card, CopyBox, Dots, TimeRing, Wrong, type CardProps } from "./Card.tsx";
import { useClient } from "./client-context.ts";
import { Icon } from "./Icon.tsx";
import { useSecondsLeft } from "./left.ts";
import { useStill } from "./still.ts";
import { isolate } from "./text.tsx";
import { clockTime, minutesLeft } from "./time.ts";
import { useToast } from "./toast.ts";
import { refusalText, whyNot } from "./words.ts";

export interface AddDeviceProps {
  state: ClientState;
  /** Back to the devices, with one of them open when it is given. */
  onBack: (open?: ClientId) => void;
  notice: ReactNode;
}

export function AddDevice({ state, onBack, notice }: AddDeviceProps) {
  const title = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    title.current?.focus({ preventScroll: true });
  }, []);
  const say = useToast();
  const cancelled = state.link?.step === "ended" && state.link.ending.how === "cancelledHere";
  const leave = useRef(onBack);
  useEffect(() => {
    leave.current = onBack;
  });
  useEffect(() => {
    if (!cancelled) return;
    leave.current();
    say(t.link.ended);
  }, [cancelled, say]);
  return (
    <section className="page" data-talk="channel" aria-label={t.link.title}>
      <header className="conversation-header page-header">
        <button type="button" className="icon-button" onClick={() => onBack()} aria-label={t.link.back}>
          <Icon name="arrowLeft" size={23} />
        </button>
        <span className="conversation-title">
          <h1 ref={title} tabIndex={-1} className="fb-text-title ellipsis">
            {t.link.title}
          </h1>
        </span>
      </header>
      <div className="page-scroll">
        <div className="page-column page-cards">
          {notice}
          {state.link !== null && <LinkCard link={state.link} state={state} onBack={onBack} />}
        </div>
      </div>
    </section>
  );
}

function LinkCard({ link, state, onBack }: { link: DeviceLink; state: ClientState; onBack: AddDeviceProps["onBack"] }) {
  switch (link.step) {
    case "making":
      return (
        <Card icon="link" head={t.link.head} says={t.link.making}>
          <Dots />
        </Card>
      );
    case "open":
      return <OpenLink key={link.linkId} link={link} />;
    case "ended":
      // The page goes back from here at once.
      if (link.ending.how === "cancelledHere") return <Card icon="link" head={t.link.head} says={t.link.ended} children={null} />;
      return <EndedLink link={link} state={state} onBack={onBack} />;
    case "failed":
      return <FailedLink refusal={link.refusal} onBack={() => onBack()} />;
  }
}

function OpenLink({ link }: { link: Extract<DeviceLink, { step: "open" }> }) {
  const client = useClient();
  const left = useSecondsLeft(link.endsAt);
  const { url, hereOnly } = linkAt(link.address, client.origin ?? window.location.origin, link.code);
  const code = hereOnly ? null : qrPath(url);
  const cancelling = link.cancel === "asked";
  const { ref, saw } = useStill(link.linkId);
  const { seconds = 0, part = 0 } = left ?? {};
  return (
    <Card
      focused
      icon="link"
      head={t.link.head}
      aside={
        <span className="lasts">
          <TimeRing part={part} />
          <span>
            {t.link.lasts} <span className="ticks">{minutesLeft(seconds)}</span>
          </span>
        </span>
      }
      says={hereOnly ? t.link.hereOnly.says : code === null ? t.link.noCode : t.link.point}
      className="link-card"
    >
      {code !== null && (
        <svg className="qr" viewBox={`0 0 ${code.size} ${code.size}`} role="img" aria-label={t.link.code} shapeRendering="crispEdges">
          <path fill="#FFFFFF" d={`M0 0h${code.size}v${code.size}H0z`} />
          <path fill="#18171A" d={code.path} />
        </svg>
      )}
      <div className="link-then">
        {code !== null && <p>{t.link.then}</p>}
        <p className="aside-text fb-text-hint">{hereOnly ? t.link.hereOnly.hint : t.link.network}</p>
      </div>
      <div className="link-or">
        {code !== null && <h3 className="fb-text-hint-strong">{t.link.or}</h3>}
        <CopyBox text={url.replace(/^https:\/\//, "")} value={url} copied={t.link.copied} />
        <p className="aside-text fb-text-hint">{t.link.once}</p>
        {link.cancel !== null && link.cancel !== "asked" && <Wrong>{t.link.notEnded(whyNot(link.cancel))}</Wrong>}
        <div className="answers">
          <button ref={ref} type="button" className="answer fb-text-strong" aria-disabled={cancelling || undefined} onClick={(e) => saw(e) && client.endLink()}>
            {cancelling && <Dots />}
            {t.link.end}
          </button>
        </div>
      </div>
      {/* Once, and not at each second. */}
      <span className="visually-hidden" role="status">
        {seconds <= 60 && t.link.lastMinute}
      </span>
    </Card>
  );
}

function EndedLink({ link: { ending, at }, state, onBack }: { link: Extract<DeviceLink, { step: "ended" }>; state: ClientState; onBack: AddDeviceProps["onBack"] }) {
  const client = useClient();
  const { ref, saw } = useStill(ending.how === "used" ? ending.clientId : null);
  if (ending.how === "used") {
    const { clientId, again } = ending;
    const name = state.devices?.find((d) => d.clientId === clientId)?.name;
    const said = name === undefined ? t.link.used.someone : isolate(name);
    return (
      <Card focused brief icon="check" head={t.link.used.head} aside={t.link.used.now} says={again ? t.link.used.saysAgain(said) : t.link.used.says(said)}>
        <p>{t.link.used.hint}</p>
        <Actions ref={ref} onClickCapture={(e) => !saw(e) && e.stopPropagation()}>
          <Action
            says={t.newcomer.mine}
            does={() => {
              client.noticeDevice(clientId);
              onBack();
            }}
          />
          <Action says={t.newcomer.notMine} does={() => onBack(clientId)} />
        </Actions>
      </Card>
    );
  }
  return (
    <Card focused {...endedAs(ending)} aside={ending.how === "replaced" && at !== null ? <time dateTime={at}>{clockTime(at)}</time> : undefined}>
      <p>{hintOf(ending)}</p>
      <Actions>
        <Action main={ending.how === "expired" || ending.how === "timeOver"} says={t.link.another} does={() => client.askForLink()} />
        {ending.how === "replaced" && <Action says={t.link.leave} does={() => onBack()} />}
        {(ending.how === "over" || ending.how === "cancelled") && <Action says={t.link.seeDevices} does={() => onBack()} />}
      </Actions>
    </Card>
  );
}

type NotUsed = Exclude<LinkEnding, { how: "used" }>;

function endedAs({ how }: NotUsed): Pick<CardProps, "icon" | "head" | "says"> {
  switch (how) {
    case "expired":
    case "timeOver":
      return { icon: "clock", head: t.link.expired.head, says: t.link.expired.says };
    case "replaced":
      return { icon: "link", head: t.link.replaced.head, says: t.link.replaced.says };
    case "cancelled":
    case "cancelledHere":
    case "over":
      return { icon: "link", head: t.link.over.head, says: t.link.over.says };
  }
}

function hintOf({ how }: NotUsed): string {
  switch (how) {
    case "expired":
      return t.link.expired.nobody;
    case "timeOver":
      return t.link.expired.hint;
    case "replaced":
      return t.link.replaced.hint;
    case "cancelled":
    case "cancelledHere":
    case "over":
      return t.link.over.hint;
  }
}

function FailedLink({ refusal, onBack }: { refusal: Extract<DeviceLink, { step: "failed" }>["refusal"]; onBack: () => void }) {
  const client = useClient();
  if (refusal === "tooManyDevices") {
    return (
      <Card focused icon="stop" head={t.link.full.head} says={t.link.full.says}>
        <p>{t.link.full.hint}</p>
        <Actions>
          <Action main says={t.link.seeDevices} does={onBack} />
        </Actions>
      </Card>
    );
  }
  const silent = refusal === "noAnswer";
  return (
    <Card focused icon={silent ? "network" : "stop"} head={silent ? t.link.failed.head : t.link.failed.refused} says={t.link.failed.says}>
      <p>{silent ? t.link.failed.hint : refusalText(refusal)}</p>
      <Actions>
        <Action main says={t.link.tryAgain} does={() => client.askForLink()} />
      </Actions>
    </Card>
  );
}

const Actions = (props: ComponentProps<"div">) => <div className="answers" {...props} />;

const Action = ({ main = false, says, does }: { main?: boolean; says: string; does: () => void }) => (
  <button type="button" className={`answer fb-text-strong ${main ? "answer-recommended" : ""}`} onClick={does}>
    {says}
  </button>
);

// The door of the app, for a device that is not in: one sentence, and one next step.
import { useRef, useState, type ReactNode, type SubmitEvent } from "react";
import { DEVICE_NAME_MAX } from "../core/client.ts";
import type { Entry } from "../core/model.ts";
import { t } from "../i18n/index.ts";
import { Card, CopyBox, Dots, Wrong } from "./Card.tsx";
import { useClient } from "./client-context.ts";
import { Icon, type IconName } from "./Icon.tsx";
import { useSecondsLeft } from "./left.ts";
import { Mark } from "./Places.tsx";
import { minutesLeft } from "./time.ts";

/** How long the service takes no more tries, from when it says so: it does not say how long is left. */
const PAUSE_MS = 60_000;

type Known = keyof typeof t.entry.refused;

const icons: Readonly<Record<Known, IconName>> = {
  notPaired: "letter",
  linkCut: "link",
  linkUnknown: "link",
  linkUsed: "stop",
  linkExpired: "link",
  tooManyDevices: "stop",
  tooManyAttempts: "clock",
  invalid: "stop",
  deviceRemoved: "stop",
  deviceExpired: "clock",
  notKept: "stop",
};

export function EntryPage({ entry }: { entry: Exclude<Entry, { step: "paired" }> }) {
  switch (entry.step) {
    case "naming":
    case "pairing":
      return (
        <Door>
          <Naming name={entry.name} entering={entry.step === "pairing"} />
        </Door>
      );
    case "alreadyIn":
      return (
        <Door>
          <AlreadyIn />
        </Door>
      );
    case "refused": {
      // A reason this build does not know leaves the device as one that was never let in.
      const why = typeof entry.why === "string" ? entry.why : "notPaired";
      return (
        <Door>
          <Refused key={why} why={why} lostText={entry.lostText} others={entry.others} />
        </Door>
      );
    }
  }
}

const Door = ({ children }: { children: ReactNode }) => (
  <main className="door" data-talk="channel">
    <div className="door-in">
      <div className="door-mark">
        <Mark size={40} />
        <h1 className="fb-text-space">{t.entry.app}</h1>
      </div>
      {children}
    </div>
  </main>
);

function Naming({ name, entering }: { name: string; entering: boolean }) {
  const client = useClient();
  const field = useRef<HTMLInputElement>(null);
  const [value, setValue] = useState(name);
  const [missing, setMissing] = useState(false);
  const { naming } = t.entry;
  const onSubmit = (e: SubmitEvent) => {
    e.preventDefault();
    if (entering) return;
    const entered = client.enter(value);
    setMissing(!entered);
    if (!entered) field.current?.focus();
  };
  return (
    <Card focused icon="letter" head={naming.head} says={naming.says}>
      <p id="name-hint">{naming.hint}</p>
      <form noValidate onSubmit={onSubmit}>
        <input
          ref={field}
          className="name-field fb-text-body"
          maxLength={DEVICE_NAME_MAX}
          autoComplete="off"
          autoCapitalize="sentences"
          enterKeyHint="go"
          aria-label={naming.field}
          aria-describedby={missing ? "name-missing" : "name-hint"}
          aria-invalid={missing || undefined}
          readOnly={entering}
          value={value}
          onChange={(e) => setValue(e.target.value)}
        />
        {missing && (
          <Wrong id="name-missing" live={false}>
            {naming.missing}
          </Wrong>
        )}
        <button className="enter fb-text-strong" aria-disabled={entering || undefined}>
          {entering && <Dots />}
          {entering ? naming.entering : naming.enter}
        </button>
      </form>
    </Card>
  );
}

function AlreadyIn() {
  const client = useClient();
  const { head, says, goOn } = t.entry.alreadyIn;
  return (
    <Card focused icon="check" head={head} says={says}>
      <div className="answers">
        <button type="button" className="answer answer-recommended fb-text-strong" onClick={() => client.goOn()}>
          {goOn}
        </button>
      </div>
    </Card>
  );
}

function Refused({ why, lostText, others }: { why: Known; lostText: boolean; others: boolean | null }) {
  const { head, says, ...told } = t.entry.refused[why];
  const { removed, command } = t.entry;
  const otherwise = "otherwise" in told ? told.otherwise : null;
  const { hint, way } = why === "deviceRemoved" && others !== true ? { hint: removed.hint, way: removed.perhaps } : told;
  /** No device is in, so the computer is the one way back. */
  const alone = why === "deviceRemoved" && others === false;
  /** Whether a device is in is not known, so both ways are in view. */
  const unsure = others === null && (why === "deviceRemoved" || why === "deviceExpired");
  return (
    <Card focused icon={icons[why]} head={head} says={says} wrong={why === "linkUsed"}>
      <p>
        {hint}
        {lostText && (
          <>
            {" "}
            <b>{t.entry.lostText}</b>
          </>
        )}
      </p>
      {alone && (
        <>
          <div className="way">
            <b className="fb-text-strong">{removed.alone}</b>
          </div>
          <CopyBox code text={command.line} copied={command.copied} />
        </>
      )}
      {way !== null && !alone && (
        <>
          <div className="way">
            <b className="fb-text-strong">{way}</b>
            <Trail steps={[t.settings.title, t.devices.title, t.devices.add]} />
            {otherwise !== null && <span className="otherwise fb-text-hint">{otherwise}</span>}
          </div>
          <Command open={why === "notPaired" || unsure} asks={why === "notPaired" ? command.nobodyIn : command.nobodyNear} />
        </>
      )}
      {why === "tooManyAttempts" && <AfterPause />}
      {why === "tooManyDevices" && <TryAgain />}
    </Card>
  );
}

const Trail = ({ steps }: { steps: readonly string[] }) => (
  <span className="trail">
    {steps.map((step, i) => (
      <span key={step}>
        {i > 0 && <i> › </i>}
        {step}
      </span>
    ))}
  </span>
);

/** The way in with no other device at hand. */
const Command = ({ open, asks }: { open: boolean; asks: string }) => {
  const { hint, line, copied } = t.entry.command;
  return (
    <details className="command" open={open}>
      <summary className="fb-text-hint-strong">
        {asks}
        <Icon name="chevronDown" size={17} stroke={2.2} />
      </summary>
      <p className="aside-text fb-text-hint">{hint}</p>
      <CopyBox code text={line} copied={copied} />
    </details>
  );
};

function TryAgain({ left = 0 }: { /** In seconds. */ left?: number }) {
  const client = useClient();
  return (
    <div className="answers">
      <button type="button" className="answer answer-recommended fb-text-strong" aria-disabled={left > 0 || undefined} onClick={() => left === 0 && client.tryAgain()}>
        {left > 0 ? <span className="ticks">{t.entry.tryAgainIn(minutesLeft(left))}</span> : t.entry.tryAgain}
      </button>
    </div>
  );
}

function AfterPause() {
  const client = useClient();
  const [until] = useState(() => client.clock() + PAUSE_MS);
  return <TryAgain left={useSecondsLeft(until)?.seconds ?? 0} />;
}

/** The device may be in: nothing answers it. */
export function NoContact() {
  const client = useClient();
  const { head, trying, says, hint, tryNow } = t.entry.noContact;
  return (
    <Door>
      <Card
        focused
        icon="network"
        head={head}
        aside={
          <span className="trying">
            <Dots />
            {trying}
          </span>
        }
        says={says}
      >
        <p>{hint}</p>
        <div className="answers">
          <button type="button" className="answer answer-recommended fb-text-strong" onClick={() => client.tryAgain()}>
            {tryNow}
          </button>
        </div>
      </Card>
    </Door>
  );
}

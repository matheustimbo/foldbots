// The places of the app: at the foot of the list, or down its side. Those that this version does not
// have say so when chosen.
import type { ReactNode } from "react";
import { t } from "../i18n/index.ts";
import { Icon } from "./Icon.tsx";
import { useToast } from "./toast.ts";

type PlaceName = "bots" | "tasks" | "routines" | "library" | "settings";
/** The places that exist. */
export type OpenPlace = Extract<PlaceName, "bots" | "settings">;

/** How long the notice that a place does not exist stays, in ms. */
const NOTICE_MS = 5000;

/** A wheel of eight teeth, turned by `turn` degrees. */
function gear(turn: number): string {
  const corners = [0, 1, 2, 3, 4, 5, 6, 7].flatMap((tooth) =>
    ([[-0.31, 9.6], [-0.19, 13.2], [0.19, 13.2], [0.31, 9.6]] as const).map(([aside, radius]) => {
      const angle = ((tooth * 45 + turn) * Math.PI) / 180 + aside;
      return `${(16 + radius * Math.sin(angle)).toFixed(2)} ${(16 - radius * Math.cos(angle)).toFixed(2)}`;
    }),
  );
  return `M${corners.join("L")}Z`;
}

/** Paper cut-outs on a 32 grid: `paper`, its `light` fold, its `dark` sheet behind, and what is drawn in ink. */
const places: { name: PlaceName; art: ReactNode }[] = [
  {
    name: "bots",
    art: (
      <>
        <path className="paper" d="M7 3H25Q29 3 29 7V20L20 29H7Q3 29 3 25V7Q3 3 7 3Z" />
        <path className="paper-light" d="M29 20H23Q20 20 20 23V29Z" />
        <path className="ink-fill" d="M8.7 13.5a2.3 3.3 0 1 0 4.6 0a2.3 3.3 0 1 0-4.6 0zM17.7 13.5a2.3 3.3 0 1 0 4.6 0a2.3 3.3 0 1 0-4.6 0z" />
        <path className="ink" strokeWidth="2" d="M12.5 20Q15 22.4 17.5 20" />
      </>
    ),
  },
  {
    name: "tasks",
    art: (
      <>
        <path className="paper-dark" d="M9 1.5L29 5.5L25 28L5 24Z" />
        <path className="paper" d="M4 5H27V21L19 29H4Z" />
        <path className="paper-light" d="M27 21H21.5Q19 21 19 23.5V29Z" />
        <path className="ink" strokeWidth="3.4" d="M9.5 15.5L13.7 19.7L21 10.8" />
      </>
    ),
  },
  {
    name: "routines",
    art: (
      <>
        <circle className="paper" cx="16" cy="16" r="13.5" />
        <path className="paper-light" d="M16 2.5A13.5 13.5 0 0 1 29.5 16H19Q16 16 16 13Z" />
        <path className="ink" strokeWidth="3" d="M16 8.5V16L10.8 20" />
      </>
    ),
  },
  {
    name: "library",
    art: (
      <>
        <path className="paper" d="M3 5H11V29H3Z" />
        <path className="paper-light" d="M12 10H18.5V29H12Z" />
        <path className="paper-dark" d="M19.3 6.6L25.6 4.6L31 27L24.4 29Z" />
        <path className="ink" strokeWidth="2.2" d="M5.6 10H8.4M14 15H16.5M22.6 11L25 10.3" />
      </>
    ),
  },
  {
    name: "settings",
    art: (
      <>
        <path className="paper-dark paper-edge" d={gear(22.5)} />
        <path className="paper paper-edge" d={gear(0)} />
        <circle className="paper-light" cx="16" cy="16" r="6.6" />
        <circle className="ink-fill" cx="16" cy="16" r="3.1" />
      </>
    ),
  },
];

const isOpen = (name: PlaceName): name is OpenPlace => name === "bots" || name === "settings";

/** Says that something does not exist in this version. */
export function useMissing(): (place: string) => void {
  const say = useToast();
  return (place) => say(t.places.notYet(place), NOTICE_MS);
}

/** The mark of the app: the bots' own. */
export const Mark = ({ size }: { size: number }) => (
  <svg data-place="bots" className="icon" width={size} height={size} viewBox="0 0 32 32" aria-hidden="true" focusable="false">
    {places[0]?.art}
  </svg>
);

export function Places({ here, waiting, onGo, children }: { here: OpenPlace; /** Rows that need the owner. */ waiting: number; onGo: (place: OpenPlace) => void; children?: ReactNode }) {
  const missing = useMissing();
  return (
    <nav className="places" aria-label={t.places.label}>
      <ul>
        {places.map(({ name, art }) => {
          const word = t.places[name];
          const waits = name === "bots" && waiting > 0;
          return (
            <li key={name}>
              <button
                type="button"
                className="place"
                data-place={name}
                aria-current={name === here ? "page" : undefined}
                aria-disabled={isOpen(name) ? undefined : true}
                onClick={() => (isOpen(name) ? onGo(name) : missing(word))}
              >
                <span className="place-figure">
                  <svg className="place-icon" viewBox="0 0 32 32" aria-hidden="true" focusable="false">
                    {art}
                  </svg>
                  {waits && (
                    <span className="place-count fb-text-count" aria-hidden="true">
                      {waiting > 99 ? "99+" : waiting}
                    </span>
                  )}
                </span>
                <span className="place-name fb-text-place">{word}</span>
                {waits && <span className="visually-hidden">, {t.places.waiting(waiting)}</span>}
              </button>
            </li>
          );
        })}
      </ul>
      {children}
    </nav>
  );
}

export function NewRequest() {
  const missing = useMissing();
  return (
    <button type="button" className="new-request" aria-label={t.places.newRequest} aria-disabled onClick={() => missing(t.places.newRequest)}>
      <Icon name="plus" size={22} stroke={2.1} />
    </button>
  );
}

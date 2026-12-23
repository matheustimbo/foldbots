// The places of the app: at the foot of the list, or down its side. Only the bots' place exists in
// this version. The others say so when chosen.
import type { ReactNode } from "react";
import { t } from "../i18n/index.ts";
import { Icon } from "./Icon.tsx";

/** Paper cut-outs on a 32 grid: `paper`, its `light` fold, its `dark` sheet behind, and what is drawn in ink. */
const places: { name: "bots" | "tasks" | "routines" | "library"; art: ReactNode }[] = [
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
];

export function Places({ waiting, onMissing, children }: { /** Rows that need the owner. */ waiting: number; onMissing: (place: string) => void; children?: ReactNode }) {
  return (
    <nav className="places" aria-label={t.places.label}>
      <ul>
        {places.map(({ name, art }) => {
          const here = name === "bots";
          const word = t.places[name];
          return (
            <li key={name}>
              <button type="button" className="place" data-place={name} aria-current={here ? "page" : undefined} aria-disabled={here ? undefined : true} onClick={() => !here && onMissing(word)}>
                <span className="place-figure">
                  <svg className="place-icon" viewBox="0 0 32 32" aria-hidden="true" focusable="false">
                    {art}
                  </svg>
                  {here && waiting > 0 && (
                    <span className="place-count fb-text-count" aria-hidden="true">
                      {waiting > 99 ? "99+" : waiting}
                    </span>
                  )}
                </span>
                <span className="fb-text-place">{word}</span>
                {here && waiting > 0 && <span className="visually-hidden">, {t.places.waiting(waiting)}</span>}
              </button>
            </li>
          );
        })}
      </ul>
      {children}
    </nav>
  );
}

export function NewRequest({ onMissing }: { onMissing: (place: string) => void }) {
  return (
    <button type="button" className="new-request" aria-label={t.places.newRequest} aria-disabled onClick={() => onMissing(t.places.newRequest)}>
      <Icon name="plus" size={22} stroke={2.1} />
    </button>
  );
}

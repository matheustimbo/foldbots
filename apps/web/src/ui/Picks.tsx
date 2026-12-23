// One choice among a few, each with what it means. A real radio lies under each drawing.
import { useId, type ReactNode } from "react";
import { Icon } from "./Icon.tsx";

export interface Pick<T extends string> {
  readonly value: T;
  readonly name: string;
  readonly says: ReactNode;
  /** Why it cannot be chosen. */
  readonly locked?: string | null;
}

export function Picks<T extends string>({ label, labelledBy, value, picks, onPick }: { label?: string; labelledBy?: string; value: T | null; picks: readonly Pick<T>[]; onPick: (value: T) => void }) {
  const id = useId();
  return (
    <div role="radiogroup" aria-label={label} aria-labelledby={labelledBy} className="picks">
      {picks.map(({ value: own, name, says, locked = null }) => (
        <label key={own} className="pick" data-locked={locked === null ? undefined : ""}>
          <input type="radio" name={id} value={own} checked={value === own} disabled={locked !== null} aria-describedby={locked === null ? undefined : `${id}-${own}`} onChange={() => onPick(own)} />
          <span className="pick-mark">{locked !== null && <Icon name="lock" size={19} stroke={1.9} />}</span>
          <span>
            <b className="fb-text-strong">{name}</b>
            <span className="pick-says fb-text-hint">{says}</span>
            {locked !== null && (
              <span id={`${id}-${own}`} className="pick-why fb-text-hint">
                {locked}
              </span>
            )}
          </span>
        </label>
      ))}
    </div>
  );
}

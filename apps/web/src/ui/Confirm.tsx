// A button for what cannot be taken back. The first press only makes it ask, in its own place (confirming.ts). It has
// room for the longer of its two texts from the start, so nothing moves when it does.
import { t } from "../i18n/index.ts";
import { useConfirm } from "./confirming.ts";

export function Confirm({
  of,
  says,
  does,
  className,
  disabled = false,
  onConfirm,
}: {
  /** All of what it is about: the request and what it asks, or the text. */
  of: string;
  says: string;
  /** What will happen, for a screen reader. */
  does: string;
  className: string;
  disabled?: boolean;
  onConfirm: () => void;
}) {
  const { asking, control } = useConfirm(of, onConfirm);
  const asks = t.confirm.asks(says);
  return (
    <>
      <button type="button" className={`${className} confirm`} data-room={asking ? says : asks} disabled={disabled} {...control}>
        <span>{asking ? asks : says}</span>
      </button>
      <span className="visually-hidden" role="status">
        {asking && t.confirm.again(does)}
      </span>
    </>
  );
}

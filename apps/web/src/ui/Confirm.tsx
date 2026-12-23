// A button for what cannot be taken back. The first press only makes it ask, in its own place (confirming.ts). It has
// room for the longer of its two texts from the start, so nothing moves when it does.
import { t } from "../i18n/index.ts";
import { useConfirm, type Confirming } from "./confirming.ts";

/** Says aloud what the control asks, and that nothing was done when it no longer does. `does`: what would happen. */
export const Aloud = ({ asking, withdrawn, does }: Pick<Confirming, "asking" | "withdrawn"> & { does: string }) => (
  <span className="visually-hidden" role="status">
    {asking ? t.confirm.again(does) : withdrawn && t.confirm.withdrawn}
  </span>
);

export function Confirm({
  of,
  says,
  does,
  className,
  disabled = false,
  loses,
  onConfirm,
}: {
  /** All of what it is about: the request and what it asks, or the text. */
  of: string;
  says: string;
  /** What will happen, for a screen reader. */
  does: string;
  className: string;
  disabled?: boolean;
  /** Whether there is anything to lose now. Without it there always is. */
  loses?: () => boolean;
  onConfirm: () => void;
}) {
  const { asking, withdrawn, control } = useConfirm(of, onConfirm, loses);
  const asks = t.confirm.asks(says);
  return (
    <>
      <button type="button" className={`${className} confirm`} data-room={asking ? says : asks} disabled={disabled} {...control}>
        <span>{asking ? asks : says}</span>
      </button>
      <Aloud asking={asking} withdrawn={withdrawn} does={does} />
    </>
  );
}

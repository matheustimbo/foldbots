// The text of a message. What a bot writes is read as Markdown (marks.ts) and drawn here, in elements that
// load and run nothing. The bot is confined and this page is not, so its text must neither reach out of here nor
// pass for the app's: a link shows where it goes, and each piece keeps its direction to itself.
import { Fragment, type CSSProperties, type ReactNode } from "react";
import type { Message } from "@foldbots/client-contract";
import { isOwnName } from "../core/devices.ts";
import { t } from "../i18n/index.ts";
import { Icon } from "./Icon.tsx";
import { closed, linkShown, readMarks, settled, type Block, type Item, type Link, type Piece, type Run } from "./marks.ts";
import { Said } from "./text.tsx";

const isBots = ({ author }: Message) => author.kind === "bot";

/** What can be shown of a message by now. A bot's waits for what the marks at its end are. */
export const shownText = (message: Message): string => (isBots(message) && message.state === "writing" ? settled(message.text) : message.text);

/** The text of a message, and after its last line what the app adds: `children` is never inside what the bot wrote. */
export function MessageText({ message, children }: { message: Message; children: ReactNode }) {
  const text = shownText(message);
  const after = children && <>{"\u2002"}{children}</>;
  const blocks = isBots(message) ? readMarks(text, message.state === "writing") : null;
  if (blocks === null) {
    return (
      <p className="balloon-text">
        <Said className="fb-text-body message-text">{text}</Said>
        {after}
      </p>
    );
  }
  const endsInLine = blocks.at(-1)?.kind === "paragraph";
  return (
    <div className="balloon-text">
      <div className={`fb-text-body message-text formatted ${endsInLine ? "ends-in-line" : ""}`}>
        <Blocks of={blocks} />
      </div>
      {endsInLine ? after : children && <div>{children}</div>}
    </div>
  );
}

function Blocks({ of }: { of: readonly Block[] }) {
  return of.map((block, i) => <OneBlock key={i} block={block} />);
}

function OneBlock({ block }: { block: Block }) {
  switch (block.kind) {
    case "paragraph":
      return (
        <Said as="p">
          <Pieces of={block.pieces} />
        </Said>
      );
    // The headings of the page are the app's: who goes through them by ear must find none that a bot wrote.
    case "heading":
      return (
        <Said as="p" className="fb-text-answered bot-heading">
          <strong>
            <Pieces of={block.pieces} />
          </strong>
        </Said>
      );
    case "code": {
      const diff = diffOf(block.text);
      if (diff !== null) {
        return (
          <details className="patch" open>
            <summary className="fb-text-command">
              <Icon name="code" size={17} stroke={1.8} />
              <span className="ellipsis" dir="ltr">
                {diff.file}
              </span>
              <Icon name="chevronDown" size={16} stroke={2} className="patch-arrow" />
            </summary>
            <div className="patch-body fb-text-command" dir="ltr" tabIndex={0} role="group" aria-label={t.conversation.code}>
              {diff.lines.map((line, i) => (
                <code key={i} className={line.kind === "add" ? "add" : line.kind === "remove" ? "remove" : undefined}>
                  {line.text}
                </code>
              ))}
            </div>
          </details>
        );
      }
      return (
        <pre className="code-box fb-text-command" dir="ltr" tabIndex={0} role="group" aria-label={t.conversation.code}>
          <code>{block.text}</code>
        </pre>
      );
    }
    case "quote":
      return (
        <blockquote>
          <Blocks of={block.blocks} />
        </blockquote>
      );
    case "list":
      return <List items={block.items} />;
    case "table":
      return <Table {...block} />;
    case "rule":
      return <hr />;
  }
}

/** Detects a unified diff inside a code fence while preserving every line verbatim. */
function diffOf(text: string): { readonly file: string; readonly lines: readonly { readonly kind: "add" | "remove" | "plain"; readonly text: string }[] } | null {
  const raw = text.split("\n");
  let file: string | null = null;
  let hasHeader = false;
  let hasChange = false;
  for (const line of raw) {
    if (line.startsWith("diff --git ")) {
      hasHeader = true;
      const m = / b\/(.+)$/.exec(line);
      if (m?.[1]) file ??= m[1];
    } else if (line.startsWith("+++ ")) {
      hasHeader = true;
      const candidate = line.slice(4).trim().replace(/^b\//, "");
      if (candidate !== "" && candidate !== "/dev/null") file = candidate;
    } else if (line.startsWith("--- ") || line.startsWith("@@ ")) {
      hasHeader = true;
    } else if (line.startsWith("+") && !line.startsWith("+++")) {
      hasChange = true;
    } else if (line.startsWith("-") && !line.startsWith("---")) {
      hasChange = true;
    }
  }
  if (!hasHeader || !hasChange) return null;
  return {
    file: file ?? t.conversation.code,
    lines: raw.map((line) => ({
      kind: line.startsWith("+") && !line.startsWith("+++") ? "add" : line.startsWith("-") && !line.startsWith("---") ? "remove" : "plain",
      text: line,
    })),
  };
}

function List({ items }: { items: readonly Item[] }) {
  const digits = Math.max(...items.map(({ number }) => (number === null ? 0 : String(number).length)));
  const List = digits === 0 ? "ul" : "ol";
  return (
    // Room for the longest number, which stands before the text.
    <List style={digits === 0 ? undefined : ({ "--digits": digits } as CSSProperties)}>
      {items.map(({ number, blocks }, i) => (
        <li key={i} value={number ?? undefined}>
          <Blocks of={blocks} />
        </li>
      ))}
    </List>
  );
}

type Table = Extract<Block, { kind: "table" }>;

/**
 * A wide table scrolls by itself. One with a link does not, because the link's address could be out of sight: its
 * cells go on in the line below when they do not fit. The browser no longer takes those for a table, so the roles say it.
 */
function Table({ align, head, rows }: Table) {
  const still = [head, ...rows].some((row) => row.some((cell) => cell.some((piece) => "to" in piece)));
  const role = (of: string) => (still ? of : undefined);
  const row = (cells: Table["head"], Cell: "th" | "td", key?: number) => (
    <tr key={key} role={role("row")}>
      {cells.map((pieces, i) => (
        <Cell key={i} role={role(Cell === "th" ? "columnheader" : "cell")} dir="auto" data-align={align[i] ?? undefined}>
          <Pieces of={pieces} />
        </Cell>
      ))}
    </tr>
  );
  return (
    <div className={still ? "table-box table-still" : "table-box"} {...(!still && { tabIndex: 0, role: "group", "aria-label": t.conversation.table })}>
      <table {...(still && { role: "table", "aria-label": t.conversation.table, style: { "--columns": Math.max(1, head.length) } as CSSProperties })}>
        <thead role={role("rowgroup")}>{row(head, "th")}</thead>
        <tbody role={role("rowgroup")}>{rows.map((cells, i) => row(cells, "td", i))}</tbody>
      </table>
    </div>
  );
}

function Pieces({ of }: { of: readonly Piece[] }) {
  return of.map((piece, i) => <Fragment key={i}>{"to" in piece ? <Address link={piece} /> : "lost" in piece ? <LostPicture words={piece.lost} /> : dressed(piece)}</Fragment>);
}

/** Its words, and that it cannot be seen. */
function LostPicture({ words }: { words: readonly Run[] }) {
  return (
    <>
      <span dir="auto">
        <Pieces of={words} />
      </span>{" "}
      <span className="link-address">({t.conversation.picture.lost})</span>
    </>
  );
}

function dressed({ text, code, bold, italic, struck }: Run): ReactNode {
  let shown: ReactNode = closed(text);
  if (code) shown = <code dir="ltr">{shown}</code>;
  if (struck) shown = <del dir="auto">{shown}</del>;
  if (italic) shown = <em dir="auto">{shown}</em>;
  if (bold) shown = <strong dir="auto">{shown}</strong>;
  return shown;
}

/**
 * A link, with its whole address in sight before it is followed. It gives the browser no `href`: with one, the
 * browser connects to the host the bot chose as soon as the owner presses it, or scrolls with a finger on it.
 */
function Address({ link }: { link: Link }) {
  const { words, address, far } = linkShown(link);
  const said = words !== null && (
    <span dir="auto">
      <Pieces of={words} />
    </span>
  );
  const shown = (
    <span className={said ? "link-address link-beside" : "link-address"} dir="ltr">
      {said ? `(${address})` : address}
    </span>
  );
  if (leadsHome(link.to)) return said ? <>{said} {shown}</> : shown;
  const open = () => void window.open(link.to, "_blank", "noopener,noreferrer");
  return (
    <>
      {far && said && <>{said} </>}
      <span
        role="link"
        tabIndex={0}
        dir="auto"
        className="bot-link"
        // Letting go after selecting some of it is a click too.
        onClick={({ currentTarget }) => selectedIn(currentTarget) || open()}
        onKeyDown={({ key, repeat, nativeEvent }) => key === "Enter" && !repeat && !nativeEvent.isComposing && open()}
      >
        {!far && said && <>{said} </>}
        {shown}
      </span>
    </>
  );
}

function selectedIn(el: Element): boolean {
  const selection = window.getSelection();
  return selection !== null && !selection.isCollapsed && selection.getRangeAt(0).intersectsNode(el);
}

/** Whether an address is of this computer or of the app, at any port: the app is not the bot's to steer. An address in IPv6 is never a link. */
function leadsHome(to: string): boolean {
  const name = (host: string) => host.replace(/\.$/, "");
  const host = name(new URL(to).hostname);
  return host === name(window.location.hostname) || host === "0.0.0.0" || isOwnName(host);
}

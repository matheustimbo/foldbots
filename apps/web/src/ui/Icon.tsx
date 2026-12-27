// Icons on a 24 grid, drawn with round caps and joins.

const rect = (x: number, y: number, w: number, h: number, r: number) =>
  `M${x + r} ${y}h${w - 2 * r}a${r} ${r} 0 0 1 ${r} ${r}v${h - 2 * r}a${r} ${r} 0 0 1 ${-r} ${r}h${2 * r - w}a${r} ${r} 0 0 1 ${-r} ${-r}v${2 * r - h}a${r} ${r} 0 0 1 ${r} ${-r}z`;
const circle = (r: number) => `M12 ${12 - r}a${r} ${r} 0 1 1 0 ${2 * r}a${r} ${r} 0 1 1 0 ${-2 * r}z`;

const paths = {
  actions: "M4 4h6v6H4zM14 4h6v6h-6zM4 14h6v6H4zM14 17h6m-3-3v6",
  acts: "M4 6.5h10M4 12h7M4 17.5h5M14 16.5l2.6 2.6L21 13.5",
  arrowLeft: "M19 12H5M11 6l-6 6 6 6",
  arrowUp: "M12 19V5M6 11l6-6 6 6",
  bin: "M4.5 6.5h15M9 6.5V4.2h6v2.3M6.5 6.5l.9 13.3h9.2l.9-13.3M10 10.5v5.5M14 10.5v5.5",
  bot: "M6 3.5h12A2.5 2.5 0 0 1 20.5 6v9L15 20.5H6A2.5 2.5 0 0 1 3.5 18V6A2.5 2.5 0 0 1 6 3.5ZM9 9.5v1.6M15 9.5v1.6",
  bots: "M7 4h10a3 3 0 0 1 3 3v7.5L14.5 20H7a3 3 0 0 1-3-3V7a3 3 0 0 1 3-3zM20 14.5h-3a2.5 2.5 0 0 0-2.5 2.5v3M9 9.2v1.6M14 9.2v1.6",
  check: "M5 12.5l4.5 4.5L19 7.5",
  chevronDown: "M6 9l6 6 6-6",
  chevronLeft: "M15 5l-7 7 7 7",
  chevronRight: "M9 6l6 6-6 6",
  clock: `${circle(8.7)}M12 7v5l3.4 2.2`,
  close: "M6 6l12 12M18 6L6 18",
  code: "M8 6l-6 6 6 6m8-12 6 6-6 6",
  computer: `${rect(3, 4, 18, 12, 1.8)}M12 16v4M8.5 20h7`,
  /** Of no kind this app can tell. */
  device: `${rect(4, 4, 16, 16, 2.6)}M12 11.9v.2`,
  die: `${rect(4, 4, 16, 16, 3.4)}M9 9v.1M15 9v.1M12 12v.1M9 15v.1M15 15v.1`,
  drawer: "M3 5h18v14H3zM9 5v14",
  file: "M7 3h7l5 5v12a1 1 0 0 1-1 1H7a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1zM14 3v5h5",
  folder: "M3 7.5A1.8 1.8 0 0 1 4.8 5.7h4.4l2.2 2.5h7.8A1.8 1.8 0 0 1 21 10v7.2a1.8 1.8 0 0 1-1.8 1.8H4.8A1.8 1.8 0 0 1 3 17.2z",
  letter: "M3 5h18v14H3zM3 6l9 7 9-7",
  library: "M4 5h4.5v14.5H4zM8.5 5H13v14.5H8.5zM14.7 6.2l3.6-1 3.3 13.6-3.7.9z",
  link: "M10 14a4 4 0 0 0 5.7 0l3.2-3.2a4 4 0 0 0-5.7-5.7L12 6.3M14 10a4 4 0 0 0-5.7 0l-3.2 3.2a4 4 0 0 0 5.7 5.7l1.2-1.2",
  lock: `${rect(5, 10.5, 14, 9.5, 2.2)}M8.2 10.5V8a3.8 3.8 0 0 1 7.6 0v2.5`,
  more: "M5 12h.2M12 12h.2M19 12h.2",
  network: "M4 9.5a12 12 0 0 1 16 0M7.2 13a7.4 7.4 0 0 1 9.6 0M12 17.5v.2",
  notebook: "M5 5.5h14v10H5zM2.5 19h19",
  pause: "M8.5 5.5v13M15.5 5.5v13",
  pencil: "M4 20l1-4.2L16.2 4.6a1.7 1.7 0 0 1 2.4 0l.8.8a1.7 1.7 0 0 1 0 2.4L8.2 19zM14.2 6.6l3.2 3.2",
  phone: `${rect(7, 2.5, 10, 19, 2.4)}M11 18.4h2`,
  play: "M8 5.2v13.6L18.5 12z",
  plus: "M12 5v14M5 12h14",
  routines: "M12 3.5a8.5 8.5 0 1 1 0 17 8.5 8.5 0 0 1 0-17zM12 7.5V12l-3 2.2",
  send: "M12 15V4m-5 5 5-5 5 5M4.5 15.5v3A1.5 1.5 0 0 0 6 20h12a1.5 1.5 0 0 0 1.5-1.5v-3",
  settings: "M4 8h9M19 8h1M16 5.5a2.5 2.5 0 1 1 0 5 2.5 2.5 0 0 1 0-5zM4 16h1M11 16h9M8 13.5a2.5 2.5 0 1 1 0 5 2.5 2.5 0 0 1 0-5z",
  star: "M12 3l2.8 5.8 6.4.9-4.6 4.5 1.1 6.3-5.7-3-5.7 3 1.1-6.3-4.6-4.5 6.4-.9Z",
  stop: "M8 3h8l5 5v8l-5 5H8l-5-5V8zM12 7v6M12 16v.2",
  strength: "M13 3 5 13.5h6L10 21l8.5-11h-6z",
  search: "M11 18a7 7 0 1 0 0-14 7 7 0 0 0 0 14zM20 20l-4-4",
  tablet: `${rect(4.5, 3, 15, 18, 2.4)}M10.8 17.9h2.4`,
  talk: "M4 5h16v11.5H11L6.5 20v-3.5H4z",
  tasks: "M8 4h9a3 3 0 0 1 3 3v10a3 3 0 0 1-3 3H7a3 3 0 0 1-3-3V7a3 3 0 0 1 3-3zM8.5 12.2l2.5 2.5 4.7-5.2",
  theme: circle(8.7),
  update: "M20.4 10.6A8.6 8.6 0 0 0 5.4 6.6L3.4 8.7M3.4 4v4.7h4.7M3.6 13.4a8.6 8.6 0 0 0 15 4l2-2.1M20.6 20v-4.7h-4.7",
  tv: `${rect(2.5, 5, 19, 12.5, 1.8)}M7 20.5h10`,
} as const;

export type IconName = keyof typeof paths;

/** What of an icon is filled in. */
const filled: Partial<Record<IconName, string>> = { theme: "M12 3.3v17.4A8.7 8.7 0 0 0 12 3.3z" };

export function Icon({ name, size = 24, stroke = 2, className }: { name: IconName; size?: number; stroke?: number; className?: string }) {
  return (
    <svg
      className={className === undefined ? "icon" : `icon ${className}`}
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={stroke}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      focusable="false"
    >
      <path d={paths[name]} />
      {filled[name] !== undefined && <path d={filled[name]} fill="currentColor" />}
    </svg>
  );
}

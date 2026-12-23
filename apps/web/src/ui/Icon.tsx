// Icons on a 24 grid, drawn with round caps and joins.

const rect = (x: number, y: number, w: number, h: number, r: number) =>
  `M${x + r} ${y}h${w - 2 * r}a${r} ${r} 0 0 1 ${r} ${r}v${h - 2 * r}a${r} ${r} 0 0 1 ${-r} ${r}h${2 * r - w}a${r} ${r} 0 0 1 ${-r} ${-r}v${2 * r - h}a${r} ${r} 0 0 1 ${r} ${-r}z`;
const circle = (r: number) => `M12 ${12 - r}a${r} ${r} 0 1 1 0 ${2 * r}a${r} ${r} 0 1 1 0 ${-2 * r}z`;

const paths = {
  arrowLeft: "M19 12H5M11 6l-6 6 6 6",
  arrowUp: "M12 19V5M6 11l6-6 6 6",
  check: "M5 12.5l4.5 4.5L19 7.5",
  chevronDown: "M6 9l6 6 6-6",
  chevronRight: "M9 6l6 6-6 6",
  clock: `${circle(8.7)}M12 7v5l3.4 2.2`,
  close: "M6 6l12 12M18 6L6 18",
  computer: `${rect(3, 4, 18, 12, 1.8)}M12 16v4M8.5 20h7`,
  /** Of no kind this app can tell. */
  device: `${rect(4, 4, 16, 16, 2.6)}M12 11.9v.2`,
  file: "M7 3h7l5 5v12a1 1 0 0 1-1 1H7a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1zM14 3v5h5",
  letter: "M3 5h18v14H3zM3 6l9 7 9-7",
  link: "M10 14a4 4 0 0 0 5.7 0l3.2-3.2a4 4 0 0 0-5.7-5.7L12 6.3M14 10a4 4 0 0 0-5.7 0l-3.2 3.2a4 4 0 0 0 5.7 5.7l1.2-1.2",
  network: "M4 9.5a12 12 0 0 1 16 0M7.2 13a7.4 7.4 0 0 1 9.6 0M12 17.5v.2",
  notebook: "M5 5.5h14v10H5zM2.5 19h19",
  phone: `${rect(7, 2.5, 10, 19, 2.4)}M11 18.4h2`,
  plus: "M12 5v14M5 12h14",
  stop: "M8 3h8l5 5v8l-5 5H8l-5-5V8zM12 7v6M12 16v.2",
  search: "M11 18a7 7 0 1 0 0-14 7 7 0 0 0 0 14zM20 20l-4-4",
  tablet: `${rect(4.5, 3, 15, 18, 2.4)}M10.8 17.9h2.4`,
  theme: circle(8.7),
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

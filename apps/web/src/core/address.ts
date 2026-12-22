/**
 * Where the service is, from the first of `configured` that says something: a WebSocket address,
 * or an address or a path on the page's own host, which takes the page's security with it. Null
 * when none does, or when it is not an address a socket opens.
 */
export function serviceAddress(configured: readonly (string | null | undefined)[], page: string): string | null {
  const chosen = configured.map((c) => c?.trim()).find((c) => c !== undefined && c !== "");
  if (chosen === undefined || !URL.canParse(chosen, page)) return null;
  const url = new URL(chosen, page);
  url.protocol = url.protocol.replace(/^http/, "ws");
  url.hash = ""; // a socket refuses an address with one
  return url.protocol === "ws:" || url.protocol === "wss:" ? url.href : null;
}

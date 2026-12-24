// A page that loads itself again on another version says so once it is back. This tab alone remembers it, and until then only.
const KEY = "foldbots.updated";

export function noteArrival(): void {
  try {
    sessionStorage.setItem(KEY, "1");
  } catch {
    // It comes back without a word.
  }
}

/** Whether this page came that way. It says so once. */
export function takeArrival(): boolean {
  try {
    const came = sessionStorage.getItem(KEY) !== null;
    sessionStorage.removeItem(KEY);
    return came;
  } catch {
    return false;
  }
}

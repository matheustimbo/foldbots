// How the owner's devices are laid out, which this browser remembers.
export type DeviceOrder = "use" | "author";

const KEY = "foldbots.deviceOrder";

/** A browser that keeps nothing starts at the first. */
export function deviceOrder(): DeviceOrder {
  try {
    return localStorage.getItem(KEY) === "author" ? "author" : "use";
  } catch {
    return "use";
  }
}

export function keepDeviceOrder(order: DeviceOrder): void {
  try {
    localStorage.setItem(KEY, order);
  } catch {
    // Kept for this visit only.
  }
}

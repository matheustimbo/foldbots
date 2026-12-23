import { createContext, useContext } from "react";

/** How long the page says in passing what was just done, in ms. */
export const TOAST_MS = 3200;

/** Says `text` in passing, over whatever is on screen. */
export type Say = (text: string, ms?: number) => void;

export const ToastContext = createContext<Say>(() => {});
export const useToast = (): Say => useContext(ToastContext);

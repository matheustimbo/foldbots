// Text that is drawn again in another font has its lines elsewhere, so what the owner saw of a request
// would not count any more, and they would have to read it twice. It is not drawn before its fonts are here.
import { useEffect, useState } from "react";

/** After this long the text shows in the fonts there are. The owner must be able to refuse. */
export const FONTS_WITHIN_MS = 3_000;

/** Every font of the page that has the characters of `text`. One that does not come changes nothing. */
const fontsOf = (text: string) => Promise.allSettled([...new Set([...document.fonts].map((face) => `${face.weight.split(" ")[0] ?? ""} 16px ${face.family}`))].map((font) => document.fonts.load(font, text)));

/** Whether `text` can be drawn once and stay so. */
export function useFontsFor(text: string | undefined): boolean {
  const [ready, setReady] = useState<string>();
  useEffect(() => {
    if (text === undefined || !("fonts" in document)) return;
    let wanted = true;
    const show = () => {
      if (wanted) setReady(text);
    };
    const timer = setTimeout(show, FONTS_WITHIN_MS);
    void fontsOf(text).then(show);
    return () => {
      wanted = false;
      clearTimeout(timer);
    };
  }, [text]);
  return !("fonts" in document) || ready === text;
}

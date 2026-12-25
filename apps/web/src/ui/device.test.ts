// @vitest-environment node
import { describe, expect, it } from "vitest";
import { deviceName } from "./device.ts";

const MOZILLA = "Mozilla/5.0";
const CHROME = "AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0";

describe("what a device calls itself", () => {
  it.each([
    ["Chrome no Linux", `${MOZILLA} (X11; Linux x86_64) ${CHROME} Safari/537.36`, 0],
    ["Chrome no Android", `${MOZILLA} (Linux; Android 10; K) ${CHROME} Mobile Safari/537.36`, 5],
    ["Samsung Internet no Android", `${MOZILLA} (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) SamsungBrowser/28.0 Chrome/130.0.0.0 Mobile Safari/537.36`, 5],
    ["Edge no Windows", `${MOZILLA} (Windows NT 10.0; Win64; x64) ${CHROME} Safari/537.36 Edg/140.0.0.0`, 0],
    ["Opera no Windows", `${MOZILLA} (Windows NT 10.0; Win64; x64) ${CHROME} Safari/537.36 OPR/120.0.0.0`, 0],
    ["Firefox no Mac", `${MOZILLA} (Macintosh; Intel Mac OS X 10.15; rv:140.0) Gecko/20100101 Firefox/140.0`, 0],
    ["Safari no Mac", `${MOZILLA} (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15`, 0],
    ["Safari no iPad", `${MOZILLA} (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15`, 5],
    ["Safari no iPhone", `${MOZILLA} (iPhone; CPU iPhone OS 18_7 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Mobile/15E148 Safari/604.1`, 5],
    ["Chrome no iPhone", `${MOZILLA} (iPhone; CPU iPhone OS 18_7 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) CriOS/140.0.0.0 Mobile/15E148 Safari/604.1`, 5],
    ["Chrome no Chromebook", `${MOZILLA} (X11; CrOS x86_64 14541.0.0) ${CHROME} Safari/537.36`, 0],
    ["Navegador", "", 0],
    ["Navegador no Linux", "Something (Linux)", 0],
  ])("%s", (name, userAgent, maxTouchPoints) => {
    expect(deviceName({ userAgent, maxTouchPoints })).toBe(name);
    expect(name.length).toBeLessThanOrEqual(40);
  });
});

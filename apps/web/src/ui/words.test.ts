// Two refusals mean one thing of a message or of a bot, and another of a routine: each place says its own.
import { BotId, CommandId } from "@foldbots/client-contract";
import { describe, expect, it } from "vitest";
import { initialState } from "../core/model.ts";
import { failedEditText } from "./making.ts";
import { notSentText, refusalText } from "./words.ts";

describe("a refusal", () => {
  it("promises that the text stays only of a message", () => {
    expect(notSentText("spaceFull")).toBe("Não enviada. O espaço está cheio. O texto continua aqui para você enviar quando houver lugar.");
    expect(refusalText("spaceFull")).toBe("O espaço está cheio. Tente de novo quando houver lugar.");
  });

  it("names the bot and another device only of the notices of a bot's folder", () => {
    const command = { type: "editBot", botId: BotId("bot-1") } as const;
    const edited = failedEditText(initialState, { commandId: CommandId("c-1"), command, status: "failed", refusal: "noticesFull" });
    expect(edited.says).toBe("Há avisos demais deste bot esperando. Dispense alguns em outro aparelho.");
    expect(refusalText("noticesFull")).toBe("Há avisos demais esperando. Dispense alguns antes.");
  });

  it("does not say that a bot left a channel that may be gone", () => {
    expect(refusalText("botNotInChannel")).toBe("O bot não está nessa conversa, ou ela não existe mais.");
  });
});

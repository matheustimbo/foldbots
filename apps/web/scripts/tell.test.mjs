import assert from "node:assert/strict";
import { test } from "node:test";
import { tellable } from "./tell.mjs";

test("the code of a link is in nothing that a failed flow prints", () => {
  const code = "shVd-4nOcaYohc_vEyFtQ7";
  // As the owner reads it on the page, as a failed navigation quotes it, and as two that are not equal are shown.
  const said = [`Copiar\nhttp://127.0.0.1:33703/pair#${code}\nServe para um`, `page.goto: net::ERR_ABORTED at https://machine.example/pair#${code}`, `+ 'http://127.0.0.1:1/pair#${code}'\n- "/pair%23${code}"`];
  for (const text of said) {
    const told = tellable(text);
    assert.ok(!told.includes(code.slice(0, 6)) && !told.includes(code.slice(-6)), "a part of the code is left");
  }
  assert.equal(tellable(said[0]), "Copiar\nhttp://127.0.0.1:33703/pair#…\nServe para um", "the rest stays, to say what failed");
});

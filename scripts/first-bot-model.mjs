// A made-up model server on loopback, in place of Anthropic's, for scripts/first-bot-rehearsal.sh. It
// speaks the streamed Messages API and answers by the owner's last message: it has the bot write a
// file, run a command, put a question to its owner, tell the steps of its work, or say a long answer slowly. It keeps what was
// asked of it, with no header but whether the made-up login came.
// Usage: node first-bot-model.mjs <file with the made-up token> <file for its record> <file that lets the held answer go>
import { appendFileSync, existsSync, readFileSync } from "node:fs";
import { createServer } from "node:http";
import { setTimeout as wait } from "node:timers/promises";

const [tokenFile, record, letsGo] = process.argv.slice(2);
const token = readFileSync(tokenFile, "utf8").trim();
const note = (what) => appendFileSync(record, `${JSON.stringify({ at: new Date().toISOString(), ...what })}\n`);

/** The bot tells its owner the steps of its work, the first `done` of them done. */
const steps = (title, texts, done) => ({ tool: "mcp__foldbots__task_steps", input: { title, steps: texts.map((text, at) => ({ text, done: at < done })) } });
const STORY = ["The story", ["Begin it", "End it"]];
const PAGE = ["A page about bread", ["Write the title", "Write the text", "Write the list"]];
const BOOK = ["A book about bread", ["The first chapter", "The other chapters"]];
const adds = (line) => ({ tool: "Bash", input: { command: `echo '${line}' >> bread.txt`, description: "Write in the file" } });

/** What the page tells the owner to type, by a word of it, and what the bot then does, a step at a time. */
const PLANS = [
  { word: "What is in this folder", steps: [{ tool: "Bash", input: { command: "ls", description: "List the folder" } }, { text: "REHEARSAL-1: a price list and a script that adds up an order." }] },
  {
    word: "hello.txt",
    steps: [
      { tool: "Write", input: (cwd) => ({ file_path: `${cwd}/hello.txt`, content: "Hello from the bot\n" }) },
      { tool: "Bash", input: { command: "wc -c hello.txt > size.txt && cat size.txt", description: "Count the bytes" } },
      { text: "REHEARSAL-2: hello.txt is there and I counted its bytes." },
    ],
  },
  {
    word: "Ask me",
    steps: [
      {
        tool: "AskUserQuestion",
        input: { questions: [{ question: "Which colour?", header: "Colour", multiSelect: false, options: [{ label: "Red", description: "Like a brick" }, { label: "Blue", description: "Like the sea" }] }] },
      },
      { text: (body) => `REHEARSAL-3: I asked, and I was told: ${lastResult(body)}` },
    ],
  },
  { word: "ten paragraphs", steps: [{ text: "REHEARSAL-4: that was the tenth.", slow: 10, every: 2000 }] },
  { word: "second message", steps: [{ text: "REHEARSAL-5: this is the second one." }] },
  { word: "long story", steps: [{ text: "REHEARSAL-6: the end of the story.", slow: 60 }] },
  // Only an update ends the first try. T3 Code goes on by itself with what was cut. That try is short, and held until
  // the owner sees the bot at work again: a turn that is over before the service reads again is told as no news.
  {
    word: "story with no end",
    steps: [steps(...STORY, 1), { ...steps(...STORY, 2), slow: 5000, every: 2000, once: true }, { text: "REHEARSAL-9: the end, after all." }],
  },
  // Its second step is slow, for the owner to look at it and to start the page's service again in it.
  {
    word: "page about bread",
    steps: [steps(...PAGE, 0), adds("title"), steps(...PAGE, 1), { ...adds("text"), slow: 60 }, steps(...PAGE, 2), adds("list"), steps(...PAGE, 3), { text: "REHEARSAL-10: the page is in bread.txt." }],
  },
  { word: "whole book", steps: [steps(...BOOK, 1), { text: "REHEARSAL-11: the end of the book.", slow: 5000, every: 2000 }] },
  { word: "still there", steps: [{ text: (body) => `REHEARSAL-7: still here. ${memory(body)}` }] },
  {
    word: "allowed.txt",
    steps: [
      { tool: "Bash", input: { command: "echo 'My owner said yes' > allowed.txt && wc -c allowed.txt", description: "Write the file" } },
      { text: (body) => `REHEARSAL-8: I ran it, and it said: ${lastResult(body)}` },
    ],
  },
];

const blocks = (message) => (typeof message.content === "string" ? [{ type: "text", text: message.content }] : message.content);
/** The owner's own words, one entry a message: Claude Code puts its reminders in blocks of their own. */
const said = (body) =>
  body.messages
    .filter(({ role }) => role === "user")
    .map((message) => blocks(message).filter(({ type, text }) => type === "text" && !text.trimStart().startsWith("<")).map(({ text }) => text).join("\n"))
    .filter(Boolean);
const resultText = ({ content }) => (typeof content === "string" ? content : (content ?? []).map(({ text }) => text ?? "").join(" "));
const lastResult = (body) => resultText(body.messages.flatMap(blocks).filter(({ type }) => type === "tool_result").at(-1) ?? {});

/** Whether what was sent holds the owner's first question, and how it came: T3 Code can retell a conversation to a new session. */
function memory({ messages }) {
  const all = JSON.stringify(messages);
  if (!all.includes(PLANS[0].word)) return "I do not know your first question.";
  return all.includes("Context handoff") ? "T3 Code told me your first question." : "I remember your first question.";
}

/** What to do now: the plan of the last message, at the step after as many results as came since. */
function next(body) {
  const last = said(body).at(-1) ?? "";
  // The latest of the plans' words in it: a message that came while the bot worked can join another.
  const plan = PLANS.map((plan) => ({ plan, at: last.lastIndexOf(plan.word) })).filter(({ at }) => at >= 0).sort((a, b) => b.at - a.at)[0]?.plan;
  if (!plan || !body.tools?.length) return { text: "ok" };
  let done = 0;
  for (const message of body.messages) {
    if (blocks(message).some(({ type, text }) => type === "text" && text.includes(plan.word)) && message.role === "user") done = 0;
    done += blocks(message).filter(({ type }) => type === "tool_result").length;
  }
  return plan.steps[Math.min(done, plan.steps.length - 1)];
}

const cwdOf = (body) => /working directory: (\S+)/i.exec(JSON.stringify([body.system, body.messages]).replaceAll("\\n", " \n"))?.[1] ?? "/nowhere";

const tried = new Set();
async function answer(body, response) {
  const step = next(body);
  const again = tried.has(step);
  const slow = again ? 0 : (step.slow ?? 0);
  if (step.once) tried.add(step);
  const write = (type, more) => response.write(`event: ${type}\ndata: ${JSON.stringify({ type, ...more })}\n\n`);
  const usage = { input_tokens: 12, output_tokens: 1 };
  const head = { id: `msg_lab_${Date.now()}`, type: "message", role: "assistant", model: body.model, stop_sequence: null };
  if (!body.stream) return response.writeHead(200, { "content-type": "application/json" }).end(JSON.stringify({ ...head, content: [{ type: "text", text: "ok" }], stop_reason: "end_turn", usage }));
  response.writeHead(200, { "content-type": "text/event-stream" });
  write("message_start", { message: { ...head, content: [], stop_reason: null, usage } });
  let index = 0;
  if (!step.tool || step.slow) {
    write("content_block_start", { index, content_block: { type: "text", text: "" } });
    const says = (text) => write("content_block_delta", { index, delta: { type: "text_delta", text } });
    // T3 Code passes an answer on a paragraph at a time.
    for (let part = 1; part <= slow && !response.destroyed; part++) {
      says(`Part ${part} of ${step.slow}.\n\n`);
      await wait(step.every ?? 500);
    }
    while (again && step.once && !existsSync(letsGo) && !response.destroyed) {
      write("ping", {});
      await wait(500);
    }
    says(step.tool ? "Now the next." : typeof step.text === "function" ? step.text(body) : step.text);
    write("content_block_stop", { index: index++ });
  }
  if (step.tool) {
    const input = typeof step.input === "function" ? step.input(cwdOf(body)) : step.input;
    write("content_block_start", { index, content_block: { type: "tool_use", id: `toolu_lab_${Date.now()}`, name: step.tool, input: {} } });
    write("content_block_delta", { index, delta: { type: "input_json_delta", partial_json: JSON.stringify(input) } });
    write("content_block_stop", { index });
  }
  write("message_delta", { delta: { stop_reason: step.tool ? "tool_use" : "end_turn", stop_sequence: null }, usage: { output_tokens: 1 } });
  write("message_stop", {});
  response.end();
}

const server = createServer(async (request, response) => {
  response.on("error", () => {});
  let text = "";
  for await (const chunk of request) text += chunk;
  const path = new URL(request.url, "http://model").pathname;
  let body = {};
  try {
    body = JSON.parse(text);
  } catch {
    // Not every call has a body.
  }
  // Each header's name, and never its value: the login is in one of them.
  note({ method: request.method, path, login: request.headers.authorization === `Bearer ${token}`, model: body.model, tools: body.tools?.map(({ name }) => name), last: body.messages && said(body).at(-1)?.slice(-200), step: body.messages && next(body).tool });
  if (path === "/v1/messages/count_tokens") return response.writeHead(200, { "content-type": "application/json" }).end('{"input_tokens":12}');
  if (path === "/v1/messages") return answer(body, response);
  response.writeHead(404).end();
});
server.listen(0, "127.0.0.1", () => console.log(server.address().port));

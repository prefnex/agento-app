// Plays the app towards a server, to try work sessions (P027) with a real model and
// without windows. The commands are carried out by the app's own native code: see
// `src-tauri/src/work/trial.rs`, which has to run with the same folder.
//
//   node scripts/work_trial.mjs <folder with `token.json`> "<message>" [--allow]
//
// `steps` and `answers` are named pipes there (`mkfifo`), and `token.json` holds
// `{ "server", "token", "userId" }`. It approves the session itself, and refuses
// every other question unless `--allow` is there.
import { createReadStream, createWriteStream, readFileSync } from "node:fs";
import { createInterface } from "node:readline";

const DATA = /^data: ?(.*)$/m;
const [folder, text, flag] = process.argv.slice(2);
const { server, token, userId } = JSON.parse(
  readFileSync(`${folder}/token.json`, "utf8")
);
const isAllowing = flag === "--allow";
const started = Date.now();
const log = (line) =>
  console.log(
    `${String(Math.round((Date.now() - started) / 1000)).padStart(4)}s ${line}`
  );
const cut = (value, most = 400) => {
  const line = String(value ?? "").replaceAll(/\s+/g, " ");
  return line.length > most ? `${line.slice(0, most)}…` : line;
};

async function request(method, path, body) {
  const answer = await fetch(`${server}/api/v1${path}`, {
    body: body && JSON.stringify(body),
    headers: {
      Accept: "application/json",
      Authorization: `Bearer ${token}`,
      "Content-Type": "application/json",
      "X-Agento-Client": "app/1.0.0; os=linux",
    },
    method,
    // A server that restarted never answers what it was asked before.
    signal: AbortSignal.timeout(20_000),
  });
  const said = await answer.text();
  if (!answer.ok) {
    throw new Error(`${method} ${path}: ${answer.status} ${cut(said)}`);
  }
  return said ? JSON.parse(said).data : null;
}

const steps = createWriteStream(`${folder}/steps`);
const answers = createInterface({
  input: createReadStream(`${folder}/answers`),
})[Symbol.asyncIterator]();

let place = `${folder}/project`;
let session = null;
async function carryOut(id) {
  const command = await request(
    "POST",
    `/screen-control/commands/${id}/take`
  ).catch(() => null);
  if (!command) {
    return;
  }
  session ??= (await request("GET", "/screen-control/session")).session;
  place = session?.folder?.startsWith("/") ? session.folder : place;
  const { type, ...rest } = command.action;
  log(
    `→ ${type} ${cut(JSON.stringify(rest), 700)}${command.note ? `  «${command.note}»` : ""}`
  );
  steps.write(`${JSON.stringify({ action: command.action, folder: place })}\n`);
  const answer = JSON.parse((await answers.next()).value);
  log(
    `← ${answer.status} ${answer.reason ?? ""} ${cut(answer.text ?? (answer.image && "[picture]"))}`
  );
  await request("POST", `/screen-control/commands/${id}/result`, answer);
}

let last = Promise.resolve();
async function listen() {
  const uid = crypto.randomUUID();
  const answer = await fetch(`${server}/api/v1/live?uid=${uid}`, {
    headers: { Accept: "text/event-stream", Authorization: `Bearer ${token}` },
  });
  let isSubscribed = false;
  let seen = "";
  for await (const part of answer.body.pipeThrough(new TextDecoderStream())) {
    if (!isSubscribed) {
      isSubscribed = true;
      await request("POST", "/live/subscribe", {
        channel: `users/${userId}/live`,
        uid,
      });
      log("connected");
    }
    seen += part;
    const frames = seen.split("\n\n");
    seen = frames.pop();
    for (const frame of frames) {
      const data = DATA.exec(frame)?.[1];
      const payload = data && JSON.parse(data).payload;
      if (payload?.type === "device.command") {
        last = last
          .then(() => carryOut(payload.commandId))
          .catch((error) => log(error));
      }
    }
  }
}

listen();
await new Promise((resolve) => setTimeout(resolve, 1500));
await request("PUT", "/settings/security/screen-control", {
  support: "unsupported",
  system: { os: "Linux" },
  workEnabled: true,
});
const chats = await request("GET", "/conversations");
const chat = chats.find(({ kind }) => kind === "main") ?? chats[0];
const known = new Set(
  (await request("GET", `/conversations/${chat.id}/messages`)).messages.map(
    ({ id }) => id
  )
);
await request("POST", `/conversations/${chat.id}/messages`, {
  clientMessageId: crypto.randomUUID(),
  text,
});
log(`sent: ${cut(text, 200)}`);

const answered = new Set();
let quiet = 0;
while (quiet < 12) {
  await new Promise((resolve) => setTimeout(resolve, 2500));
  const { messages } = await request(
    "GET",
    `/conversations/${chat.id}/messages`
  );
  for (const { id, role, content, card } of messages) {
    if (
      card?.type === "approval" &&
      card.status === "pending" &&
      !answered.has(card.id)
    ) {
      answered.add(card.id);
      const isStart = card.actionType === "work_on_computer";
      const decision = isStart || isAllowing ? "approve" : "reject";
      log(
        `approval ${card.actionType}: ${cut(JSON.stringify(card.details))} → ${decision}`
      );
      await request("POST", `/approvals/${card.id}/decide`, { decision });
      quiet = 0;
    }
    if (!known.has(id) && role !== "user" && content) {
      known.add(id);
      log(`ASSISTANT: ${content}`);
      quiet = 0;
    }
  }
  const now = (await request("GET", "/screen-control/session")).session;
  quiet = now ? 0 : quiet + 1;
}
steps.end();
// `exit` would wait for the pipe, which nobody writes to any more.
process.kill(process.pid);

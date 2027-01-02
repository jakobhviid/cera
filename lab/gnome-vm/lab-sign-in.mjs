#!/usr/bin/env node
// Signs one of Cera's lab Proton accounts in on Proton's own sign-in page, for the address Cera opened (its Sign In…
// or Add Account…), and presses Confirm: for a lab VM or the Flatpak when the Paseo browser has no lab session
// (.claude/skills/lab-desktop-vm, "Signing in"). Only the lab's accounts, never a person's (AGENTS.md).
//
//   lab/gnome-vm/lab-sign-in.sh A|B        the wrapper: takes the address from the VM, runs this, says what happened
//   node lab-sign-in.mjs A|B [<address>] [--look] [--shots <folder>]     (or the address in CERA_LAB_ADDRESS)
//
// It reads the account's user name, password and authenticator secret from `.env.local` (CERA_LAB_A_* or CERA_LAB_B_*;
// the main checkout's, found through git, or the file CERA_LAB_ENV names) as it runs, types them into the page through
// the browser's debugging protocol, makes the authenticator code itself, and PRINTS NOTHING OF THEM: its output is the
// step it is at ("credentials", "two-factor", "confirm", "done") and nothing from the page. Never a password, a code,
// a secret or a token in its arguments, its output or a log. `--look` loads the page and lists its controls by kind
// and label, typing nothing (to see a form Proton has changed). `--shots` keeps a screenshot of each step in a folder
// of yours (a screenshot may show the user name: keep it out of the repository, and delete it).
//
// It stops at once, never trying again, when Proton asks for a human check (a CAPTCHA) or says the sign-in failed or
// is limited: every sign-in counts against Proton's rate (AGENTS.md), so it is used sparingly, once per account per
// run, and a kept session is reused.
//
// The browser is a Chromium headless shell: Playwright's in ~/.cache/ms-playwright, or CERA_LAB_CHROME. Where the
// machine lacks its libraries it runs in the build toolbox (`toolbox run -c cera`, which needs `nss` and `nspr`):
// CERA_LAB_TOOLBOX=cera (the wrapper sets it), or empty for none. No npm package is needed.

import { spawn, execFileSync } from "node:child_process";
import { createHmac } from "node:crypto";
import { existsSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync, mkdirSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const args = process.argv.slice(2);
const flag = (name) => args.includes(name);
const option = (name) => (args.includes(name) ? args[args.indexOf(name) + 1] : undefined);
const positional = args.filter((arg, at) => !arg.startsWith("--") && args[at - 1] !== "--shots");
// The address may come in CERA_LAB_ADDRESS instead of an argument, so it stays out of the process list (its fragment
// holds the key Cera made for this sign-in).
const which = positional[0];
const address = positional[1] ?? process.env.CERA_LAB_ADDRESS;
if (!["A", "B"].includes(which) || !address) {
  console.error("usage: lab-sign-in.mjs A|B <address> [--look] [--shots <folder>]");
  process.exit(2);
}
const look = flag("--look");
const shots = option("--shots");
if (shots) mkdirSync(shots, { recursive: true });

// Proton's own page only: the address Cera opened is an account.proton.me link.
const target = new URL(address);
if (target.protocol !== "https:" || target.hostname !== "account.proton.me") {
  console.error("lab-sign-in: that is not a sign-in address of account.proton.me");
  process.exit(2);
}

const say = (line) => console.log(`lab-sign-in: ${line}`);
// A refusal to go on: thrown, so the browser is closed on the way out.
const fail = (line) => {
  throw new Error(line);
};

// The lab's file, never printed.
function envFile() {
  if (process.env.CERA_LAB_ENV) return process.env.CERA_LAB_ENV;
  const here = dirname(fileURLToPath(import.meta.url));
  const candidates = [];
  try {
    const common = execFileSync("git", ["rev-parse", "--path-format=absolute", "--git-common-dir"], { cwd: here, encoding: "utf8" }).trim();
    candidates.push(join(dirname(common), ".env.local"));
  } catch {}
  candidates.push(resolve(here, "../../.env.local"));
  return candidates.find((path) => existsSync(path));
}
function lab() {
  const path = envFile();
  if (!path) fail("no .env.local found (the main checkout's, or CERA_LAB_ENV)");
  const values = {};
  for (const line of readFileSync(path, "utf8").split("\n")) {
    const match = /^\s*([A-Z0-9_]+)=(.*)$/.exec(line);
    if (match) values[match[1]] = match[2].replace(/^(["'])(.*)\1$/, "$2");
  }
  const get = (name) => values[`CERA_LAB_${which}_${name}`];
  const made = { user: get("USER"), password: get("PASSWORD"), secret: get("TOTP_SECRET") };
  if (!made.user || !made.password) fail(`.env.local has no user and password for lab ${which}`);
  return made;
}

// RFC 6238: the authenticator's six digits for now, from a base32 secret.
function totp(secret) {
  const alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
  let bits = "";
  for (const letter of secret.replace(/[\s=-]/g, "").toUpperCase()) bits += alphabet.indexOf(letter).toString(2).padStart(5, "0");
  const key = Buffer.from(bits.match(/.{8}/g).map((byte) => parseInt(byte, 2)));
  const counter = Buffer.alloc(8);
  counter.writeBigUInt64BE(BigInt(Math.floor(Date.now() / 30000)));
  const mac = createHmac("sha1", key).update(counter).digest();
  const offset = mac[mac.length - 1] & 15;
  const code = (mac.readUInt32BE(offset) & 0x7fffffff) % 1_000_000;
  return String(code).padStart(6, "0");
}

// The browser.
let chrome;
let profile;
let browserSocket = "";
// Closes the browser through its own protocol (killing the `toolbox run` that started it leaves the browser running),
// then removes its profile.
async function close() {
  if (browserSocket) {
    const socket = browserSocket;
    browserSocket = "";
    try {
      const ws = new WebSocket(socket);
      await new Promise((open, broke) => {
        ws.onopen = open;
        ws.onerror = broke;
      });
      ws.send(JSON.stringify({ id: 1, method: "Browser.close" }));
      await sleep(500);
    } catch {}
  }
  try {
    chrome?.kill();
  } catch {}
  if (profile) {
    await sleep(300);
    rmSync(profile, { recursive: true, force: true });
    profile = undefined;
  }
}

function chromePath() {
  if (process.env.CERA_LAB_CHROME) return process.env.CERA_LAB_CHROME;
  const base = join(homedir(), ".cache", "ms-playwright");
  const shells = existsSync(base) ? readdirSync(base).filter((name) => name.startsWith("chromium_headless_shell")).sort().reverse() : [];
  for (const shell of shells) {
    const path = join(base, shell, "chrome-headless-shell-linux64", "chrome-headless-shell");
    if (existsSync(path)) return path;
  }
  fail("no Chromium headless shell (Playwright's, or CERA_LAB_CHROME)");
}

async function launch() {
  profile = mkdtempSync(join(tmpdir(), "cera-lab-sign-in-"));
  const toolbox = process.env.CERA_LAB_TOOLBOX ?? "cera";
  const browser = [chromePath(), "--headless", "--no-sandbox", "--disable-gpu", "--remote-debugging-port=0", `--user-data-dir=${profile}`, "--window-size=1100,900", "about:blank"];
  const [command, ...rest] = toolbox ? ["toolbox", "run", "-c", toolbox, ...browser] : browser;
  chrome = spawn(command, rest, { stdio: ["ignore", "ignore", "pipe"] });
  return await new Promise((done, broke) => {
    let seen = "";
    const timer = setTimeout(() => broke(new Error("the browser did not start")), 30000);
    chrome.stderr.on("data", (chunk) => {
      seen += chunk;
      const match = /DevTools listening on (ws:\/\/([^/]+)\/\S+)/.exec(seen);
      if (match) {
        clearTimeout(timer);
        browserSocket = match[1];
        done(match[2]);
      }
    });
    chrome.on("exit", () => broke(new Error("the browser stopped")));
  });
}

// The debugging protocol, on the page's own socket.
async function connect(hostPort) {
  let page;
  for (let tries = 0; tries < 20 && !page; tries++) {
    const list = await (await fetch(`http://${hostPort}/json/list`)).json();
    page = list.find((one) => one.type === "page");
    if (!page) await sleep(250);
  }
  if (!page) fail("the browser has no page");
  const socket = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((open, broke) => {
    socket.onopen = open;
    socket.onerror = () => broke(new Error("no debugging socket"));
  });
  let next = 0;
  const waiting = new Map();
  socket.onmessage = (message) => {
    const data = JSON.parse(message.data);
    if (data.id && waiting.has(data.id)) {
      const [done, broke] = waiting.get(data.id);
      waiting.delete(data.id);
      data.error ? broke(new Error(data.error.message)) : done(data.result);
    }
  };
  const send = (method, params = {}) =>
    new Promise((done, broke) => {
      const id = ++next;
      waiting.set(id, [done, broke]);
      socket.send(JSON.stringify({ id, method, params }));
    });
  await send("Page.enable");
  await send("Runtime.enable");
  return { send };
}

const sleep = (ms) => new Promise((done) => setTimeout(done, ms));

// What the page has: its visible controls by kind, never a value or text that could hold an address.
const SURVEY = `(() => {
  const visible = (el) => { const box = el.getBoundingClientRect(); const style = getComputedStyle(el); return box.width > 0 && box.height > 0 && style.visibility !== "hidden" && style.display !== "none"; };
  const inputs = [...document.querySelectorAll("input, textarea")].filter(visible).map((el) => ({ type: el.type, id: el.id, name: el.name, auto: el.autocomplete, label: (el.labels?.[0]?.innerText || el.getAttribute("aria-label") || "").slice(0, 40) }));
  const buttons = [...document.querySelectorAll("button, [role=button], a.button")].filter(visible).map((el) => ({ text: (el.innerText || el.getAttribute("aria-label") || "").trim().slice(0, 40), type: el.type || "", disabled: el.disabled === true }));
  const text = (document.body?.innerText || "").toLowerCase();
  const captcha = !!document.querySelector('iframe[src*="captcha" i], iframe[title*="captcha" i], iframe[src*="human" i]') || /human verification|verify you are human|captcha/.test(text);
  const error = /incorrect password|wrong password|too many|try again later|rate limit|temporarily|something went wrong|invalid/.test(text) && !captcha;
  const done = /you can now close|you can close this|signed in|all set|return to the app|successfully/.test(text);
  return { inputs, buttons, captcha, error, done, path: location.pathname };
})()`;

async function survey(page) {
  const { result } = await page.send("Runtime.evaluate", { expression: SURVEY, returnByValue: true });
  return result.value;
}

// Puts the focus on the first visible control the selector finds, selecting what is in it, and types `text` there.
async function type(page, selector, text) {
  const { result } = await page.send("Runtime.evaluate", {
    expression: `(() => { const el = [...document.querySelectorAll(${JSON.stringify(selector)})].find((one) => { const box = one.getBoundingClientRect(); return box.width > 0 && box.height > 0; }); if (!el) return false; el.focus(); el.select?.(); return true; })()`,
    returnByValue: true,
  });
  if (!result.value) return false;
  await page.send("Input.insertText", { text });
  return true;
}

// Presses the first visible enabled button whose label matches, else the form's submit.
async function press(page, pattern) {
  const { result } = await page.send("Runtime.evaluate", {
    expression: `(() => { const pattern = new RegExp(${JSON.stringify(pattern)}, "i"); const ok = (el) => { const box = el.getBoundingClientRect(); return box.width > 0 && box.height > 0 && !el.disabled; };
      const one = [...document.querySelectorAll("button, [role=button]")].filter(ok).find((el) => pattern.test((el.innerText || el.getAttribute("aria-label") || "").trim()));
      if (!one) return false; one.click(); return true; })()`,
    returnByValue: true,
  });
  return result.value;
}

async function shot(page, name) {
  if (!shots) return;
  const { data } = await page.send("Page.captureScreenshot", { format: "png" });
  writeFileSync(join(shots, `${name}.png`), Buffer.from(data, "base64"));
}

const find = (state, test) => state.inputs.some(test);
const isUser = (input) => /username|email/i.test(`${input.id} ${input.name} ${input.auto}`) || (input.type === "text" && /user|email|address/i.test(input.label));
const isPassword = (input) => input.type === "password";
const isCode = (input) => /one-time-code|totp|twofa|two-fa/i.test(`${input.id} ${input.name} ${input.auto}`) || /code/i.test(input.label);

async function main() {
  const hostPort = await launch();
  const page = await connect(hostPort);
  const account = look ? null : lab();
  await page.send("Page.navigate", { url: address });
  say(`the page is loading (lab ${which})`);
  let step = "";
  let typed = { credentials: false, code: false, confirm: false };
  let lastCode = "";
  const give = Date.now() + 180_000;
  while (Date.now() < give) {
    await sleep(1500);
    let state;
    try {
      state = await survey(page);
    } catch {
      continue;
    }
    if (look) {
      say(`controls: ${JSON.stringify({ inputs: state.inputs.map(({ type, id, name, auto, label }) => ({ type, id, name, auto, label })), buttons: state.buttons.map((one) => one.text) })}`);
      await shot(page, "look");
      return;
    }
    if (state.captcha) fail("Proton asks for a human check: stopping, never trying again in a loop");
    if (state.done && typed.confirm) {
      say("done");
      return;
    }
    if (find(state, isCode) && !find(state, isPassword)) {
      if (step !== "two-factor") {
        step = "two-factor";
        say("two-factor");
        await shot(page, "two-factor");
      }
      // A code is used once: a new one only when the last has gone, never the same twice.
      if (!account.secret) fail(`.env.local has no authenticator secret for lab ${which}`);
      const code = totp(account.secret);
      if (code !== lastCode) {
        // Not in the last two seconds of its period, so it does not run out on the way.
        if (30 - ((Date.now() / 1000) % 30) < 3) continue;
        if (await type(page, "input", code)) {
          lastCode = code;
          typed.code = true;
          await press(page, "^(authenticate|verify|continue|sign in)");
        }
      }
      continue;
    }
    if (find(state, isPassword) && !typed.credentials) {
      step = "credentials";
      say("credentials");
      await shot(page, "credentials");
      if (find(state, isUser)) await type(page, 'input[id="username"], input[autocomplete="username"], input[type="email"], input[type="text"]', account.user);
      await type(page, 'input[type="password"]', account.password);
      typed.credentials = true;
      await press(page, "^(sign in|log in|continue|next)");
      continue;
    }
    if (find(state, isUser) && !find(state, isPassword) && !typed.credentials) {
      // A form that asks for the name first.
      await type(page, 'input[id="username"], input[autocomplete="username"], input[type="email"], input[type="text"]', account.user);
      await press(page, "^(continue|next|sign in)");
      continue;
    }
    if (state.error && typed.credentials) fail("Proton did not accept the sign-in (an error is on the page): stopping, never trying again in a loop");
    // The confirm page of the desktop sign-in: a button, asked once.
    if (!typed.confirm && state.buttons.some((one) => /^confirm\b/i.test(one.text)) && !find(state, isPassword) && !find(state, isCode)) {
      step = "confirm";
      say("confirm");
      await shot(page, "confirm");
      typed.confirm = await press(page, "^confirm\\b");
      continue;
    }
    // An account picker, or the page after the two-factor step: the first choice that asks to go on.
    if ((typed.credentials || typed.code) && !typed.confirm && step !== "confirm") {
      if (await press(page, "^(continue|sign in as|use this account)")) say("continue");
    }
  }
  fail("the sign-in did not finish in three minutes");
}

main().then(
  async () => {
    await close();
    process.exit(0);
  },
  async (error) => {
    console.error(`lab-sign-in: ${error.message}`);
    await close();
    process.exit(1);
  },
);

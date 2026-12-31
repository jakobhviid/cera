// MN1's web side: Proton's Meet web client in one Chromium window (Electron 43.8.12, the version Proton's
// meet-desktop pins), to check `meet-try`'s native participant against, on the lab's GNOME VM. Adapted from the Meet
// spike's window (docs/design/meet-spike.md, "A stripped Chromium"), whose rules came from Proton's meet-desktop
// (WebClients, applications/meet-desktop, GPL-3.0).
//
//   electron --ozone-platform=wayland main.js URL
//
// - Chromium's fake camera and microphone, granted for https://meet.proton.me alone;
// - the window never leaves meet.proton.me;
// - every request to Proton is counted and said each 10 s, by method and path (ids cut);
// - the page's console lines about encryption, LiveKit and errors are said, so a frame that does not open shows.
"use strict";
const { app, BrowserWindow, session } = require("electron");

const MEET = "https://meet.proton.me";
const url = process.argv.slice(2).filter((a) => !a.startsWith("--")).pop();
const say = (...parts) => console.log("CERA-WEB", ...parts);
const originOf = (u) => {
  try {
    return new URL(u).origin;
  } catch {
    return "";
  }
};
const shape = (u) => new URL(u).pathname.replace(/\/[A-Za-z0-9_=-]{20,}/g, "/{id}").replace(/\/links\/[^/]+/, "/links/{link}");

app.commandLine.appendSwitch("use-fake-device-for-media-stream");
app.commandLine.appendSwitch("use-fake-ui-for-media-stream");

app.whenReady().then(() => {
  const s = session.fromPartition("meet-web-check", { cache: false });
  s.setPermissionRequestHandler((contents, permission, callback, details) => {
    callback(originOf(details.requestingUrl || contents.getURL()) === MEET && ["media", "clipboard-sanitized-write"].includes(permission));
  });
  s.setPermissionCheckHandler((contents, permission, requestingOrigin) => originOf(requestingOrigin) === MEET);
  // Proton's web code takes an "Electron/" user agent for its desktop app; the window presents itself as Chrome.
  s.setUserAgent(s.getUserAgent().replace(/ (meet-web-check|Electron)\/[^ ]+/g, ""));

  const counts = {};
  let total = 0;
  s.webRequest.onCompleted({ urls: ["https://*.proton.me/*"] }, (d) => {
    if (!new URL(d.url).pathname.includes("/api/")) return;
    const key = d.method + " " + shape(d.url) + (d.statusCode >= 400 ? " -> " + d.statusCode : "");
    counts[key] = (counts[key] || 0) + 1;
    total += 1;
  });
  setInterval(() => say("requests total", total, JSON.stringify(counts)), 10000);

  const win = new BrowserWindow({ width: 1280, height: 760, title: "Meet (web check)", webPreferences: { session: s, sandbox: true, contextIsolation: true } });
  win.webContents.setWindowOpenHandler(() => ({ action: "deny" }));
  win.webContents.on("will-navigate", (event, target) => {
    if (originOf(target) !== MEET) event.preventDefault();
  });
  win.webContents.on("console-message", (event) => {
    const m = event.message || "";
    if (/e2ee|encrypt|decrypt|livekit|participant|error/i.test(m)) say("console:", m.slice(0, 300));
  });
  win.loadURL(url);
});
app.on("window-all-closed", () => app.quit());

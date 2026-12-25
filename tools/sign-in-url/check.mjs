// Reads sign-in addresses from cera-dev the way Proton's desktop sign-in page does, with Proton's own parser, and
// prints what the page would see. Usage:
//   node check.mjs <path to WebClients> <address>...
// The reading follows WebClients' applications/account/src/app/public-app/fork/handleDesktopFork.ts:
// URLSearchParams over the search and over the fragment, then deserializeQrCodePayload.
import { join } from "node:path";
import { pathToFileURL } from "node:url";

const [webClients, ...addresses] = process.argv.slice(2);
const { deserializeQrCodePayload } = await import(
  pathToFileURL(join(webClients, "packages/account/signInWithAnotherDevice/qrCodePayload.ts")).href
);
for (const address of addresses) {
  const url = new URL(address);
  const search = new URLSearchParams(url.search);
  const hash = new URLSearchParams(url.hash.slice(1));
  const code = deserializeQrCodePayload(hash.get("payload") || "");
  console.log(JSON.stringify({ app: search.get("app"), pv: search.get("pv"), ...code }));
}

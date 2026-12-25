// Makes fork payloads as Proton's sign-in page does, with Proton's own AES-GCM code, for the SDK's
// fork payload tests (third_party/patches/0003). Usage:
//   node generate.mjs <path to @protontech/crypto's src/subtle/aesGcm.ts>
// The versions follow WebClients' packages/shared/lib/authentication/fork/blob.ts (getForkEncryptedBlob) and
// sessionBlobCryptoHelper.ts: v1 a 16-byte IV and no associated data, v2 a 16-byte IV and "fork", v3 a 12-byte IV
// and "fork", the JSON as UTF-8 (v3) or a binary string (v1, v2; the same bytes for ASCII).
import { pathToFileURL } from "node:url";

const aesGcm = await import(pathToFileURL(process.argv[2]).href);
const keyBytes = new Uint8Array(32).fill(0x42);
const key = await aesGcm.importKey(keyBytes);
const fork = new TextEncoder().encode("fork");
const keyPassword = "Ow2Bsd7XyQnLmT1pHkV9aZcR4eUfJ8g"; // the shape of a real key passphrase: 31 bcrypt characters
const json = new TextEncoder().encode(JSON.stringify({ type: "default", keyPassword }));

const vectors = {
  key: Buffer.from(keyBytes).toString("base64"),
  keyPassword,
  v1: (await aesGcm.encryptDataWith16ByteIV(key, json)).toBase64(),
  v2: (await aesGcm.encryptDataWith16ByteIV(key, json, fork)).toBase64(),
  v3: (await aesGcm.encryptData(key, json, fork)).toBase64(),
};
console.log(JSON.stringify(vectors, null, 2));

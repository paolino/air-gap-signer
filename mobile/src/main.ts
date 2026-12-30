import { Capacitor } from "@capacitor/core";
import { loadCore, type KelEvent } from "./core";
import { readPaymentKey } from "./signer";

const element = (id: string) => document.getElementById(id)!;
const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

const show = (events: KelEvent[]) =>
  events
    .map(
      (e) =>
        `${e.sequence} ${e.type}  ${e.signatures} signatures, ${e.receipts} receipts\n${e.digest}`,
    )
    .join("\n\n");

async function bytes(path: string): Promise<Uint8Array<ArrayBuffer>> {
  const response = await fetch(path);
  if (!response.ok) throw new Error(`${path}: ${response.status}`);
  return new Uint8Array(await response.arrayBuffer());
}

async function start() {
  const readKel = await loadCore(await bytes("ckeri-core.wasm"));
  const events = readKel(await bytes("sample.cesr"));
  element("log").textContent = `Sample log\n\n${show(events)}`;

  element("file").addEventListener("change", async (change) => {
    const file = (change.target as HTMLInputElement).files?.[0];
    if (!file) return;
    try {
      element("log").textContent = show(readKel(new Uint8Array(await file.arrayBuffer())));
    } catch (e) {
      element("log").textContent = message(e);
    }
  });
  return events.length;
}

element("connect").addEventListener("click", async () => {
  element("signer").textContent = "Searching…";
  try {
    element("signer").textContent = await readPaymentKey();
  } catch (e) {
    element("signer").textContent = message(e);
  }
});

// The smoke tests of both platforms look for this line in the device's log.
start().then(
  (count) => console.log(`ckeri-smoke ok ${Capacitor.getPlatform()} ${count} events`),
  (e) => {
    element("log").textContent = message(e);
    console.error(`ckeri-smoke failed ${message(e)}`);
  },
);

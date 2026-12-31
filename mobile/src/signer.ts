// The air-gap signer's Bluetooth service (crates/signer-link).
import { BleClient } from "@capacitor-community/bluetooth-le";

const SERVICE = "8d36c836-c015-4da1-8d7a-253247100001";
const KEY = "8d36c836-c015-4da1-8d7a-253247100002";

/**
 * The signer's 32-byte payment public key, in hex. The characteristic requires
 * an authenticated link, so the system asks to pair on the first read.
 */
export async function readPaymentKey(): Promise<string> {
  await BleClient.initialize({ androidNeverForLocation: true });
  const { deviceId } = await BleClient.requestDevice({ services: [SERVICE] });
  await BleClient.connect(deviceId);
  try {
    // Pairing includes comparing six digits on the panel: allow a minute.
    const key = await BleClient.read(deviceId, SERVICE, KEY, { timeout: 60_000 });
    if (key.byteLength !== 32) throw new Error("invalid payment key");
    const bytes = new Uint8Array(key.buffer, key.byteOffset, key.byteLength);
    return Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
  } finally {
    await BleClient.disconnect(deviceId);
  }
}

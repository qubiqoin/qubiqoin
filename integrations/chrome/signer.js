// A new module worker handles a single operation, then discards the entire Wasm heap.
import init, { generate, protect, backup, fee_floor, review, sign } from "./engine.js";

self.onmessage = async ({ data }) => {
  try {
    await init();
    const operation = { generate, protect, backup, fee_floor, review, sign }[data.action];
    const value = operation(...data.args);
    self.postMessage({ value });
  } catch (e) {
    // Only fixed Rust error strings may cross the worker boundary.
    self.postMessage({ error: typeof e === "string" ? e : "Wallet engine unavailable. Please reopen the extension." });
  } finally {
    self.close();
  }
};

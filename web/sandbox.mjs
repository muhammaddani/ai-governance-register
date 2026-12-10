const storageKey = "register-ai-sandbox-v1";
const encoder = new TextEncoder();
const decoder = new TextDecoder();

export function sandboxClient(wasm, storage) {
  function call(operation, fields = {}) {
    const input = encoder.encode(JSON.stringify({ now: new Date().toISOString(), operation, ...fields }));
    const pointer = wasm.prepare(input.length);
    if (!pointer) throw new Error("Ukuran data demo melebihi batas.");
    new Uint8Array(wasm.memory.buffer, pointer, input.length).set(input);
    const length = wasm.dispatch();
    const result = JSON.parse(decoder.decode(new Uint8Array(wasm.memory.buffer, wasm.response_ptr(), length)));
    if (result.status) {
      const error = new Error(result.error);
      error.status = result.status;
      throw error;
    }
    if (result.snapshot) {
      try {
        storage?.setItem(storageKey, JSON.stringify(result.snapshot));
      } catch {
        // The running sandbox is still usable when browser storage is unavailable.
      }
    }
    return result.data;
  }

  let snapshot = null;
  try {
    snapshot = JSON.parse(storage?.getItem(storageKey) || "null");
    call("start", { snapshot });
  } catch {
    call("start", { snapshot: null });
  }

  function request(path, { method = "GET", body } = {}) {
    if (path === "/api/config" && method === "GET") return { demo: true };
    if (path === "/api/audit/verify" && method === "POST") return call("verify_audit", { bundle: body });
    if (path === "/api/session") {
      if (method === "GET") return call("session");
      if (method === "POST") return call("select", { username: body.username });
      if (method === "DELETE") return call("logout");
    }
    if (path === "/api/cases") {
      if (method === "GET") return call("cases");
      if (method === "POST") return call("create", { fields: body });
    }
    const match = /^\/api\/cases\/(\d+)(?:\/(actions|export|verification))?$/.exec(path);
    if (match) {
      const id = Number(match[1]);
      if (!match[2] && method === "GET") return call("case", { id });
      if (match[2] === "export" && method === "GET") return call("export", { id });
      if (match[2] === "verification" && method === "GET") return call("verify_stored_audit", { id });
      if (match[2] === "actions" && method === "POST") return call("apply", { id, ...body });
    }
    throw new Error("Rute demo tidak dikenal.");
  }

  return { request, reset: () => call("reset") };
}

export async function loadSandbox() {
  const response = await fetch(new URL("./register.wasm", import.meta.url));
  if (!response.ok) throw new Error("Modul demo gagal dimuat. Muat ulang untuk mencoba lagi.");
  const { instance } = await WebAssembly.instantiate(await response.arrayBuffer());
  let storage;
  try {
    storage = window.sessionStorage;
  } catch {
    // Private browsers may deny storage access.
  }
  return sandboxClient(instance.exports, storage);
}

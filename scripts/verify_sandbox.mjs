import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { sandboxClient } from "../web/sandbox.mjs";

const wasm = await WebAssembly.compile(await readFile(process.argv[2] || "target/pages/assets/register.wasm"));
const memoryStorage = () => {
  const records = new Map();
  return { getItem: (key) => records.get(key), setItem: (key, value) => records.set(key, value) };
};
const storage = memoryStorage();
const first = sandboxClient(new WebAssembly.Instance(wasm).exports, storage);
const isolated = sandboxClient(new WebAssembly.Instance(wasm).exports, memoryStorage());
const login = (client, username) => client.request("/api/session", { method: "POST", body: { username } });
const cases = "/api/cases";
const list = (client) => client.request(cases).cases;
const update = (client, item, command) => client.request(`${cases}/${item.id}/actions`, {
  method: "POST", body: { revision: item.revision, command },
});

assert.throws(() => list(first), { status: 401 });
assert.equal(login(first, "pengaju").role, "requester");
const fields = {
  title: "Evaluasi asisten pelanggan", department: "Operasi", system: "Asisten internal",
  purpose: "Merangkum tiket menggunakan data fiktif.", data_class: "restricted", automation: "advice",
  impact: { area: "general", influence: "none", vulnerable_groups: false },
};
assert.throws(() => first.request(cases, { method: "POST", body: { ...fields, impact: undefined } }), { status: 400 });
const draft = first.request(cases, { method: "POST", body: fields });
let item = update(first, draft, { type: "submit" });
assert.equal(login(first, "peninjau").role, "reviewer");
assert.equal(list(first).length, 5);
const approval = { type: "approve", note: "Kontrol telah ditinjau.", review_on: "2099-12-31" };
assert.throws(() => update(first, item, approval), { status: 400 });
item = update(first, item, { type: "request_changes", note: "Lengkapi bukti untuk ketiga kontrol." });
login(first, "pengaju");
item = update(first, item, { type: "add_evidence", control: "data_protection", label: "Versi usang", reference: "DEMO-OLD" });
item = update(first, item, { type: "withdraw_evidence", index: 0, note: "Rujukan telah diperbarui." });
assert.equal(item.evidence.length, 0);
for (const control of ["data_protection", "human_oversight", "evaluation"]) {
  item = update(first, item, { type: "add_evidence", control, label: `Bukti ${control}`, reference: "DEMO-QA" });
}
assert.throws(() => update(first, draft, { type: "submit" }), { status: 409 });
item = update(first, item, { type: "submit" });
login(first, "peninjau");
item = update(first, item, approval);
assert.equal(item.status, "approved");
const verificationPath = `${cases}/${item.id}/verification`;
assert.throws(() => first.request(verificationPath), { status: 403 });

assert.equal(login(first, "auditor").role, "auditor");
assert.throws(() => update(first, item, { type: "reopen", note: "Coba buka kembali." }), { status: 403 });
const auditPath = `${cases}/${item.id}/export`;
const exported = first.request(auditPath);
assert.equal(exported.audit.at(-1).action, "approved");
const verify = (bundle) => first.request("/api/audit/verify", { method: "POST", body: bundle });
assert.equal(verify(exported).revisions_checked, item.revision);
assert.deepEqual(first.request(verificationPath), verify(exported));
assert.equal(exported.audit.find((event) => event.action === "evidence_withdrawn").evidence.reference, "DEMO-OLD");
const changedRisk = { ...exported, risk: "low" };
assert.throws(() => verify(changedRisk), { status: 422 });
const removedRevision = { ...exported, audit: exported.audit.filter((event) => event.revision !== 3) };
assert.throws(() => verify(removedRevision), { status: 422 });
const reopenedTab = sandboxClient(new WebAssembly.Instance(wasm).exports, storage);
assert.deepEqual(reopenedTab.request(auditPath), exported);
login(isolated, "auditor");
assert.equal(list(isolated).length, 4);
login(isolated, "pengaju");
const screening = isolated.request(cases, { method: "POST", body: {
  ...fields, data_class: "public", impact: { area: "employment", influence: "influences", vulnerable_groups: false },
} });
assert.equal(screening.risk, "high");
isolated.reset();
login(isolated, "auditor");
assert.throws(() => isolated.request(auditPath), { status: 404 });
first.reset();
assert.equal(first.request("/api/session"), null);
login(first, "auditor");
assert.equal(list(first).length, 4);
console.log("WebAssembly workflow passed: role switching, approval, audit export, restoration, isolation, reset.");

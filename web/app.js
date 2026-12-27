"use strict";

const $ = (id) => document.getElementById(id);
const state = { user: null, cases: [], today: "", view: "all", detail: null, editor: null };
const scriptUrl = document.currentScript.src;
const publicDemo = document.documentElement.dataset.mode === "sandbox";
const sandboxReady = publicDemo
  ? import(new URL("./sandbox.mjs", scriptUrl)).then(({ loadSandbox }) => loadSandbox())
  : null;

const statuses = {
  draft: "Draf", in_review: "Ditinjau", changes_requested: "Perlu revisi",
  approved: "Disetujui", rejected: "Ditolak", retired: "Dihentikan",
};
const roles = { requester: "Pengaju", reviewer: "Peninjau", auditor: "Auditor" };
const roleGuidance = {
  requester: "Buat draf dan lengkapi bukti untuk pengajuan milikmu.",
  reviewer: "Buka antrean peninjauan untuk memeriksa bukti dan mencatat keputusan.",
  auditor: "Periksa riwayat pengajuan atau verifikasi paket audit yang sudah diunduh.",
};
const risks = { low: "Rendah", medium: "Sedang", high: "Tinggi" };
const classes = { public: "Publik", internal: "Internal", restricted: "Terbatas" };
const automation = { advice: "Memberi saran", external_action: "Tindakan eksternal" };
const areas = {
  general: "Umum atau pendukung internal",
  employment: "Rekrutmen dan ketenagakerjaan",
  education: "Pendidikan",
  credit_and_insurance: "Kredit dan asuransi",
  health_and_public_services: "Kesehatan, bantuan, dan layanan publik",
  biometrics: "Biometrik dan pengenalan emosi",
  critical_infrastructure: "Infrastruktur penting",
  justice_and_democracy: "Penegakan hukum, imigrasi, peradilan, dan pemilu",
};
const influences = {
  none: "Tidak menilai orang, atau hanya tugas persiapan",
  influences: "Memengaruhi keputusan tentang seseorang",
  decides: "Menentukan keputusan tentang seseorang",
};
const controls = {
  data_protection: "Pelindungan data",
  human_oversight: "Pengawasan manusia",
  evaluation: "Evaluasi hasil",
};
const actionNames = {
  created: "Draf dibuat", updated: "Rincian diperbarui", evidence_added: "Bukti ditambahkan",
  evidence_withdrawn: "Bukti ditarik",
  submitted: "Diajukan untuk ditinjau", changes_requested: "Revisi diminta", approved: "Disetujui",
  rejected: "Ditolak", reopened: "Tinjau ulang dibuka", retired: "Penggunaan dihentikan",
};
const views = {
  all: "Semua pengajuan", in_review: "Dalam peninjauan", approved: "Disetujui",
  overdue: "Tinjau ulang jatuh tempo",
};
const decisions = {
  approve: "Setujui", request_changes: "Minta revisi", reject: "Tolak",
  reopen: "Mulai tinjau ulang", retire: "Hentikan penggunaan",
};
const dateFormatter = new Intl.DateTimeFormat("id-ID", { dateStyle: "medium", timeZone: "UTC" });
const timestampFormatter = new Intl.DateTimeFormat("id-ID", {
  dateStyle: "medium", timeStyle: "short",
});

async function request(path, { method = "GET", body } = {}) {
  if (sandboxReady) return (await sandboxReady).request(path, { method, body });
  const headers = {};
  if (method !== "GET") headers["X-Registry-Intent"] = "write";
  if (body) headers["Content-Type"] = "application/json";
  const response = await fetch(path, { method, headers, body: body ? JSON.stringify(body) : undefined });
  if (response.status === 204) return null;
  const type = response.headers.get("content-type") || "";
  const data = type.includes("application/json") ? await response.json() : null;
  if (!response.ok) {
    const error = new Error(data?.error || "Permintaan belum dapat diproses.");
    error.status = response.status;
    throw error;
  }
  return data;
}

async function downloadAudit(id) {
  try {
    const data = await request("/api/cases/" + id + "/export");
    const url = URL.createObjectURL(new Blob([JSON.stringify(data, null, 2)], { type: "application/json" }));
    const link = make("a", { href: url, download: "ai-register-" + id + ".json" });
    link.click();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  } catch (error) {
    alertMessage($("detail-error"), error.message);
  }
}

function make(tag, attributes = {}, ...children) {
  const node = document.createElement(tag);
  for (const [key, value] of Object.entries(attributes)) {
    node.setAttribute(key, String(value));
  }
  node.append(...children.flat().filter((child) => child != null));
  return node;
}

function button(label, click, variant = "") {
  const node = make("button", { type: "button", class: ("button " + variant).trim() }, label);
  node.addEventListener("click", click);
  return node;
}

function badge(value, label) {
  return make("span", { class: "badge " + value }, label);
}

function alertMessage(element, message = "") {
  element.hidden = !message;
  element.textContent = message;
}

let noticeTimer;
function notify(message) {
  alertMessage($("notice"), message);
  clearTimeout(noticeTimer);
  noticeTimer = setTimeout(() => alertMessage($("notice")), 3300);
}

function caseLabel(id) {
  return "AI-" + String(id).padStart(4, "0");
}

function formatDate(date) {
  return date ? dateFormatter.format(new Date(date + "T00:00:00Z")) : "—";
}

function due(item) {
  return item.status === "approved" && item.review_on && item.review_on <= state.today;
}

function showLogin() {
  state.user = null;
  state.cases = [];
  for (const dialog of [$("editor"), $("detail"), $("audit-dialog")]) {
    if (dialog.open) dialog.close();
  }
  $("app").hidden = true;
  $("login").hidden = false;
  $("login-form").reset();
  const firstField = publicDemo ? $("demo-options").querySelector("button") : $("login-form").elements.username;
  firstField.focus();
}

async function enter(user) {
  state.user = user;
  state.view = "all";
  $("search").value = "";
  $("initials").textContent = user.name.split(/\s+/).slice(0, 2).map((segment) => segment[0]).join("").toUpperCase();
  $("account-name").textContent = user.name;
  $("account-role").textContent = roles[user.role];
  $("role-context").textContent = roles[user.role];
  $("register-guidance").textContent = roleGuidance[user.role];
  $("new-case").hidden = user.role !== "requester";
  $("open-audit").hidden = user.role !== "auditor";
  $("login").hidden = true;
  $("app").hidden = false;
  await reload();
}

async function reload() {
  try {
    const data = await request("/api/cases");
    state.cases = data.cases;
    state.today = data.today;
    renderRegister();
    alertMessage($("app-error"));
  } catch (error) {
    if (error.status === 401) showLogin();
    else alertMessage($("app-error"), error.message);
  }
}

function renderRegister() {
  const { cases, view } = state;
  const query = $("search").value.trim().toLocaleLowerCase("id");
  const visible = cases.filter((item) => (
    (view === "all" || (view === "overdue" ? due(item) : item.status === view))
    && [item.fields.title, item.fields.department, item.fields.system, caseLabel(item.id), item.owner.name]
      .some((value) => value.toLocaleLowerCase("id").includes(query))
  ));
  $("metric-all").textContent = cases.length;
  $("metric-queue").textContent = cases.filter((item) => item.status === "in_review").length;
  $("metric-approved").textContent = cases.filter((item) => item.status === "approved").length;
  $("metric-due").textContent = cases.filter(due).length;
  $("register-title").textContent = views[view];
  $("case-rows").replaceChildren(...visible.map((item) => {
    const link = make("button", { type: "button", class: "case-link" }, item.fields.title);
    link.addEventListener("click", () => openCase(item.id));
    return make("tr", {},
      make("td", {}, link, make("small", {}, caseLabel(item.id) + " · " + item.fields.department),
        item.review_on ? make("small", { class: "mobile-review" }, "Tinjau ulang " + formatDate(item.review_on)) : null),
      make("td", {}, item.owner.name, make("small", {}, item.fields.system)),
      make("td", {}, badge(item.risk, risks[item.risk])),
      make("td", {}, badge(item.status, statuses[item.status])),
      make("td", {}, formatDate(item.review_on), due(item) ? make("small", {}, "Jatuh tempo") : null),
    );
  }));
  $("empty").hidden = visible.length > 0;
  $("empty").textContent = query ? "Pencarian tidak menemukan pengajuan." : "Belum ada pengajuan dalam tampilan ini.";
  $("result-count").textContent = visible.length + " dari " + cases.length + " pengajuan";
  for (const node of document.querySelectorAll(".primary-nav [data-view]")) {
    if (node.dataset.view === view) node.setAttribute("aria-current", "page");
    else node.removeAttribute("aria-current");
  }
  for (const node of document.querySelectorAll(".metric[data-view]")) {
    node.setAttribute("aria-pressed", String(node.dataset.view === view));
  }
}

async function openCase(id) {
  try {
    const result = await request("/api/cases/" + id);
    state.detail = result;
    renderDetail(result);
    if (!$("detail").open) $("detail").showModal();
    return true;
  } catch (error) {
    if (error.status === 401) showLogin();
    else notify(error.message);
  }
  return false;
}

function field(label, value) {
  return make("div", {}, make("dt", {}, label), make("dd", {}, value));
}

function optionList(values) {
  return Object.entries(values).map(([key, name]) => make("option", { value: key }, name));
}

function auditSummary(result) {
  return `${caseLabel(result.case_id)} konsisten. ${result.revisions_checked} revisi diperiksa · ${statuses[result.final_status]} · Risiko ${risks[result.risk].toLowerCase()}.${result.impact_assessed ? "" : " Risiko memakai aturan lama karena dampak pada orang belum dinilai."}`;
}

function impactFields(impact) {
  if (!impact) return [field("Dampak pada orang", "Belum dinilai dengan aturan baru")];
  return [
    field("Bidang penggunaan", areas[impact.area]),
    field("Pengaruh pada orang", influences[impact.influence]),
    field("Kelompok rentan terdampak", impact.vulnerable_groups ? "Ya" : "Tidak"),
  ];
}

function renderDetail({ case: item, audit }) {
  $("detail-ref").textContent = `${caseLabel(item.id)} · ${item.fields.department} · Revisi ${item.revision}`;
  $("detail-title").textContent = item.fields.title;

  const overview = make("div", { class: "stack" },
    make("div", { class: "detail-heading" },
      badge(item.status, statuses[item.status]), badge(item.risk, "Risiko " + risks[item.risk].toLowerCase()),
    ),
    make("p", { class: "detail-description" }, item.fields.purpose),
    make("dl", { class: "details-grid" },
      field("Penanggung jawab", item.owner.name),
      field("Alat atau sistem AI", item.fields.system),
      field("Kelas data", classes[item.fields.data_class]),
      field("Tingkat otonomi", automation[item.fields.automation]),
      ...impactFields(item.fields.impact),
      field("Tinjau ulang", formatDate(item.review_on)),
    ),
  );

  const lastDecision = [...audit].reverse().find((event) => ["changes_requested", "approved", "rejected", "reopened", "retired"].includes(event.action));
  if (lastDecision && ["changes_requested", "approved", "rejected", "retired"].includes(item.status)) {
    overview.append(make("aside", { class: "decision-note" },
      make("strong", {}, actionNames[lastDecision.action]),
      make("p", {}, lastDecision.note),
      make("small", {}, lastDecision.actor.name + " · " + timestampFormatter.format(new Date(lastDecision.at))),
    ));
  }

  const actions = make("div", { class: "button-row" });
  if (item.permissions.edit) actions.append(button("Edit pengajuan", () => showEditor(item)));
  if (item.permissions.submit) actions.append(button("Ajukan peninjauan", (event) => submitAction(item, { type: "submit" }, event.currentTarget), "primary"));
  if (item.permissions.decide) {
    const approve = button("Setujui", () => openDecision(item, "approve"), "primary");
    approve.disabled = item.missing_controls.length > 0;
    if (approve.disabled) approve.setAttribute("aria-describedby", "control-guidance");
    actions.append(approve, button("Minta revisi", () => openDecision(item, "request_changes")), button("Tolak", () => openDecision(item, "reject"), "danger"));
  }
  if (item.permissions.reopen) actions.append(button("Mulai tinjau ulang", () => openDecision(item, "reopen")));
  if (item.permissions.retire) actions.append(button("Hentikan penggunaan", () => openDecision(item, "retire"), "danger"));
  const evidence = make("section", {}, make("h3", {}, "Bukti kontrol"));
  const required = item.required_controls;
  const ready = required.length - item.missing_controls.length;
  evidence.append(make("p", { id: "control-guidance", class: "detail-subtitle" }, required.length
    ? `${ready} dari ${required.length} kontrol memiliki bukti.${item.missing_controls.length ? " Lengkapi semua bukti wajib sebelum persetujuan." : ""}`
    : "Tidak ada bukti wajib untuk tingkat risiko ini."));
  if (required.length) evidence.append(make("ul", { class: "control-checklist", "aria-label": "Kontrol wajib" }, required.map((key) => {
    const missing = item.missing_controls.includes(key);
    return make("li", {}, controls[key], badge(missing ? "medium" : "approved", missing ? "Belum ada bukti" : "Bukti tercatat"));
  })));
  if (item.evidence.length) {
    evidence.append(make("ul", { class: "list" }, item.evidence.map((record, index) =>
      make("li", { class: "evidence-row" },
        make("div", {}, make("strong", {}, record.label), make("p", {}, controls[record.control] + " · " + record.reference)),
        item.permissions.edit ? button("Tarik bukti", () => openDecision(item, "withdraw_evidence", { index, label: record.label }), "small") : null,
      )
    )));
  }

  if (item.permissions.edit) {
    const select = make("select", { name: "control" }, optionList(controls));
    if (item.missing_controls.length) select.value = item.missing_controls[0];
    const form = make("form", { class: "stack" },
      make("div", { class: "form-grid" },
        make("label", {}, "Kontrol", select),
        make("label", {}, "Nama bukti", make("input", { name: "label", maxlength: 100, required: true })),
      ),
      make("label", {}, "Referensi dokumen atau catatan", make("input", { name: "reference", maxlength: 300, required: true })),
      make("div", { class: "button-row" }, make("button", { type: "submit", class: "button small" }, "Simpan bukti")),
    );
    form.addEventListener("submit", (event) => {
      event.preventDefault();
      const values = Object.fromEntries(new FormData(form));
      submitAction(item, { type: "add_evidence", ...values }, form.querySelector("button"));
    });
    evidence.append(form);
  }

  const auditActions = make("div", { class: "button-row" }, publicDemo
    ? button("Unduh jejak audit", () => downloadAudit(item.id), "small")
    : make("a", { class: "button small", href: "/api/cases/" + item.id + "/export" }, "Unduh jejak audit"));
  const auditReport = make("output", { class: "audit-result", "aria-live": "polite", hidden: true });
  if (state.user.role === "auditor") auditActions.append(button("Periksa riwayat", async (event) => {
    const control = event.currentTarget;
    control.disabled = true;
    alertMessage(auditReport);
    alertMessage($("detail-error"));
    try {
      const result = await request(`/api/cases/${item.id}/verification`);
      alertMessage(auditReport, auditSummary(result));
    } catch (error) {
      if (error.status === 401) showLogin();
      else alertMessage($("detail-error"), error.message);
    } finally {
      control.disabled = false;
    }
  }, "small"));
  const timeline = make("section", { class: "timeline" },
    make("h3", {}, "Jejak audit"), auditActions, auditReport,
    make("ol", { class: "list" }, [...audit].reverse().map((event) => make("li", {},
      make("strong", {}, actionNames[event.action] || event.action),
      make("p", {}, `Revisi ${event.revision} · ${event.actor.name} · ${timestampFormatter.format(new Date(event.at))}`),
      event.note ? make("p", {}, event.note) : null,
      event.evidence ? make("p", {}, event.evidence.label + " · " + event.evidence.reference) : null,
    ))),
  );
  const error = make("p", { id: "detail-error", class: "form-error", role: "alert", hidden: true });
  $("detail-body").replaceChildren(make("div", { class: "case-content" }, overview, actions, error,
    make("div", { id: "decision-box", hidden: true }), evidence), timeline);
}

function openDecision(item, type, withdrawal) {
  const box = $("decision-box");
  const form = make("form", { class: "stack" },
    make("h3", {}, withdrawal ? "Tarik bukti " + withdrawal.label : decisions[type]),
    make("label", {}, withdrawal ? "Alasan penarikan" : "Alasan keputusan", make("textarea", { name: "note", rows: 3, required: true, maxlength: 1000 })),
    type === "approve"
      ? make("label", {}, "Tanggal tinjau ulang", make("input", { name: "review_on", type: "date", min: state.today, required: true }))
      : null,
    make("div", { class: "button-row" },
      make("button", { type: "submit", class: "button primary" }, withdrawal ? "Simpan penarikan" : "Simpan keputusan"),
      button("Batal", () => { box.hidden = true; }),
    ),
  );
  box.replaceChildren(form);
  box.hidden = false;
  form.querySelector("textarea").focus();
  form.addEventListener("submit", (event) => {
    event.preventDefault();
    const command = { type, ...Object.fromEntries(new FormData(form)) };
    if (withdrawal) command.index = withdrawal.index;
    submitAction(item, command, form.querySelector("button"));
  });
}

async function submitAction(item, command, control) {
  if (control) control.disabled = true;
  alertMessage($("detail-error"));
  try {
    await request("/api/cases/" + item.id + "/actions", {
      method: "POST", body: { revision: item.revision, command },
    });
    if ($("detail").open && state.detail?.case.id === item.id && await openCase(item.id)) {
      $("detail-feedback").textContent = "Perubahan disimpan. Rincian pengajuan diperbarui.";
    }
    await reload();
  } catch (error) {
    if (error.status === 401) showLogin();
    else {
      const message = $("detail-error");
      alertMessage(message, error.message);
      if (error.status === 409) message.append(" ", button("Muat revisi terbaru", () => openCase(item.id), "small"));
    }
  } finally {
    if (control) control.disabled = false;
  }
}

function showEditor(item = null) {
  state.editor = item;
  const form = $("editor-form");
  form.reset();
  if (item) {
    for (const [name, value] of Object.entries({ ...item.fields, ...item.fields.impact })) {
      if (form.elements.namedItem(name)) form.elements.namedItem(name).value = value;
    }
  }
  $("editor-title").textContent = item ? "Edit pengajuan" : "Pengajuan baru";
  alertMessage($("editor-error"));
  $("editor").showModal();
}

async function logIn(username, password) {
  const form = $("login-form");
  const submit = form.querySelector("button[type='submit']");
  if (submit.disabled) return;
  submit.disabled = true;
  alertMessage($("login-error"));
  try {
    await enter(await request("/api/session", { method: "POST", body: { username, password } }));
    form.reset();
  } catch (error) {
    alertMessage($("login-error"), error.message);
  } finally {
    submit.disabled = false;
  }
}

$("login-form").addEventListener("submit", (event) => {
  event.preventDefault();
  const credentials = Object.fromEntries(new FormData(event.currentTarget));
  logIn(credentials.username, credentials.password);
});

for (const demoButton of document.querySelectorAll("[data-demo]")) {
  demoButton.addEventListener("click", () => {
    const account = demoButton.dataset.demo;
    logIn(account, "demo-" + account + "-2026");
  });
}

$("logout").addEventListener("click", async () => {
  try {
    await request("/api/session", { method: "DELETE" });
    showLogin();
  } catch (error) {
    notify(error.message);
  }
});

$("reset-sandbox").addEventListener("click", async () => {
  if (!window.confirm("Kembalikan pengajuan di tab ini ke data contoh awal?")) return;
  try {
    (await sandboxReady).reset();
    showLogin();
    notify("Data demo sudah diatur ulang.");
  } catch (error) {
    alertMessage($("login-error"), error.message);
  }
});

for (const node of document.querySelectorAll("[data-view]")) {
  node.addEventListener("click", () => {
    state.view = node.dataset.view;
    renderRegister();
  });
}
$("search").addEventListener("input", renderRegister);
$("new-case").addEventListener("click", () => showEditor());
$("close-detail").addEventListener("click", () => $("detail").close());
$("close-editor").addEventListener("click", () => $("editor").close());
$("close-audit").addEventListener("click", () => $("audit-dialog").close());
$("open-audit").addEventListener("click", () => {
  $("audit-form").reset();
  alertMessage($("audit-error"));
  alertMessage($("audit-result"));
  $("audit-dialog").showModal();
});

$("audit-form").addEventListener("submit", async (event) => {
  event.preventDefault();
  const form = event.currentTarget;
  const file = form.elements.namedItem("audit").files[0];
  const submit = form.querySelector("button[type='submit']");
  submit.disabled = true;
  alertMessage($("audit-error"));
  alertMessage($("audit-result"));
  try {
    if (!file || file.size > 5 * 1024 * 1024) throw new Error("Pilih berkas audit JSON sampai 5 MiB.");
    let bundle;
    try {
      bundle = JSON.parse(await file.text());
    } catch {
      throw new Error("Berkas tidak memuat JSON yang valid.");
    }
    const result = await request("/api/audit/verify", { method: "POST", body: bundle });
    alertMessage($("audit-result"), auditSummary(result));
  } catch (error) {
    alertMessage($("audit-error"), error.message);
  } finally {
    submit.disabled = false;
  }
});

$("editor-form").addEventListener("submit", async (event) => {
  event.preventDefault();
  const form = event.currentTarget;
  const { area, influence, vulnerable_groups: vulnerable, ...fields } = Object.fromEntries(new FormData(form));
  fields.impact = { area, influence, vulnerable_groups: vulnerable === "true" };
  const submit = form.querySelector("button[type='submit']");
  submit.disabled = true;
  alertMessage($("editor-error"));
  try {
    const item = state.editor;
    const updated = item
      ? await request("/api/cases/" + item.id + "/actions", {
          method: "POST", body: { revision: item.revision, command: { type: "edit", fields } },
        })
      : await request("/api/cases", { method: "POST", body: fields });
    $("editor").close();
    await reload();
    await openCase(updated.id);
  } catch (error) {
    if (error.status === 401) showLogin();
    else alertMessage($("editor-error"), error.message);
  } finally {
    submit.disabled = false;
  }
});

$("editor-form").elements.area.append(...optionList(areas));
$("editor-form").elements.influence.append(...optionList(influences));

if (publicDemo) {
  $("login-form").hidden = true;
  $("login-title").textContent = "Coba demo tiga peran";
  $("sandbox-info").hidden = false;
  $("reset-sandbox").hidden = false;
  $("logout").textContent = "Ganti peran";
}

Promise.all([
  request("/api/config"),
  request("/api/session").catch((error) => {
    if (error.status === 401) return null;
    throw error;
  }),
]).then(([config, user]) => {
  $("demo-options").hidden = !config.demo;
  $("demo-badge").hidden = !config.demo;
  if (user) return enter(user);
  showLogin();
}).catch((error) => {
  showLogin();
  alertMessage($("login-error"), error.message);
});

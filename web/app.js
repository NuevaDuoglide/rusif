"use strict";

const byId = (id) => document.getElementById(id);
const form = byId("scan-form");
const validateButton = byId("validate-button");
const planPanel = byId("plan-panel");
const message = byId("form-message");
const customEnabled = byId("custom-enabled");
const customName = byId("custom-name");
const customEndpoint = byId("custom-endpoint");
const presets = {
  cloudflare: { name: "cloudflare", endpoint: "1.1.1.1:53" },
  google: { name: "google", endpoint: "8.8.8.8:53" }
};
const limits = { domains: 10, jobs: 200, attempts: 10 };
let healthReady = false;
let busy = false;
let revision = 0;
let validatedPlan = null;

function checked(name) {
  return Array.from(form.querySelectorAll(`input[name="${name}"]:checked`), (el) => el.value);
}

function readConfig() {
  const resolvers = checked("resolver").map((name) => presets[name]);
  if (customEnabled.checked) {
    resolvers.push({ name: customName.value, endpoint: customEndpoint.value });
  }
  return {
    domains: byId("domains").value.split(/\r?\n/).map((domain) => domain.trim()).filter(Boolean),
    resolvers,
    qtypes: checked("qtype"),
    attempts: Number(byId("attempts").value),
    timeout_ms: Number(byId("timeout").value),
    concurrency: Number(byId("concurrency").value),
    transport: byId("transport").value
  };
}

function displayMessage(text) {
  message.textContent = text;
  message.hidden = !text;
}

function toggleCustom() {
  byId("custom-fields").hidden = !customEnabled.checked;
  for (const input of [customName, customEndpoint]) {
    input.disabled = !customEnabled.checked;
    input.required = customEnabled.checked;
  }
}

function updateEstimate() {
  const config = readConfig();
  const domainCount = new Set(config.domains.map((d) => d.toLowerCase().replace(/\.$/, ""))).size;
  const count = domainCount * config.resolvers.length * config.qtypes.length * config.attempts;
  const validNumber = Number.isInteger(config.attempts) && config.attempts >= 1 && config.attempts <= limits.attempts;
  const valid = domainCount > 0 && domainCount <= limits.domains
    && config.resolvers.length > 0 && config.qtypes.length > 0
    && validNumber && count <= limits.jobs;
  byId("domain-count").textContent = `${domainCount} domain${domainCount === 1 ? "" : "s"}`;
  byId("planned-count").textContent = validNumber ? String(count) : "—";
  let note = "Estimated before server validation · Limit 200";
  if (domainCount > limits.domains) note = "Too many domains: maximum 10.";
  else if (count > limits.jobs) note = "Too many attempts: maximum 200.";
  else if (!config.resolvers.length || !config.qtypes.length || !domainCount) note = "Select domains, resolvers and query types.";
  else if (!validNumber) note = "Attempts must be an integer from 1 to 10.";
  byId("workload-note").textContent = note;
  validateButton.disabled = busy || !healthReady || !valid;
}

function changed() {
  revision += 1;
  validatedPlan = null;
  planPanel.hidden = true;
  displayMessage("");
  toggleCustom();
  updateEstimate();
}

function showView() {
  const candidate = location.hash.slice(1);
  const view = ["scan", "results", "about"].includes(candidate) ? candidate : "scan";
  for (const section of document.querySelectorAll("[data-view]")) {
    section.hidden = section.dataset.view !== view;
  }
  for (const link of document.querySelectorAll("[data-nav]")) {
    if (link.dataset.nav === view) link.setAttribute("aria-current", "page");
    else link.removeAttribute("aria-current");
  }
}

function setDetails(rows) {
  const target = byId("plan-details");
  target.replaceChildren();
  for (const [label, value] of rows) {
    const term = document.createElement("dt");
    term.textContent = label;
    const description = document.createElement("dd");
    description.textContent = value;
    target.append(term, description);
  }
}

function renderPlan(plan) {
  validatedPlan = plan;
  byId("plan-domains").textContent = String(plan.domains.length);
  byId("plan-resolvers").textContent = String(plan.resolvers.length);
  byId("plan-qtypes").textContent = plan.qtypes.join(", ");
  byId("plan-attempts").textContent = String(plan.planned_attempts);
  setDetails([
    ["Domains", plan.domains.join(", ")],
    ["Resolvers", plan.resolvers.map((r) => `${r.name} = ${r.endpoint}`).join(", ")],
    ["Transport", plan.transport],
    ["Timeout", `${plan.timeout_ms} ms`],
    ["Concurrency", String(plan.concurrency)],
    ["Overall budget", `${plan.overall_budget_ms / 1000} s`]
  ]);
  planPanel.hidden = false;
  displayMessage("OK · Configuration validated by Rusif. No DNS packets sent.");
}

form.addEventListener("input", changed);
form.addEventListener("change", changed);
byId("restore-domains").addEventListener("click", () => {
  byId("domains").value = "example.com\nitb.ac.id\nicann.org";
  changed();
});
form.addEventListener("submit", async (event) => {
  event.preventDefault();
  if (busy || !healthReady || !form.reportValidity()) return;
  busy = true;
  const currentRevision = revision;
  validateButton.textContent = "Validating…";
  updateEstimate();
  displayMessage("Validating scan configuration…");
  try {
    const response = await fetch("/api/v1/plans", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(readConfig())
    });
    const data = await response.json();
    if (currentRevision !== revision) return;
    if (!response.ok) {
      const detail = data.error;
      const field = detail?.field ? `${detail.field}: ` : "";
      throw new Error(field + (detail?.message || `HTTP ${response.status}`));
    }
    if (data.stage !== 1 || data.dry_run !== true) {
      throw new Error("Unexpected plan response.");
    }
    renderPlan(data);
  } catch (error) {
    if (currentRevision === revision) {
      validatedPlan = null;
      planPanel.hidden = true;
      displayMessage(`ERROR · ${error.message}. Check the local server and configuration.`);
    }
  } finally {
    busy = false;
    validateButton.textContent = "Validate plan";
    updateEstimate();
  }
});

byId("download-plan").addEventListener("click", () => {
  if (!validatedPlan) return;
  const data = new Blob([JSON.stringify(validatedPlan, null, 2) + "\n"], { type: "application/json" });
  const url = URL.createObjectURL(data);
  const anchor = document.createElement("a");
  anchor.href = url;
  anchor.download = "rusif-scan-plan.json";
  document.body.appendChild(anchor);
  anchor.click();
  anchor.remove();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
});

async function initializeHealth() {
  try {
    const response = await fetch("/api/v1/health", { cache: "no-store" });
    if (!response.ok) throw new Error("Health endpoint unavailable.");
    const health = await response.json();
    if (health.stage !== 1 || health.measurement_enabled !== false || health.status !== "ready") {
      throw new Error("Unexpected runtime state.");
    }
    healthReady = true;
    byId("runtime-status").textContent = "LOCAL / READY";
    byId("footer-version").textContent = health.version;
    byId("about-version").textContent = health.version;
  } catch (error) {
    healthReady = false;
    byId("runtime-status").textContent = "BACKEND OFFLINE";
    displayMessage("Cannot connect to the Rusif Stage 1 backend. Start the local server and reload.");
  }
  updateEstimate();
}

window.addEventListener("hashchange", showView);
showView();
toggleCustom();
updateEstimate();
initializeHealth();

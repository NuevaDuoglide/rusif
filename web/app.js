"use strict";

const byId = (id) => document.getElementById(id);
const form = byId("scan-form");
const settings = byId("scan-settings");
const validateButton = byId("validate-button");
const runButton = byId("run-button");
const planPanel = byId("plan-panel");
const customEnabled = byId("custom-enabled");
const customName = byId("custom-name");
const customEndpoint = byId("custom-endpoint");
const customs = [
  { enabled: customEnabled, name: customName, endpoint: customEndpoint, fields: byId("custom-fields") },
  { enabled: byId("custom-enabled-2"), name: byId("custom-name-2"), endpoint: byId("custom-endpoint-2"), fields: byId("custom-fields-2") }
];
const presets = {
  cloudflare: { name: "cloudflare", endpoint: "1.1.1.1:53" },
  google: { name: "google", endpoint: "8.8.8.8:53" }
};
let healthReady = false;
let externalBusy = false;
let checkingHealth = false;
let loadingLatest = false;
let apiBudgetMs = 90000;
let operation = null;
let validatedPlan = null;
let currentReport = null;
let downloadingCsv = false;
let activityTimer = null;
let revision = 0;

function checked(name) {
  return Array.from(form.querySelectorAll('input[name="' + name + '"]:checked'), el => el.value);
}
function readConfig() {
  const resolvers = checked("resolver").map(name => presets[name]).filter(Boolean);
  for (const custom of customs) {
    if (custom.enabled.checked) resolvers.push({ name: custom.name.value.trim(), endpoint: custom.endpoint.value.trim() });
  }
  return {
    domains: byId("domains").value.split(/\r?\n/).map(domain => domain.trim()).filter(Boolean),
    resolvers,
    qtypes: checked("qtype"),
    attempts: Number(byId("attempts").value),
    timeout_ms: Number(byId("timeout").value),
    concurrency: Number(byId("concurrency").value),
    transport: byId("transport").value
  };
}
function message(id, text) {
  const el = byId(id);
  el.textContent = text;
  el.hidden = !text;
}
function integerIn(value, min, max) {
  return Number.isInteger(value) && value >= min && value <= max;
}
function toggleCustom() {
  for (const custom of customs) {
    custom.fields.hidden = !custom.enabled.checked;
    for (const input of [custom.name, custom.endpoint]) {
      input.disabled = !custom.enabled.checked;
      input.required = custom.enabled.checked;
    }
  }
}
function estimate() {
  const cfg = readConfig();
  const domainCount = new Set(cfg.domains.map(d => d.toLowerCase().replace(/\.$/, ""))).size;
  const attemptsOk = integerIn(cfg.attempts, 1, 10);
  const count = domainCount * cfg.resolvers.length * cfg.qtypes.length * cfg.attempts;
  let note = "Estimated before server validation · Limit 200";
  let valid = false;
  if (domainCount > 10) note = "Too many domains: maximum 10.";
  else if (!domainCount || !cfg.resolvers.length || !cfg.qtypes.length) note = "Select domains, resolvers and query types.";
  else if (!attemptsOk) note = "Attempts must be an integer from 1 to 10.";
  else if (count > 200) note = "Too many attempts: maximum 200.";
  else if (!integerIn(cfg.timeout_ms, 100, 5000)) note = "Timeout must be from 100 to 5000 ms.";
  else if (!integerIn(cfg.concurrency, 1, 8)) note = "Concurrency must be from 1 to 8.";
  else if (customs.some(c => c.enabled.checked && (!c.name.value.trim() || !c.endpoint.value.trim()))) note = "Enter the custom resolver name and IP:port.";
  else valid = true;
  byId("domain-count").textContent = String(domainCount) + (domainCount === 1 ? " domain" : " domains");
  byId("planned-count").textContent = attemptsOk ? String(count) : "—";
  byId("workload-note").textContent = note;
  return valid;
}
function syncControls() {
  const valid = estimate();
  settings.disabled = operation !== null;
  validateButton.disabled = operation !== null || checkingHealth || !healthReady || !valid;
  runButton.disabled = operation !== null || checkingHealth || loadingLatest || !healthReady || externalBusy || !valid;
  validateButton.textContent = operation === "validating" ? "Validating…" : "Validate plan";
  runButton.textContent = operation === "scanning" ? "Scanning…" : "Run scan";
  byId("refresh-health").disabled = checkingHealth || operation !== null || loadingLatest;
  byId("load-latest").disabled = !healthReady || loadingLatest || operation !== null;
  byId("download-report").disabled = currentReport === null;
  byId("download-csv").disabled = downloadingCsv || !csvPath(currentReport);
  byId("download-csv").textContent = downloadingCsv ? "Downloading…" : "Download CSV";
  byId("download-plan").disabled = validatedPlan === null || operation !== null;
  byId("runtime-status").textContent = !healthReady
    ? (checkingHealth ? "CONNECTING" : "BACKEND OFFLINE")
    : (operation === "scanning" || externalBusy ? "LOCAL / BUSY" : "LOCAL / READY");
}
function changed() {
  revision += 1;
  validatedPlan = null;
  planPanel.hidden = true;
  if (operation === null) message("form-message", "");
  toggleCustom();
  syncControls();
}
function showView() {
  const candidate = location.hash.slice(1);
  const view = ["scan", "results", "about"].includes(candidate) ? candidate : "scan";
  for (const section of document.querySelectorAll("[data-view]")) section.hidden = section.dataset.view !== view;
  for (const link of document.querySelectorAll("[data-nav]")) {
    if (link.dataset.nav === view) link.setAttribute("aria-current", "page");
    else link.removeAttribute("aria-current");
  }
}
class ApiError extends Error {
  constructor(message, status = 0) {
    super(message);
    this.status = status;
  }
}
async function fetchJson(path, options = {}, timeoutMs = 8000) {
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), timeoutMs);
  try {
    const res = await fetch(path, { ...options, cache: "no-store", signal: controller.signal });
    let data;
    try {
      data = await res.json();
    } catch {
      throw new ApiError("Server did not return valid JSON (HTTP " + res.status + ").", res.status);
    }
    if (!res.ok) {
      const field = data?.error?.field ? data.error.field + ": " : "";
      throw new ApiError(field + (data?.error?.message || "HTTP " + res.status), res.status);
    }
    return data;
  } catch (err) {
    if (err instanceof ApiError) throw err;
    if (controller.signal.aborted) throw new ApiError("Request timed out. Check connection and load the latest report before retrying.");
    throw new ApiError("Cannot reach the local backend. Check connection and try again.");
  } finally {
    clearTimeout(timer);
  }
}
function jsonPost(config) {
  return { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(config) };
}
function textNode(tag, text, className) {
  const el = document.createElement(tag);
  el.textContent = String(text);
  if (className) el.className = className;
  return el;
}
function setDetails(rows) {
  const target = byId("plan-details");
  target.replaceChildren();
  for (const [label, value] of rows) target.append(textNode("dt", label), textNode("dd", value));
}
function renderPlan(plan) {
  if (plan?.stage !== 1 || plan.dry_run !== true || !Array.isArray(plan.domains)
      || !Array.isArray(plan.resolvers) || !Array.isArray(plan.qtypes)) throw new Error("Unexpected plan response.");
  validatedPlan = plan;
  byId("plan-domains").textContent = String(plan.domains.length);
  byId("plan-resolvers").textContent = String(plan.resolvers.length);
  byId("plan-qtypes").textContent = plan.qtypes.join(", ");
  byId("plan-attempts").textContent = String(plan.planned_attempts);
  setDetails([
    ["Domains", plan.domains.join(", ")],
    ["Resolvers", plan.resolvers.map(r => r.name + " = " + r.endpoint).join(", ")],
    ["Transport", plan.transport],
    ["Timeout", plan.timeout_ms + " ms"],
    ["Concurrency", String(plan.concurrency)],
    ["Overall budget", plan.overall_budget_ms / 1000 + " s"]
  ]);
  planPanel.hidden = false;
  message("form-message", "Configuration validated. No DNS packets sent.");
}
async function validatePlan() {
  if (operation !== null || checkingHealth || !healthReady || !estimate() || !form.reportValidity()) return;
  const config = readConfig();
  const requestedRevision = revision;
  operation = "validating";
  validatedPlan = null;
  planPanel.hidden = true;
  syncControls();
  message("form-message", "Validating scan configuration…");
  try {
    const plan = await fetchJson("/api/v1/plans", jsonPost(config));
    if (requestedRevision === revision) renderPlan(plan);
  } catch (err) {
    if (requestedRevision === revision) message("form-message", "ERROR · " + err.message);
  } finally {
    operation = null;
    syncControls();
  }
}
function isCount(n) { return Number.isSafeInteger(n) && n >= 0; }
function finiteNonnegative(n) { return Number.isFinite(n) && n >= 0; }
function validateReport(report) {
  const run = report?.run;
  const c = run?.counts;
  const fields = ["planned", "started", "completed", "budget_cancelled", "not_started", "engine_errors"];
  const validCounts = c && fields.every(key => isCount(c[key]))
    && c.planned <= 200 && c.planned > 0
    && c.planned === c.completed + c.budget_cancelled + c.not_started + c.engine_errors
    && c.started === c.completed + c.budget_cancelled + c.engine_errors;
  if (report?.stage !== 5 || report.schema_version !== 1 || !/^[a-f0-9]{32}$/.test(report.report_id)
      || run?.stage !== 4 || !["complete", "partial"].includes(run.status) || !validCounts
      || (run.status === "complete") !== (c.completed === c.planned)
      || !finiteNonnegative(run.elapsed_ms) || !Array.isArray(run.samples) || run.samples.length !== c.planned
      || !Array.isArray(report.resolver_summaries) || !Array.isArray(report.comparisons)) {
    throw new Error("Unexpected scan report. The previous result has been preserved.");
  }
  const statuses = ["completed", "budget_cancelled", "not_started", "engine_error"];
  const outcomes = ["response", "timeout", "network_error", "invalid_response", "truncated", "tcp_fallback_failed"];
  const summaryCounts = ["planned","completed","valid_replies","address_replies","timeouts","fallback_timeouts","tcp_fallbacks"];
  if (!run.samples.every(s => typeof s?.job?.resolver?.name === "string" && typeof s.job.domain === "string"
      && ["A", "AAAA"].includes(s.job.qtype) && isCount(s.job.attempt)
      && statuses.includes(s.status) && isCount(s.sequence)
      && (s.status !== "completed" || (s.attempt && outcomes.includes(s.attempt.outcome))))
      || !report.resolver_summaries.every(s => s?.resolver && typeof s.resolver.name === "string"
        && summaryCounts.every(k => isCount(s[k]))
        && s.completed <= s.planned && s.valid_replies <= s.completed && s.address_replies <= s.valid_replies
        && (s.reply_rate_pct === null || (finiteNonnegative(s.reply_rate_pct) && s.reply_rate_pct <= 100))
        && (s.latency === null || (finiteNonnegative(s.latency?.p50_ms) && finiteNonnegative(s.latency?.p95_ms)
          && isCount(s.latency?.sample_size))))
      || report.resolver_summaries.reduce((sum,s) => sum+s.planned,0) !== c.planned
      || report.resolver_summaries.reduce((sum,s) => sum+s.completed,0) !== c.completed
      || !report.comparisons.every(cmp => cmp && typeof cmp.domain === "string" && Array.isArray(cmp.resolvers)
        && isCount(cmp.comparable_resolvers) && isCount(cmp.planned_resolvers)
        && cmp.resolvers.every(o => o?.resolver && Array.isArray(o.signatures)
          && o.signatures.every(sig => sig && Array.isArray(sig.addresses))))) {
    throw new Error("Scan report is missing expected evidence. The previous result has been preserved.");
  }
  return report;
}
function ms(value) { return finiteNonnegative(value) ? value.toFixed(2) + " ms" : "N/A"; }
function pct(value) { return finiteNonnegative(value) ? value.toFixed(1) + "%" : "N/A"; }
function title(value) {
  return String(value || "unknown").replace(/_/g, " ").replace(/^./, c => c.toUpperCase());
}
function rcodeLabel(value) {
  return ({0:"NOERROR",1:"FORMERR",2:"SERVFAIL",3:"NXDOMAIN",4:"NOTIMP",5:"REFUSED",6:"YXDOMAIN",7:"YXRRSET",8:"NXRRSET",9:"NOTAUTH",10:"NOTZONE"})[value] || "RCODE " + value;
}
function clip(value, max = 240) {
  const s = String(value ?? "");
  return s.length > max ? s.slice(0, max) + "… (see JSON)" : s;
}
function addressText(addresses) {
  if (!Array.isArray(addresses) || !addresses.length) return "No observed addresses";
  return addresses.slice(0, 6).join(", ") + (addresses.length > 6 ? " … (+" + (addresses.length - 6) + "; see JSON)" : "");
}
function cell(row, value, className) {
  const el = textNode("td", value, className);
  row.append(el);
  return el;
}
function renderResolvers(summaries) {
  const rows = byId("resolver-rows");
  const bars = byId("latency-bars");
  rows.replaceChildren();
  bars.replaceChildren();
  const available = summaries.map(s => s.latency?.p50_ms).filter(finiteNonnegative);
  const chartMax = available.length ? Math.max(1, ...available) : 1;
  byId("chart-scale").textContent = available.length ? "0 — " + ms(chartMax) : "No valid replies";
  for (const s of summaries) {
    const tr = document.createElement("tr");
    const name = cell(tr, s.resolver.name, "cell-strong");
    name.append(textNode("span", s.resolver.endpoint, "cell-secondary mono"));
    cell(tr, s.completed + "/" + s.planned, "mono");
    const replies = cell(tr, s.valid_replies, "mono");
    replies.className = "";
    replies.append(textNode("span", s.address_replies + " address replies", "cell-secondary"));
    cell(tr, pct(s.reply_rate_pct), "mono");
    cell(tr, s.timeouts + s.fallback_timeouts, "mono");
    cell(tr, ms(s.latency?.p50_ms), "mono");
    cell(tr, ms(s.latency?.p95_ms), "mono");
    cell(tr, s.tcp_fallbacks, "mono");
    rows.append(tr);
    const bar = document.createElement("div");
    bar.className = "bar-row";
    bar.append(textNode("span", s.resolver.name, "bar-name"));
    const track = document.createElement("div");
    track.className = "bar-track";
    track.setAttribute("aria-hidden", "true");
    if (finiteNonnegative(s.latency?.p50_ms)) {
      const progress = document.createElement("progress");
      progress.max = chartMax;
      progress.value = s.latency.p50_ms;
      track.append(progress);
    }
    bar.append(track, textNode("span", s.latency ? ms(s.latency.p50_ms) + " · n=" + s.latency.sample_size : "N/A · n=0", "bar-value mono"));
    bars.append(bar);
  }
}
function renderComparisons(comparisons) {
  const rows = byId("comparison-rows");
  rows.replaceChildren();
  for (const cmp of comparisons) {
    const tr = document.createElement("tr");
    cell(tr, cmp.domain, "mono");
    cell(tr, cmp.qtype, "mono");
    cell(tr, title(cmp.status), "cell-strong");
    cell(tr, cmp.comparable_resolvers + "/" + cmp.planned_resolvers, "mono");
    const evidence = cell(tr, "");
    const details = document.createElement("details");
    details.append(textNode("summary", "Observed signatures"));
    for (const observation of cmp.resolvers) {
      const p = textNode("p", "", "mono");
      p.append(textNode("strong", (observation.resolver?.name || "Resolver") + " · " + observation.complete_replies + " replies"));
      const signatures = Array.isArray(observation.signatures) ? observation.signatures : [];
      if (!signatures.length) p.append(textNode("span", "No comparable reply", "cell-secondary"));
      for (const signature of signatures.slice(0, 8)) {
        p.append(textNode("span", rcodeLabel(signature.rcode) + " · " + addressText(signature.addresses), "cell-secondary"));
      }
      if (signatures.length > 8) p.append(textNode("span", "Additional signatures in JSON", "cell-secondary"));
      details.append(p);
    }
    evidence.append(details);
    rows.append(tr);
  }
}
function sampleOutcome(sample) {
  return sample.status === "completed" ? sample.attempt?.outcome || "engine_error" : sample.status;
}
function renderSamples() {
  if (!currentReport) return;
  const samples = currentReport.run.samples;
  const resolver = byId("resolver-filter").value;
  const outcome = byId("outcome-filter").value;
  const filtered = samples.filter(s => (!resolver || s.job.resolver.name === resolver) && (!outcome || sampleOutcome(s) === outcome));
  const rows = byId("sample-rows");
  rows.replaceChildren();
  byId("sample-count").textContent = "Showing " + filtered.length + " of " + samples.length + " planned samples.";
  if (!filtered.length) {
    const tr = document.createElement("tr");
    const empty = cell(tr, "No samples match these filters.");
    empty.colSpan = 8;
    rows.append(tr);
    return;
  }
  for (const s of filtered) {
    const tr = document.createElement("tr");
    const a = s.attempt;
    cell(tr, s.sequence, "mono");
    const domain = cell(tr, s.job.domain, "mono");
    domain.append(textNode("span", s.job.qtype, "cell-secondary"));
    cell(tr, s.job.resolver.name, "mono");
    cell(tr, s.job.attempt, "mono");
    cell(tr, title(sampleOutcome(s)), "cell-strong");
    const transport = a ? String(a.initial_transport).toUpperCase() + (a.tcp_fallback ? " → " + String(a.final_transport).toUpperCase() : "") : "—";
    cell(tr, transport, "mono");
    cell(tr, a ? ms(a.elapsed_ms) : "—", "mono");
    const evidence = cell(tr, a?.response?.rcode_name || "—");
    if (a?.response) evidence.append(textNode("span", addressText(a.response.observed_addresses), "cell-secondary mono"));
    if (a?.failure) evidence.append(textNode("span", clip(a.failure.kind + ": " + a.failure.message), "cell-secondary"));
    if (s.error) evidence.append(textNode("span", clip(s.error), "cell-secondary"));
    rows.append(tr);
  }
}
function csvPath(report) {
  if (!report || !/^[a-f0-9]{32}$/.test(report.report_id)) return null;
  const expected = "/api/v1/scans/" + report.report_id + "/samples.csv";
  return report.csv_url === expected ? expected : null;
}
const outcomeLabels = [
  ["noerror_address", "NOERROR · address"],
  ["noerror_empty", "NOERROR · no address"],
  ["nonzero_rcode", "Nonzero RCODE"],
  ["timeout", "Direct timeout"],
  ["network_error", "Network error"],
  ["invalid_response", "Invalid response"],
  ["truncated", "Truncated"],
  ["tcp_fallback_failed", "TCP fallback failed"],
  ["budget_cancelled", "Budget cancelled"],
  ["not_started", "Not started"],
  ["engine_error", "Engine error"],
  ["missing_evidence", "Missing evidence"]
];
function validBreakdown(b) {
  return b && isCount(b.planned) && isCount(b.completed) && isCount(b.valid_replies)
    && isCount(b.address_replies) && b.outcomes && outcomeLabels.every(([key]) => isCount(b.outcomes[key]))
    && outcomeLabels.reduce((total,[key])=>total+b.outcomes[key],0)===b.planned
    && b.rcodes && typeof b.rcodes==="object"
    && Object.values(b.rcodes).every(isCount)
    && (b.latency === null || (isCount(b.latency?.sample_size) && finiteNonnegative(b.latency?.population_stddev_ms)));
}
function checkAnalytics(analytics) {
  return analytics?.analytics_version===1 && validBreakdown(analytics.overall)
    && Array.isArray(analytics.per_resolver)
    && analytics.per_resolver.every(r=>typeof r?.resolver?.name==="string" && validBreakdown(r.breakdown))
    && Array.isArray(analytics.per_query)
    && analytics.per_query.every(q=>typeof q?.domain==="string" && validBreakdown(q.breakdown))
    && analytics.comparison_overview;
}
function headers(container, labels) {
  const target = byId(container);
  const tr = document.createElement("tr");
  for (const label of labels) {
    const th = textNode("th",label);
    th.setAttribute("scope","col");
    tr.append(th);
  }
  target.replaceChildren(tr);
}
function renderAnalytics(analytics) {
  const panel=byId("analytics-panel");
  const overview=byId("comparison-overview");
  if (!checkAnalytics(analytics)) {
    panel.hidden=true;
    overview.hidden=true;
    return;
  }
  const a=analytics.overall;
  byId("analytic-address-yield").textContent=pct(a.address_yield_pct);
  byId("analytic-timeout-rate").textContent=pct(a.timeout_rate_pct);
  byId("analytic-dispersion").textContent=ms(a.latency?.population_stddev_ms);
  const resolverRows=byId("advanced-resolver-rows");
  resolverRows.replaceChildren();
  for (const r of analytics.per_resolver) {
    const b=r.breakdown,l=b.latency;
    const tr=document.createElement("tr");
    cell(tr,r.resolver.name,"cell-strong");
    cell(tr,l?.sample_size ?? 0,"mono");
    for (const value of [l?.min_ms,l?.mean_ms,l?.max_ms,l?.range_ms,l?.population_stddev_ms]) cell(tr,ms(value),"mono");
    cell(tr,pct(b.address_yield_pct),"mono");
    cell(tr,pct(b.timeout_rate_pct),"mono");
    resolverRows.append(tr);
  }
  const groups=[{name:"Overall",b:a},...analytics.per_resolver.map(r=>({name:r.resolver.name,b:r.breakdown}))];
  const codes=[...new Set(groups.flatMap(r=>Object.keys(r.b.rcodes)))].sort();
  headers("rcode-columns",["Resolver","Valid replies",...codes]);
  const rc=byId("rcode-rows");
  rc.replaceChildren();
  for (const r of groups) {
    const tr=document.createElement("tr");
    cell(tr,r.name,"cell-strong");
    cell(tr,r.b.valid_replies,"mono");
    for (const code of codes) cell(tr,r.b.rcodes[code] ?? 0,"mono");
    rc.append(tr);
  }
  headers("outcome-columns",["Outcome",...groups.map(r=>r.name)]);
  const oc=byId("outcome-rows");
  oc.replaceChildren();
  for (const [key,label] of outcomeLabels) {
    const tr=document.createElement("tr");
    cell(tr,label,"cell-strong");
    for (const r of groups) cell(tr,r.b.outcomes[key],"mono");
    oc.append(tr);
  }
  const total=document.createElement("tr");
  cell(total,"Total planned","cell-strong");
  for (const r of groups) cell(total,r.b.planned,"mono");
  oc.append(total);
  const fallback=document.createElement("tr");
  cell(fallback,"Of failed fallbacks: timeouts","cell-strong");
  for (const r of groups) cell(fallback,r.b.fallback_timeouts,"mono");
  oc.append(fallback);
  const qr=byId("query-analytics-rows");
  qr.replaceChildren();
  for (const q of analytics.per_query) {
    const b=q.breakdown,tr=document.createElement("tr");
    cell(tr,q.domain,"mono"); cell(tr,q.qtype,"mono");
    cell(tr,b.completed+"/"+b.planned,"mono"); cell(tr,b.valid_replies,"mono");
    cell(tr,b.address_replies,"mono"); cell(tr,pct(b.reply_rate_pct),"mono");
    cell(tr,ms(b.latency?.p50_ms),"mono"); cell(tr,ms(b.latency?.p95_ms),"mono");
    qr.append(tr);
  }
  const c=analytics.comparison_overview;
  overview.textContent=c.consistent+" consistent · "+c.different+" different · "+c.insufficient_data+" insufficient data · "+c.full_coverage_groups+"/"+c.groups+" with all resolvers · "+c.variable_resolver_groups+" variable resolver/group pairs";
  overview.hidden=false;
  panel.hidden=false;
}
async function downloadCsv() {
  const path=csvPath(currentReport);
  if (!path || downloadingCsv) return;
  const id=currentReport.report_id;
  downloadingCsv=true; syncControls();
  const controller=new AbortController();
  const timer=setTimeout(()=>controller.abort(),15000);
  try {
    const res=await fetch(path,{cache:"no-store",signal:controller.signal});
    if (res.status===404) throw new Error("Report no longer retained. Load latest or run a new scan.");
    if (!res.ok) throw new Error("CSV download failed (HTTP "+res.status+").");
    if (!res.headers.get("Content-Type")?.startsWith("text/csv")) throw new Error("Unexpected CSV response.");
    downloadBlob(await res.blob(),"rusif-samples-"+id+".csv");
    message("results-message","CSV downloaded from the retained Rust report.");
  } catch (err) {
    message("results-message","ERROR · "+err.message);
  } finally {
    clearTimeout(timer);
    downloadingCsv=false; syncControls();
  }
}

function renderReport(data) {
  const report = validateReport(data);
  const run = report.run;
  const c = run.counts;
  const valid = report.resolver_summaries.reduce((sum, s) => sum + s.valid_replies, 0);
  const incomplete = c.budget_cancelled + c.not_started + c.engine_errors;
  const date = new Date(run.started_at_unix_ms);
  byId("report-status").textContent = run.status === "complete" ? "Complete scan" : "Partial scan";
  byId("report-duration").textContent = (run.elapsed_ms / 1000).toFixed(2) + " s elapsed";
  byId("report-identity").textContent = "ID " + report.report_id + " · " + (Number.isFinite(date.valueOf()) ? date.toISOString() : "Start time unavailable");
  byId("metric-planned").textContent = String(c.planned);
  byId("metric-completed").textContent = String(c.completed);
  byId("metric-completed-detail").textContent = "Of " + c.planned + " planned";
  byId("metric-replies").textContent = String(valid);
  byId("metric-replies-detail").textContent = "Of " + c.completed + " completed";
  byId("metric-incomplete").textContent = String(incomplete);
  byId("metric-incomplete-detail").textContent = c.not_started + " queued · " + c.budget_cancelled + " cancelled · " + c.engine_errors + " engine errors";
  const notice = run.status === "partial"
    ? "Partial report: completed evidence is available. Unstarted and budget-cancelled jobs are not DNS timeouts."
    : (valid === 0 ? "All jobs completed, but no valid DNS replies were received." : "");
  message("report-notice", notice);
  renderResolvers(report.resolver_summaries);
  renderComparisons(report.comparisons);
  renderAnalytics(report.analytics);
  const resolverFilter = byId("resolver-filter");
  resolverFilter.replaceChildren(textNode("option", "All resolvers"));
  resolverFilter.firstChild.value = "";
  for (const summary of report.resolver_summaries) {
    const option = textNode("option", summary.resolver.name);
    option.value = summary.resolver.name;
    resolverFilter.append(option);
  }
  resolverFilter.value = "";
  byId("outcome-filter").value = "";
  currentReport = report;
  renderSamples();
  byId("empty-results").hidden = true;
  byId("report-panel").hidden = false;
  byId("results-subtitle").textContent = run.measurement_vantage_point === "local_rust_process"
    ? "Measurements from the local Rust process."
    : "Test fixture or other vantage point: " + String(run.measurement_vantage_point || "unspecified");
  syncControls();
}
function showActivity(heading, detail, running = false) {
  byId("activity-title").textContent = heading;
  byId("activity-message").textContent = detail;
  byId("activity-panel").hidden = false;
  byId("activity-time").hidden = !running;
}
function startActivity() {
  const start = performance.now();
  showActivity("Scan running", "Rusif is querying the selected endpoints. The server returns a report when scanning ends.", true);
  const tick = () => { byId("activity-time").textContent = Math.floor((performance.now() - start) / 1000) + " s"; };
  tick();
  activityTimer = setInterval(tick, 1000);
}
function stopActivity() {
  if (activityTimer !== null) clearInterval(activityTimer);
  activityTimer = null;
  byId("activity-time").hidden = true;
}
async function runScan(event) {
  event.preventDefault();
  if (operation !== null || checkingHealth || loadingLatest || !healthReady || externalBusy || !estimate() || !form.reportValidity()) return;
  const config = readConfig();
  operation = "scanning";
  message("form-message", "");
  message("results-message", "");
  startActivity();
  syncControls();
  try {
    const data = await fetchJson("/api/v1/scans", jsonPost(config), Math.max(115000, apiBudgetMs + 25000));
    renderReport(data);
    byId("activity-panel").hidden = true;
    location.hash = "#results";
    showView();
    byId("results-heading").focus();
  } catch (err) {
    const detail = "ERROR · " + err.message;
    if (err.status === 409) externalBusy = true;
    showActivity("Scan not completed", detail + " Check connection or load latest before retrying.");
    message("form-message", detail);
  } finally {
    stopActivity();
    operation = null;
    await refreshHealth();
    syncControls();
  }
}
function downloadJson(data, name) {
  if (!data) return;
  downloadBlob(new Blob([JSON.stringify(data, null, 2) + "\n"], { type: "application/json" }), name);
}
function downloadBlob(blob,name) {
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = name;
  document.body.appendChild(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}
async function refreshHealth() {
  if (checkingHealth) return;
  checkingHealth = true;
  syncControls();
  try {
    const health = await fetchJson("/api/v1/health");
    if (health?.stage !== 5 || health.measurement_enabled !== true || health.status !== "ready") throw new Error("Unexpected backend health contract.");
    healthReady = true;
    externalBusy = health.scan_busy === true;
    if (finiteNonnegative(health.overall_budget_ms) && health.overall_budget_ms <= 90000) apiBudgetMs = health.overall_budget_ms;
    byId("footer-version").textContent = String(health.version);
    byId("about-version").textContent = String(health.version);
    if (externalBusy && operation === null) {
      showActivity("Backend busy", "A scan is already running. Check connection again when it finishes, then load latest.");
    } else if (byId("activity-title").textContent === "Backend busy") {
      byId("activity-panel").hidden = true;
    } else if (byId("activity-title").textContent === "Backend unavailable") {
      byId("activity-panel").hidden = true;
    }
  } catch {
    healthReady = false;
    externalBusy = false;
    showActivity("Backend unavailable", "Start the local Rusif server, then choose Check connection.");
  } finally {
    checkingHealth = false;
    syncControls();
  }
}
async function loadLatest(quiet = false) {
  if (!healthReady || loadingLatest || operation !== null) return;
  loadingLatest = true;
  syncControls();
  try {
    const report = await fetchJson("/api/v1/scans/latest");
    renderReport(report);
    message("results-message", quiet ? "" : "Latest retained report loaded.");
    if (byId("activity-title").textContent === "Scan not completed" && !externalBusy) byId("activity-panel").hidden = true;
  } catch (err) {
    if (err.status === 404) {
      if (!quiet) message("results-message", currentReport
        ? "No report retained by server. The displayed report is a browser copy."
        : "No report retained yet. Run a scan first.");
    } else message("results-message", "ERROR · " + err.message);
  } finally {
    loadingLatest = false;
    syncControls();
  }
}
form.addEventListener("input", changed);
form.addEventListener("change", changed);
form.addEventListener("submit", runScan);
byId("validate-button").addEventListener("click", validatePlan);
byId("restore-domains").addEventListener("click", () => {
  byId("domains").value = "example.com\nitb.ac.id\nicann.org";
  changed();
});
byId("download-plan").addEventListener("click", () => downloadJson(validatedPlan, "rusif-scan-plan.json"));
byId("download-report").addEventListener("click", () => {
  if (currentReport) downloadJson(currentReport, "rusif-report-" + currentReport.report_id + ".json");
});
byId("download-csv").addEventListener("click", downloadCsv);
byId("load-latest").addEventListener("click", () => loadLatest());
byId("refresh-health").addEventListener("click", async () => {
  await refreshHealth();
  if (healthReady && !currentReport) await loadLatest(true);
});
byId("resolver-filter").addEventListener("change", renderSamples);
byId("outcome-filter").addEventListener("change", renderSamples);
byId("skip-link").addEventListener("click", event => {
  event.preventDefault();
  byId("main-content").focus();
});
window.addEventListener("hashchange", showView);
showView();
toggleCustom();
syncControls();
(async () => { await refreshHealth(); if (healthReady) await loadLatest(true); })();

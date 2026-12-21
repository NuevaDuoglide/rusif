// Lightweight DOM/fetch test double; no real browser or Rust backend.
// Run with: node scripts/check_ui_logic.cjs
"use strict";
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const root = path.resolve(__dirname, "..");
const html = fs.readFileSync(path.join(root, "web/index.html"), "utf8");
const css = fs.readFileSync(path.join(root, "web/app.css"), "utf8");
const js = fs.readFileSync(path.join(root, "web/app.js"), "utf8");
const ids = [...html.matchAll(/\bid="([^"]+)"/g)].map((match) => match[1]);
assert.equal(new Set(ids).size, ids.length, "duplicate element IDs");
for (const match of js.matchAll(/byId\("([^"]+)"\)/g)) {
  assert(ids.includes(match[1]), `missing #${match[1]}`);
}
for (const match of html.matchAll(/\bfor="([^"]+)"/g)) {
  assert(ids.includes(match[1]), `label missing input: ${match[1]}`);
}
assert.deepEqual([...new Set(css.match(/#[0-9a-fA-F]{6}\b/g))].sort(), ["#00171f", "#003459", "#ffffff"]);
assert(!/\binnerHTML\s*=/.test(js), "user strings should not be assigned to innerHTML");
assert(!/<script[^>]*>[^<]+<\/script>/.test(html), "no inline scripts");
console.log("PASS: HTML IDs, labels, three-color CSS and external scripts");

class Element {
  constructor() {
    this.value = ""; this.checked = false; this.hidden = false; this.disabled = false;
    this.textContent = ""; this.listeners = {}; this.attributes = {}; this.children = [];
    this.dataset = {};
  }
  addEventListener(event, handler) { this.listeners[event] = handler; }
  setAttribute(key, value) { this.attributes[key] = value; }
  removeAttribute(key) { delete this.attributes[key]; }
  replaceChildren() { this.children = []; }
  append(...children) { this.children.push(...children); }
  appendChild(child) { this.children.push(child); }
  remove() {}
  click() { this.listeners.click?.(); }
}
const elements = Object.fromEntries(ids.map(id => [id, new Element()]));
const set = (id, value) => { elements[id].value = String(value); };
set("domains", "example.com\nitb.ac.id\nicann.org");
set("attempts", 5); set("timeout", 2000); set("concurrency", 4); set("transport", "auto");
set("custom-name", "custom");
const select = { resolver: ["cloudflare", "google"], qtype: ["A"] };
const nav = ["scan", "results", "about"].map(view => Object.assign(new Element(), {dataset:{nav:view}}));
const views = ["scan", "results", "about"].map(view => Object.assign(new Element(), {dataset:{view}}));
const form = elements["scan-form"];
form.querySelectorAll = (selector) => {
  const key = selector.match(/name="([^"]+)"/)?.[1];
  return (select[key] || []).map(value => ({value}));
};
form.reportValidity = () => true;
let captured = null;
let forceError = false;
const location = {hash:"#scan"};
const windowListeners = {};
const context = vm.createContext({
  document: {
    getElementById: (id) => elements[id],
    querySelectorAll: (selector) => selector === "[data-view]" ? views : nav,
    createElement: () => new Element(),
    body: new Element()
  },
  window: {addEventListener: (key, handler)=>{windowListeners[key]=handler;}},
  location, console, Blob, URL, setTimeout,
  fetch: async (url, options) => {
    if (url === "/api/v1/health") return {ok:true,json:async()=>({stage:1, measurement_enabled:false,status:"ready",version:"0.1.0"})};
    assert.equal(url, "/api/v1/plans");
    captured = JSON.parse(options.body);
    if (forceError) return {ok:false,status:400,json:async()=>({error:{field:"domains",message:"Invalid DNS hostname"}})};
    return {ok:true,json:async()=>({
      ...captured, domains: captured.domains.map(x=>x+"."),
      stage:1, dry_run:true, planned_attempts:captured.domains.length*captured.resolvers.length*captured.qtypes.length*captured.attempts,
      overall_budget_ms:90000
    })};
  }
});
vm.runInContext(js, context, {filename:"app.js"});
const nextTick = () => new Promise(resolve => setImmediate(resolve));

(async ()=>{
  await nextTick();
  assert.equal(elements["runtime-status"].textContent, "LOCAL / READY");
  assert.equal(elements["planned-count"].textContent, "30");
  assert.equal(elements["validate-button"].disabled, false);
  select.qtype.push("AAAA");
  form.listeners.change();
  assert.equal(elements["planned-count"].textContent, "60");
  elements["custom-enabled"].checked = true;
  set("custom-endpoint", "127.0.0.1:5353");
  form.listeners.change();
  assert.equal(elements["planned-count"].textContent, "90");
  assert.equal(elements["custom-fields"].hidden, false);
  elements["custom-enabled"].checked = false;
  form.listeners.change();
  assert.equal(elements["planned-count"].textContent, "60");
  console.log("PASS: default, QTYPE and custom resolver workload");

  await form.listeners.submit({preventDefault(){}});
  assert.equal(captured.domains.length, 3);
  assert.equal(captured.qtypes.length, 2);
  assert.equal(elements["plan-panel"].hidden, false);
  assert.equal(elements["plan-attempts"].textContent, "60");
  form.listeners.input();
  assert.equal(elements["plan-panel"].hidden, true);
  console.log("PASS: API request and validated plan state using fixture");

  forceError = true;
  await form.listeners.submit({preventDefault(){}});
  assert.match(elements["form-message"].textContent, /Invalid DNS hostname/);
  assert.equal(elements["plan-panel"].hidden, true);
  set("domains", Array.from({length:10},(_,i)=>`host${i}.example`).join("\n"));
  set("attempts", 10);
  form.listeners.change();
  assert.equal(elements["planned-count"].textContent, "400");
  assert.equal(elements["validate-button"].disabled, true);
  location.hash="#results";
  windowListeners.hashchange();
  assert.equal(views[1].hidden,false);
  assert.equal(views[0].hidden,true);
  console.log("PASS: validation error, workload limit and navigation");
  console.log("UI LOGIC CHECK: PASS (DOM/fetch test double, not a rendered browser).");
})().catch(error=>{console.error(error);process.exitCode=1;});

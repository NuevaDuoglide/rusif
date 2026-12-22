// Stage 6 regression: real app.js with a small deterministic DOM/fetch double.
// Browser rendering is checked separately by check_ui_mock.py.
"use strict";
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const {performance} = require("node:perf_hooks");
const root = path.resolve(__dirname, "..");
const html = fs.readFileSync(path.join(root, "web/index.html"), "utf8");
const css = fs.readFileSync(path.join(root, "web/app.css"), "utf8");
const js = fs.readFileSync(path.join(root, "web/app.js"), "utf8");
const ids = [...html.matchAll(/\bid="([^"]+)"/g)].map(m => m[1]);
assert.equal(new Set(ids).size, ids.length);
for (const m of js.matchAll(/byId\("([^"]+)"\)/g)) assert(ids.includes(m[1]), "missing #" + m[1]);
for (const m of html.matchAll(/\bfor="([^"]+)"/g)) assert(ids.includes(m[1]), "missing label " + m[1]);
assert.deepEqual([...new Set(css.match(/#[0-9a-fA-F]{6}\b/g))].sort(), ["#00171f", "#003459", "#ffffff"]);
assert(!/\binnerHTML\s*=/.test(js));
assert(!/<script[^>]*>[^<]+<\/script>/.test(html));
assert(!/\bstyle=/.test(html));
console.log("PASS: HTML IDs, labels, palette, external scripts");

class Element {
  constructor() {
    this.value = ""; this.checked = false; this.hidden = false; this.disabled = false;
    this.textContent = ""; this.listeners = {}; this.attributes = {}; this.children = [];
    this.dataset = {}; this.className = "";
  }
  get firstChild() { return this.children[0]; }
  addEventListener(e, handler) { this.listeners[e] = handler; }
  setAttribute(k,v) { this.attributes[k] = v; }
  removeAttribute(k) { delete this.attributes[k]; }
  replaceChildren(...children) { this.children = children; }
  append(...children) { this.children.push(...children); }
  appendChild(child) { this.children.push(child); }
  focus() {}
  click() { return this.listeners.click?.({preventDefault(){}}); }
  remove() {}
}
const elements = Object.fromEntries(ids.map(id => [id, new Element()]));
const set = (id, value) => { elements[id].value = String(value); };
set("domains", "example.com\nitb.ac.id\nicann.org"); set("attempts", 5);
set("timeout", 2000); set("concurrency", 4); set("transport", "auto");
set("custom-name", "custom"); set("custom-name-2", "custom2");
const selected = { resolver:["cloudflare","google"], qtype:["A"] };
const nav = ["scan","results","about"].map(view => Object.assign(new Element(),{dataset:{nav:view}}));
const views = ["scan","results","about"].map(view => Object.assign(new Element(),{dataset:{view}}));
const form = elements["scan-form"];
form.querySelectorAll = selector => (selected[selector.match(/name="([^"]+)"/)?.[1]] || []).map(value=>({value}));
form.reportValidity = () => true;
let captured, lastReport;
let forceError = false, scanMode = "complete", pendingResolver;
let scanCalls = 0, healthOffline = false;
const location = {hash:"#scan"};
const listeners = {};
const response = (status,data) => ({ok:status>=200&&status<300,status,json:async()=>data});
function report(partial = false) {
  const resolver = {name:"fixture", endpoint:"127.0.0.1:53535"};
  const planned = 2, completed = partial ? 1 : 2;
  const sample = n => ({
    sequence:n,job:{resolver,domain:"example.com.",qtype:"A",attempt:n},
    status:partial&&n===2?"budget_cancelled":"completed",
    attempt:partial&&n===2?null:{outcome:"response",initial_transport:"udp",final_transport:"udp",tcp_fallback:false,elapsed_ms:2,response:{rcode_name:"NOERROR",observed_addresses:["192.0.2.10"]}}
  });
  const outcomes={noerror_address:completed,noerror_empty:0,nonzero_rcode:0,timeout:0,network_error:0,invalid_response:0,truncated:0,tcp_fallback_failed:0,budget_cancelled:partial?1:0,not_started:0,engine_error:0,missing_evidence:0};
  const breakdown={planned,completed,valid_replies:completed,address_replies:completed,reply_rate_pct:100,address_yield_pct:100,timeout_rate_pct:0,
    outcomes,rcodes:{NOERROR:completed},tcp_fallbacks:0,fallback_timeouts:0,
    latency:{sample_size:completed,min_ms:2,mean_ms:2,p50_ms:2,p95_ms:2,max_ms:2,population_stddev_ms:0,range_ms:0}};
  return {
    stage:5,schema_version:1,report_id:"0".repeat(32),csv_url:"/api/v1/scans/"+"0".repeat(32)+"/samples.csv",
    analytics:{analytics_version:1,overall:breakdown,per_resolver:[{resolver,breakdown}],per_query:[{domain:"example.com.",qtype:"A",breakdown}],
      comparison_overview:{groups:1,consistent:0,different:0,insufficient_data:1,full_coverage_groups:1,variable_resolver_groups:0}},
    run:{stage:4,status:partial?"partial":"complete",elapsed_ms:10,started_at_unix_ms:0,measurement_vantage_point:"browser_mock_fixture",
      counts:{planned,started:2,completed,budget_cancelled:partial?1:0,not_started:0,engine_errors:0}, samples:[sample(1),sample(2)]},
    resolver_summaries:[{resolver,planned,completed,valid_replies:completed,address_replies:completed,timeouts:0,fallback_timeouts:0,tcp_fallbacks:0,reply_rate_pct:100,latency:{p50_ms:2,p95_ms:2,sample_size:completed}}],
    comparisons:[{domain:"example.com.",qtype:"A",status:"insufficient_data",comparable_resolvers:1,planned_resolvers:1,resolvers:[{resolver,complete_replies:completed,signatures:[{rcode:0,addresses:["192.0.2.10"]}]}]}]
  };
}
const context = vm.createContext({
  document:{getElementById:id=>elements[id],querySelectorAll:sel=>sel==="[data-view]"?views:nav,createElement:()=>new Element(),body:new Element()},
  window:{addEventListener:(key,handler)=>{listeners[key]=handler;}},
  location,console,Blob,URL,AbortController,performance,setTimeout,clearTimeout,setInterval,clearInterval,
  fetch:async (url,opts)=>{
    if(url==="/api/v1/health"){
      if(healthOffline) throw new Error("offline");
      return response(200,{stage:5,measurement_enabled:true,status:"ready",scan_busy:false,version:"0.1.0",overall_budget_ms:90000});
    }
    if(url==="/api/v1/scans/latest") return lastReport?response(200,lastReport):response(404,{error:{message:"Not found"}});
    if(url.endsWith("/samples.csv")) return {ok:true,status:200,headers:{get:()=>"text/csv; charset=utf-8"},blob:async()=>new Blob(["report_id,sequence\r\nfixture,1\r\n"],{type:"text/csv"})};
    captured = JSON.parse(opts.body);
    if(url==="/api/v1/plans"){
      if(forceError) return response(400,{error:{field:"domains",message:"Invalid DNS hostname"}});
      return response(200,{...captured,domains:captured.domains.map(x=>x+"."),stage:1,dry_run:true,planned_attempts:captured.domains.length*captured.resolvers.length*captured.qtypes.length*captured.attempts,overall_budget_ms:90000});
    }
    assert.equal(url,"/api/v1/scans"); scanCalls++;
    if(scanMode==="busy") return response(409,{error:{message:"Another scan is running."}});
    if(scanMode==="invalid") return response(200,{stage:5});
    if(scanMode==="deferred") await new Promise(resolve=>{pendingResolver=resolve;});
    lastReport = report(scanMode==="partial");
    return response(200,lastReport);
  }
});
vm.runInContext(js,context,{filename:"app.js"});
const tick=()=>new Promise(resolve=>setImmediate(resolve));
const submit=()=>form.listeners.submit({preventDefault(){}});
const validate=()=>elements["validate-button"].click();
(async()=>{
  await tick();
  assert.equal(elements["runtime-status"].textContent,"LOCAL / READY");
  assert.equal(elements["planned-count"].textContent,"30");
  assert.equal(scanCalls,0);
  selected.qtype.push("AAAA"); form.listeners.change();
  assert.equal(elements["planned-count"].textContent,"60");
  elements["custom-enabled"].checked=true;set("custom-endpoint","127.0.0.1:53535");form.listeners.change();
  elements["custom-enabled-2"].checked=true;set("custom-endpoint-2","127.0.0.1:53536");form.listeners.change();
  assert.equal(elements["planned-count"].textContent,"120");
  elements["custom-enabled"].checked=elements["custom-enabled-2"].checked=false;form.listeners.change();
  assert.equal(elements["planned-count"].textContent,"60");
  await validate();assert.equal(elements["plan-panel"].hidden,false);assert.equal(elements["plan-attempts"].textContent,"60");
  assert.equal(scanCalls,0);form.listeners.input();assert.equal(elements["plan-panel"].hidden,true);
  forceError=true;await validate();assert.match(elements["form-message"].textContent,/Invalid DNS hostname/);forceError=false;
  set("attempts",10);set("domains",Array.from({length:10},(_,i)=>"host"+i+".example").join("\n"));form.listeners.change();
  assert.equal(elements["planned-count"].textContent,"400");assert.equal(elements["run-button"].disabled,true);
  set("attempts",1);set("domains","example.com");form.listeners.change();
  console.log("PASS: safe default, two custom resolvers, workload, dry-run and error");

  scanMode="deferred";const pending=submit();await tick();
  assert.equal(elements["run-button"].disabled,true);assert.equal(elements["scan-settings"].disabled,true);
  assert.equal(elements["activity-panel"].hidden,false);await submit();assert.equal(scanCalls,1);
  pendingResolver();await pending;
  assert.equal(elements["report-panel"].hidden,false);assert.equal(elements["metric-planned"].textContent,"2");
  assert.equal(elements["download-report"].disabled,false);assert.equal(location.hash,"#results");
  assert.equal(elements["sample-rows"].children.length,2);
  assert.equal(elements["analytics-panel"].hidden,false);
  assert.equal(elements["analytic-address-yield"].textContent,"100.0%");
  assert.equal(elements["analytic-dispersion"].textContent,"0.00 ms");
  assert.equal(elements["download-csv"].disabled,false);
  await elements["download-csv"].click();
  assert.match(elements["results-message"].textContent,/CSV downloaded/);
  console.log("PASS: one explicit scan, disabled controls, complete report, analytics, sample rendering and CSV request");

  scanMode="partial";await submit();
  assert.match(elements["report-status"].textContent,/Partial/);assert.equal(elements["metric-incomplete"].textContent,"1");
  set("outcome-filter","budget_cancelled");elements["outcome-filter"].listeners.change();
  assert.equal(elements["sample-count"].textContent,"Showing 1 of 2 planned samples.");
  scanMode="invalid";await submit();assert.match(elements["activity-message"].textContent,/Unexpected scan report/);
  assert.equal(elements["metric-incomplete"].textContent,"1");
  scanMode="busy";await submit();assert.match(elements["activity-message"].textContent,/Another scan/);
  healthOffline=true;await elements["refresh-health"].click();
  assert.equal(elements["runtime-status"].textContent,"BACKEND OFFLINE");assert.equal(elements["run-button"].disabled,true);
  healthOffline=false;await elements["refresh-health"].click();assert.equal(elements["runtime-status"].textContent,"LOCAL / READY");
  console.log("PASS: partial/filter, malformed report, busy, offline/reconnect");
  console.log("UI LOGIC: PASS (DOM/fetch fixture, not Rust runtime or rendered browser)");
})().catch(err=>{console.error(err);process.exitCode=1;});

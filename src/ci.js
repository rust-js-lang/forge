// Read existing Rust.js checks without dispatching another run. This script is
// embedded in the CLI. The only remote inputs interpreted are JSON and Bun's
// aggregate JUnit attributes. Artifacts never supply executable code.
import {mkdtempSync, rmSync, readFileSync} from "node:fs";
import {tmpdir} from "node:os";
import {join} from "node:path";
const repo = "rust-js-lang/rust-js";
function gh(...args) {
  const r = Bun.spawnSync(["gh", "run", ...args, "--repo", repo], { timeout: 90000 });
  if (r.exitCode !== 0) throw new Error(r.stderr.toString() || "GitHub request failed");
  return r.stdout.toString();
}

function counts(dir) {
  const result = { passed: 0, failed: 0, skipped: 0 };
  let files=0;
  for (const file of new Bun.Glob("**/*.xml").scanSync({cwd: dir, onlyFiles: true, followSymlinks: false})) {
    const xml=readFileSync(join(dir,file),"utf8");
    const header=xml.match(/<testsuites\s[^>]*>/)?.[0];
    if(!header || !xml.trimEnd().endsWith("</testsuites>")) return;
    const value=key=>Number(header.match(new RegExp('\\s'+key+'="(\\d+)"'))?.[1]);
    const failed=value("failures"), skipped=value("skipped"), passed=value("tests")-failed-skipped;
    if(!Number.isSafeInteger(passed)||passed<0) return;
    result.passed+=passed;result.failed+=failed;result.skipped+=skipped;
    files++;
  }
  if(files) return result;
}

const id=process.argv[1] || JSON.parse(gh("list","-w","check.yml","--branch","main","--limit","1","--json","databaseId"))[0]?.databaseId;
if(!/^[1-9]\d*$/.test(String(id))) throw new Error("expected a Rust.js check run ID");
const run=JSON.parse(gh("view",String(id),"--json","attempt,workflowName,createdAt,updatedAt,status,conclusion,headSha,databaseId,url,jobs"));
if(run.workflowName!=="Check" || String(run.databaseId)!==String(id)) throw new Error("expected the Rust.js Check workflow");
const ended=run.status==="completed";
const began=Date.parse(run.createdAt);
const states={};
const spans=[];
const dir=mkdtempSync(join(tmpdir(),"forge-ci-"));
try{
  for(const job of run.jobs){
    const state=job.conclusion||job.status;
    states[state]=(states[state]||0)+1;
    if(job.status!=="completed" || ["skipped","cancelled"].includes(job.conclusion)) continue;
    const start=(Date.parse(job.startedAt)-began)/1000;
    const seconds=(Date.parse(job.completedAt)-Date.parse(job.startedAt))/1000;
    if(!(start>=0 && seconds>=0)) continue;
    const shard=/^test \(([1-9]\d*)\/[1-9]\d*\)$/.exec(job.name);
    const span={part:job.name,start,seconds,code:job.conclusion==="success"?0:1,bun:!!shard};
    // GitHub can retain reports from earlier attempts. Don't conflate them.
    if(shard && ended && run.attempt===1){
      const path=join(dir,shard[1]);
      try {
        gh("download",String(id),"--name","junit-"+shard[1],"--dir",path);
        span.counts=counts(path);
      }catch{console.error("No report for "+job.name)}
    }
    spans.push(span);
  }
}finally{rmSync(dir,{force:true,recursive:true})}
const status=!ended?run.status:run.conclusion==="success"?"passed":run.conclusion==="failure"?"failed":run.conclusion;
console.log(JSON.stringify({schema:1,command:"ci",id:String(began)+"000000-ci-"+id+"-"+run.attempt,
  started_ms:began,commit:run.headSha,status,host:"GitHub",url:run.url,states,
  seconds:((ended?Date.parse(run.updatedAt):Date.now())-began)/1000,profile:{spans}}));

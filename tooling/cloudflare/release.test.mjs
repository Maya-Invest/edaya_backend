import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";

const workflow = name => Bun.YAML.parse(readFileSync(`.github/workflows/${name}.yml`, "utf8"));
const deploy = workflow("deploy");

test("only a fresh, explicit release of the workflow SHA can publish", () => {
  expect(deploy.on.workflow_dispatch.inputs.publish.default).toBe(false);
  expect(deploy.jobs.source.with.source_ref).toBe("${{ github.sha }}");
  expect(deploy.jobs.deployment.if).toBe("github.event_name == 'workflow_dispatch' && inputs.publish && github.run_attempt == '1'");
  const upload = workflow("_deployment").jobs.deployment;
  expect(upload.if).toContain("github.repository == 'Maya-Invest/edaya_backend'");
  expect(upload.if).toContain("inputs.source_ref == github.sha");
  expect(upload.if).toContain("github.run_attempt == '1'");
  expect(upload.environment).toBe("${{ inputs.target }}");
  for (const name of ["branch_check", "pr_validation"]) {
    for (const job of Object.values(workflow(name).jobs)) {
      expect(job.secrets).toBeUndefined();
      expect(job.uses).not.toBe(deploy.jobs.deployment.uses);
    }
  }
});

test("the same dispatch phase reaches each check and the upload, defaulting to paused", () => {
  const phase = deploy.on.workflow_dispatch.inputs.phase;
  expect(phase.options).toEqual(["paused", "api", "active"]);
  expect(phase.default).toBe("paused");
  for (const [name, job] of Object.entries(deploy.jobs)) {
    if (name === "source") continue;
    const called = workflow(job.uses.split("/").pop().slice(0, -4));
    for (const stage of Object.values(called.jobs)) {
      expect(stage.env.EDAYA_RELEASE_PHASE).toBe("${{ github.event.inputs.phase || 'paused' }}");
    }
  }
});

test("maintenance retries cannot modify staging", () => {
  const job = workflow("_maintenance").jobs.maintenance;
  expect(job.if).toContain("inputs.dry_run ||");
  expect(job.if).toContain("github.run_attempt == '1'");
  expect(job.if).toContain("github.ref == 'refs/heads/staging'");
});

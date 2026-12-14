import { execFileSync } from "node:child_process";

// Last main commit packaged manually as 0.1.0. Replay history so concurrent
// builds and retries always compute the same version for the same commit.
const baseline = "5e603a7573ad0fe9e75d8a3cf6b04b169c94fa44";
const git = (...args) => execFileSync("git", args, { encoding: "utf8" }).trim();
git("merge-base", "--is-ancestor", baseline, "HEAD");
const messages = git("log", "--first-parent", "--reverse", "--format=%B%x00", baseline + "..HEAD");
let [major, minor, patch] = [0, 1, 0];
for (const message of messages.split("\0").slice(0, -1)) {
  const commit = message.trimStart();
  if (/^\w+(\([^)]+\))?!:/.test(commit) || /^BREAKING[ -]CHANGE:/m.test(commit)) {
    major++;
    minor = patch = 0;
  } else if (/^feat(\([^)]+\))?:/.test(commit)) {
    minor++;
    patch = 0;
  } else {
    patch++;
  }
}
console.log([major, minor, patch].join("."));

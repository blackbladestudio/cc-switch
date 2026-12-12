// Run from any directory with Node 22+. Updates are explicit and pinned to a commit.
import { createHash } from "node:crypto";
import { readFile, writeFile, rename } from "node:fs/promises";
import { isDeepStrictEqual } from "node:util";

const dir = new URL(
  "../src-tauri/src/resources/openai-codex/",
  import.meta.url,
);
const file = (name) => new URL(name, dir);
const sha = (data) => createHash("sha256").update(data).digest("hex");
const paths = {
  "models.json": "codex-rs/models-manager/models.json",
  LICENSE: "LICENSE",
  NOTICE: "NOTICE",
};
const rules = [
  "codex-rs/model-provider/src/amazon_bedrock/catalog.rs",
  "codex-rs/model-provider/src/capabilities.rs",
];
const revision = /^[a-f0-9]{40}$/;

function models(bytes) {
  const { models } = JSON.parse(bytes.toString("utf8"));
  if (!Array.isArray(models) || !models.length) throw Error("Empty catalog");
  const rows = new Map();
  for (const row of models) {
    const prompt =
      row.model_messages?.instructions_template ?? row.base_instructions;
    if (
      typeof row.slug !== "string" ||
      !row.slug.trim() ||
      rows.has(row.slug) ||
      typeof prompt !== "string" ||
      !Array.isArray(row.supported_reasoning_levels)
    ) {
      throw Error("Invalid or duplicate model: " + row.slug);
    }
    rows.set(row.slug, row);
  }
  return rows;
}

async function download(url) {
  const response = await fetch(url, {
    headers: { "User-Agent": "cc-switch-catalog" },
    signal: AbortSignal.timeout(30000),
    redirect: "error",
  });
  if (!response.ok) throw Error(response.status + " " + url);
  return Buffer.from(await response.arrayBuffer());
}

function compare(previous, next) {
  for (const [id, row] of next) {
    const old = previous.get(id);
    if (!old) {
      console.log("+", id);
      continue;
    }
    const fields = [
      ...new Set([...Object.keys(old), ...Object.keys(row)]),
    ].filter((key) => !isDeepStrictEqual(old[key], row[key]));
    if (fields.length) console.log("~", id, fields.join(", "));
  }
  for (const id of previous.keys()) if (!next.has(id)) console.log("-", id);
}

async function main() {
  const [action = "verify", ref, ...extra] = process.argv.slice(2);
  if (
    extra.length ||
    !["verify", "check", "update"].includes(action) ||
    (action === "verify" && ref) ||
    (action === "update" && !ref) ||
    (ref && !revision.test(ref))
  ) {
    throw Error(
      "Usage: node scripts/codex-catalog.mjs verify | check [SHA] | update <40-character SHA>",
    );
  }
  const current = JSON.parse(await readFile(file("source.json"), "utf8"));
  if (!revision.test(current.commit)) throw Error("Invalid source commit");
  const local = {};
  for (const [key, path] of Object.entries(paths)) {
    local[key] = await readFile(file(key));
    if (sha(local[key]) !== current.sha256[path])
      throw Error("Local SHA-256 mismatch: " + key);
  }
  const before = models(local["models.json"]);
  console.log("Verified", current.commit, before.size, "models");
  if (action === "verify") return;

  const commit =
    ref ??
    JSON.parse(
      (
        await download("https://api.github.com/repos/openai/codex/commits/main")
      ).toString("utf8"),
    ).sha;
  if (!revision.test(commit)) throw Error("Invalid remote commit");
  console.log("OpenAI Codex", commit);
  const sha256 = {};
  const files = {};
  const url = "https://raw.githubusercontent.com/openai/codex/" + commit + "/";
  for (const path of [...Object.values(paths), ...rules]) {
    const data = await download(url + path);
    sha256[path] = sha(data);
    if (sha256[path] !== current.sha256[path]) console.log("Changed", path);
    if (path === paths["models.json"]) compare(before, models(data));
    const name = Object.keys(paths).find((key) => paths[key] === path);
    if (name) files[name] = data;
  }
  if (isDeepStrictEqual(sha256, current.sha256)) {
    console.log("Catalog, notices and Bedrock rules are unchanged.");
    return;
  }
  if (action === "check") {
    process.exitCode = 2;
    return;
  }
  if (rules.some((path) => current.sha256[path] !== sha256[path])) {
    console.warn(
      "Review the changed Bedrock rules against openai_catalog.rs before release.",
    );
  }
  files["source.json"] = JSON.stringify({ commit, sha256 }, null, 2) + "\n";
  for (const [name, data] of Object.entries(files)) {
    const temp = file(name + "." + process.pid + ".tmp");
    await writeFile(temp, data, { flag: "wx" });
    await rename(temp, file(name));
  }
  console.log("Updated snapshot. Review the diff and run the catalog tests.");
}
main().catch((error) => {
  console.error(error.message, error.cause?.message ?? "");
  process.exitCode = 1;
});

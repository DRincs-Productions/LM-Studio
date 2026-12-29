import { readdir, readFile } from "node:fs/promises";

const skills = new URL("./", import.meta.url);
const categories = JSON.parse(await readFile(new URL("categories.json", skills), "utf8"));
if (!categories || typeof categories !== "object" || Array.isArray(categories)) {
  throw new Error("categories.json must map skill names to category names.");
}

const slug = /^[a-z0-9]+(?:-[a-z0-9]+)*$/;
const discovered = new Set();

for (const entry of await readdir(skills, { withFileTypes: true })) {
  if (!entry.isDirectory()) continue;
  const path = new URL(`${entry.name}/SKILL.md`, skills);
  const markdown = await readFile(path, "utf8").catch(error => {
    if (error.code === "ENOENT") return null;
    throw error;
  });
  if (markdown === null) continue;
  const frontmatter = markdown.replace(/\r\n/g, "\n").match(/^---\n([\s\S]*?)\n---(?:\n|$)/)?.[1];
  const name = frontmatter?.match(/^name:[ \t]*(.+)$/m)?.[1].trim();
  const description = frontmatter?.match(/^description:[ \t]*(.+)$/m)?.[1].trim();
  if (!name || !slug.test(name) || name.length > 64 || name !== entry.name || !description || description.length > 1024) {
    throw new Error(`Invalid name or description in skills/${entry.name}/SKILL.md.`);
  }
  if (!Object.hasOwn(categories, name) || typeof categories[name] !== "string" || !slug.test(categories[name])) {
    throw new Error(`Missing or invalid category for ${name}.`);
  }
  discovered.add(name);
}

if (!discovered.size) throw new Error("No skills/<name>/SKILL.md files found.");
for (const name of Object.keys(categories)) {
  if (!discovered.has(name)) throw new Error(`Category refers to an unknown skill: ${name}.`);
}
console.log(`Validated ${discovered.size} repository skills.`);

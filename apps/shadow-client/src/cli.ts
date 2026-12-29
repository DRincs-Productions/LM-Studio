#!/usr/bin/env node
import { clientStatus, enrollClient, login, logout } from "./auth.js";
import { randomUUID } from "node:crypto";
import { z } from "zod";
import { callRelay, type RelayMessage } from "./relay-client.js";
import { copyFile, mkdir, readFile } from "node:fs/promises";
import { constants } from "node:fs";
import { homedir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

async function loraRequest(message: RelayMessage) {
  const response = await callRelay(message);
  if (response.type === "error") {
    throw new Error(JSON.stringify(response.error));
  }
  return z.object({ type: z.literal("lora.result"), result: z.unknown() }).parse(response).result;
}

async function main(): Promise<void> {
  const command = process.argv[2] ?? "help";
  if (command === "lora-queue") {
    const [fileName, requestId, ...extra] = process.argv.slice(3);
    if (!fileName || !/^[^/\\]{1,115}\.json$/.test(fileName) || !z.string().uuid().safeParse(requestId).success || extra.length) {
      throw new Error("Usage: shadow-client lora-queue <server-inbox-file.json> <request-uuid>");
    }
    const imported = await loraRequest({
      version: 1, type: "lora.import", messageId: randomUUID(), fileName, requestId,
    });
    const parsed = z.object({ job: z.object({ jobId: z.string().uuid() }) }).parse(imported);
    const jobId = parsed.job.jobId;
    try {
      const attached = await loraRequest({
        version: 1, type: "lora.attach", messageId: randomUUID(), jobId,
      });
      console.log(JSON.stringify(attached, null, 2));
    } catch (error) {
      throw new Error(`Could not confirm attachment for job ${jobId}. Retry with the same request UUID. ${String(error)}`);
    }
    return;
  }
  if (command === "login") {
    const client = await login();
    console.log(`Signed in as ${client.email}. Client ${client.clientId} is authorized.`);
    return;
  }
  if (command === "register") {
    const client = await enrollClient();
    console.log(`Client ${client.clientId} is authorized as ${client.displayName}.`);
    return;
  }
  if (command === "status") {
    const client = await clientStatus();
    if (!client) {
      console.log("No client is signed in. Run `shadow-client login`.");
      return;
    }
    console.log(JSON.stringify({ signedIn: true, email: client.email, clientId: client.clientId, registered: client.registered }, null, 2));
    return;
  }
  if (command === "logout") {
    await logout();
    console.log("Client authorization revoked and local credentials removed.");
    return;
  }
  if (command === "install-skill") {
    const codexHome = process.env.CODEX_HOME || join(homedir(), ".codex");
    const files = [
      ["shadow-requests", "SKILL.md"],
      ["shadow-narration-requests", "SKILL.md"],
      ["shadow-image-requests", "SKILL.md"],
      ["shadow-character-lora", "SKILL.md"],
    ];
    const selectedSkill = process.argv[3];
    if (selectedSkill && !files.some(([skill]) => skill === selectedSkill)) {
      throw new Error(`Unknown bundled skill: ${selectedSkill}`);
    }
    for (const [skill, ...file] of files) {
      if (selectedSkill && selectedSkill !== skill) continue;
      const destination = join(codexHome, "skills", skill, ...file);
      const source = join(dirname(fileURLToPath(import.meta.url)), "..", "skills", skill, ...file);
      await mkdir(dirname(destination), { recursive: true });
      try {
        const installed = await readFile(destination, "utf8");
        const bundled = await readFile(source, "utf8");
        if (installed !== bundled) {
          console.warn(`An existing bundled skill differs and was preserved: ${destination}`);
          continue;
        }
        console.log(`${skill} is already installed at ${destination}`);
      } catch (error) {
        if ((error as NodeJS.ErrnoException).code !== "ENOENT") throw error;
        await copyFile(source, destination, constants.COPYFILE_EXCL);
        console.log(`Installed ${skill} at ${destination}`);
      }
    }
    return;
  }
  console.log("Shadow Controller client commands:\n  shadow-client install-skill [skill-name]\n  shadow-client login\n  shadow-client register\n  shadow-client status\n  shadow-client logout\n  shadow-client lora-queue <server-inbox-file.json> <request-uuid>");
}

main().catch((error: unknown) => {
  console.error(error instanceof Error ? error.message : "Shadow client command failed.");
  process.exitCode = 1;
});

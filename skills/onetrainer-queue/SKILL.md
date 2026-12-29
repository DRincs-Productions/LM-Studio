---
name: onetrainer-queue
description: Queue OneTrainer LoRA exports from PowerShell on the paired Windows Shadow Controller server.
---

# Queue OneTrainer training from PowerShell

1. Prepare an OneTrainer **Export Training** JSON with embedded concepts and absolute paths to the base model and dataset on the paired server.
2. On that server, copy the JSON to the Coordinator's lora-inbox directory beside coordinator.sqlite3. Use a unique filename. The default Coordinator directory is under APPDATA in com.drincs.shadowcontroller.
3. Use an updated Shadow Client enrolled against the paired server. Run the command with the export filename and a new request UUID. Keep the UUID with the run record.

```powershell
$requestId = [guid]::NewGuid().ToString()
shadow-client lora-queue hina.json $requestId
```

The client imports the export and attaches it to the background queue. Keep the returned job ID and check it with lora_status. Foreground jobs have priority. Shadow Controller resumes managed training from its last verified checkpoint when the queue clears and resources are available.

If the command fails or disconnects after submission, reuse the exact filename and UUID so the import returns the same job. An existing standalone OneTrainer run requires separate checkpoint recovery. Importing its JSON creates a new managed job.

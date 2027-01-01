# Architettura locale e cloud per la creazione di visual novel

The project helps the user develop the first draft of a visual novel through Regia. Approved creative decisions are recorded in the canonical Project File. Editing existing visual novels remains a future goal.

Il sistema non è stato progettato per lavorare soltanto in locale. I modelli online possono offrire capacità di ragionamento e coordinamento nettamente superiori; possono dirigere i passaggi tra i worker e stabilire quale processo locale utilizzi la VRAM in un dato momento. Quando un modello locale non raggiunge la qualità o le capacità richieste, il coordinamento può ricorrere al cloud. I modelli locali restano utili per ridurre il consumo dei crediti Codex, la dipendenza dai servizi online e i limiti sui contenuti imposti da singoli modelli cloud, secondo le regole applicabili.

## Local development with Bun

Install Bun 1.4.5 or newer and run `bun install --frozen-lockfile` from the package directory. Each JavaScript package has its own `bun.lock`. Commit both lockfiles when changing dependencies so the Bun and npm installation paths stay reproducible.

For the Shadow Client, Shadow Controller frontend, and authentication portal, run `bun run --bun build` from the package directory. Run relay unit tests with `bun run --bun test` from `apps/shadow-relay`. Cloudflare Wrangler type generation and deployment use Node.js in GitHub Actions.

For Project Worker unit tests, run `bun test --timeout 30000 ./orchestration/tests.mjs` from `project-worker/mcp`. Bun uses its own test runner for the existing `node:test` suite. Start harness scripts with `bun run --bun test:component --role regia` or `bun run --bun test:complete --root=<run-root>` from the same directory. Regia scaffolds with Bun, and the complete and resume harnesses build the game with Bun.

Codex can launch Project Worker, Image Worker, Asset Worker, Audio Worker, and the built Shadow Client directly with Bun over stdio. Bionic can launch Project Worker the same way. Set the MCP command to the local `bun.exe` path and pass the existing entry point as the first argument.

## Hardware e ambiente

Il progetto usa hardware di seconda mano e comprende Shadow PC nell’ambiente di lavoro. L’architettura assegna il progetto di gioco e i suoi file al **PC locale** e i modelli locali con i relativi worker al **PC cloud**. I test eseguiti finora sono stati effettuati su un solo host Windows con GPU NVIDIA RTX A4500: l’esecuzione distribuita e il passaggio automatico dei job tra le due macchine non sono ancora stati verificati.

## Architettura generale

The user develops the project with Regia. After the user approves a production request, Regia sends the approved brief directly to the Coordinator through MCP. The Coordinator prepares the request, dispatches production, and returns the result to Regia.

```mermaid
flowchart TD
    U[Utente] <--> R[Regia]
    R <-->|Approved brief and result via MCP| C[Coordinatore]
    C <-->|Production request and result| PROD
    C -->|Completed artifacts| O[OneDrive]
    C -.->|Only while foreground jobs and OneTrainer are idle| A[Topic archive queue]
    A -->|Existing Python CLI| TG[Telegram topics]
    A <-->|Unavailable files and retry requests| Q[Work Queue]
    A -->|Pair evidence and review skill| AI[Read-only duplicate review]
    AI -->|Recommendations and reasons| A
    A -->|Verified individual removals| TG
    RD[Reddit Modmail] <-->|Unread join requests and moderation actions| DV[Devvit app]
    DV <-->|Authenticated review batches and decisions| RJ[Server join review task]
    RJ <-->|Request text and decisions| OCREV[OpenCode]
    subgraph PROD[Production]
        W[Writer]
        D[Designer]
        S[Sound Designer]
    end
    R -->|Separately approved implementation| P[Programmer]
```

The Coordinator gives the topic archive queue the lowest priority. It runs only when there are no foreground jobs or active/queued OneTrainer jobs, refreshes topic folders through the Python CLI, and supplies candidate pairs to a read-only reviewer. The Work Queue shows unavailable Telegram attachments and accepts retry requests. The controller records proposals and evidence, verifies identities, applies individual removals through the toolkit and checks the final sync. Shadow Controller routes all GPT calls directly through the OpenAI provider. Dedicated Venice routes use non-GPT models only.

Automatic OpenCode runs started by Shadow Controller, Image Worker, and Project Worker create archived sessions. Their history remains available in OpenCode even when a run is cancelled or interrupted, without adding chats to the active list.

### Reddit join request review

The optional [join review task](apps/shadow-controller/reddit-join-review) runs on the server independently of the production queue. It polls one configured Devvit installation, submits at most five unread join requests at a time to OpenCode, and validates all decisions before sending them back. Devvit marks each request read as it provides the applicant text. It archives rejected requests and approves then archives accepted ones. An ignored request stays in its current folder, marked read for the Devvit app account. The server keeps only the active batch's identifiers, versions and pending actions for recovery. An unsuccessful review returns that batch to unread.

- Use the official `devvit login` CLI and test with a disposable private subreddit. Uploading the app and using its [External Endpoints](https://developers.reddit.com/docs/capabilities/server/external-endpoints) require access from Reddit. Confirm that the approved app use covers sending private request text to the configured model provider. A managed token runs as the app account, so moderators' personal read status can differ.
- From `apps/shadow-controller/reddit-join-review`, run `bun install --frozen-lockfile` and `bun run --bun build`. Set the Devvit app's `targetSubreddit` global setting to the test subreddit's `t5_…` ID and issue a managed token. The app exposes only `/external/join-review` and rejects calls for other installations.
- From the repository root install the [review skill](skills/reddit-join-review/SKILL.md) with `bunx skills add ./skills/reddit-join-review --skill reddit-join-review -a opencode -g -y`. The installer copies a local skill; reinstall it after rule changes.
- On the server, set `SHADOW_REDDIT_ENDPOINT` to the installation's HTTPS `/external/join-review` URL, `SHADOW_REDDIT_TOKEN` to the managed token, and `SHADOW_REDDIT_SKILL_FILE` to the installed `SKILL.md` (normally `~/.agents/skills/reddit-join-review/SKILL.md`). Keep the token in the task account's private environment. Set `SHADOW_REDDIT_ENABLED=1` only when ready to apply live actions. Schedule `bun run review` from the worker directory, for example every five minutes. Leave the flag unset to disable the task. `SHADOW_REDDIT_DATA_DIR` optionally overrides the recovery directory.
- The task sends applicant-authored text with opaque review IDs, without account profiles or moderator messages. OpenCode uses an archived session, which can retain that text. Local tests use `bun test ./worker.test.mjs` and do not call Reddit.

### Regia

Regia is the creative role the user talks to in ChatGPT Desktop on the client, with Codex providing MCP access. Client-side OpenCode is a future option for the same role. Regia helps define the concept, characters, setting, tone, and visual and sound direction. It consults the canonical Project File and available sources before proposing changes, and asks the user to resolve gaps in canon or scope.

After approval, Regia submits the brief directly through the Shadow Controller MCP client. The authenticated relay carries the request to the paired server. Regia uses the job ID to follow production and retrieves the verified result through MCP. The Project File and production artifacts are written in English. Regia speaks the user's language in chat.

Run `shadow-client install-skill` on the client to install the narration and image request skills for Codex.

| Area | MCP tool | Purpose | Skills |
|---|---|---|---|
| Access | `shadow_login` | Sign in through the browser. | [shadow-requests](apps/shadow-client/skills/shadow-requests/SKILL.md) |
| Access | `shadow_client_status` | Check local sign-in and enrollment. | [shadow-requests](apps/shadow-client/skills/shadow-requests/SKILL.md) |
| Access | `shadow_register_client` | Enroll this client. | [shadow-requests](apps/shadow-client/skills/shadow-requests/SKILL.md) |
| Access | `shadow_logout` | Clear the local sign-in. | [shadow-requests](apps/shadow-client/skills/shadow-requests/SKILL.md) |
| Access | `shadow_auth_token_status` | Inspect authentication token status. | [shadow-requests](apps/shadow-client/skills/shadow-requests/SKILL.md) |
| Access | `shadow_relay_status` | Check reachability of the paired server. | [shadow-requests](apps/shadow-client/skills/shadow-requests/SKILL.md) |
| Requests | `shadow_submit_job` | Submit a supported job through the generic entry point. | [shadow-requests](apps/shadow-client/skills/shadow-requests/SKILL.md) |
| Requests | `shadow_submit_narration` | Queue narration from a brief. | [shadow-narration-requests](apps/shadow-client/skills/shadow-narration-requests/SKILL.md) |
| Requests | `shadow_submit_narration_file` | Queue narration from a local brief file. | [shadow-narration-requests](apps/shadow-client/skills/shadow-narration-requests/SKILL.md) |
| Requests | `shadow_submit_uncensored_narration` | Queue uncensored narration from a brief or file for direct Venice review. | [shadow-narration-requests](apps/shadow-client/skills/shadow-narration-requests/SKILL.md) |
| Requests | `shadow_submit_normal_image` | Queue a standard non-anime image with Krea2 Turbo. | [shadow-image-requests](apps/shadow-client/skills/shadow-image-requests/SKILL.md) |
| Requests | `shadow_submit_hot_image` | Queue an adult non-anime image with RedCraft. | [shadow-image-requests](apps/shadow-client/skills/shadow-image-requests/SKILL.md) |
| Requests | `shadow_submit_anime_image` | Queue an anime image with Krea2 Anime, including adult anime. | [shadow-image-requests](apps/shadow-client/skills/shadow-image-requests/SKILL.md) |
| Jobs | `shadow_job_status` | Look up a job and its available result metadata. | [shadow-requests](apps/shadow-client/skills/shadow-requests/SKILL.md) |
| Jobs | `shadow_wait_job` | Wait for an existing job to reach a terminal state. | [shadow-requests](apps/shadow-client/skills/shadow-requests/SKILL.md) |
| Jobs | `shadow_list_jobs` | List jobs visible to this client. | [shadow-requests](apps/shadow-client/skills/shadow-requests/SKILL.md) |
| Jobs | `shadow_cancel_job` | Request cancellation. | [shadow-requests](apps/shadow-client/skills/shadow-requests/SKILL.md) |
| Jobs | `shadow_retry_job` | Request a retry of an eligible job. | [shadow-requests](apps/shadow-client/skills/shadow-requests/SKILL.md) |
| Results | `get_narration_result` | Download and verify the published scene. | [shadow-narration-requests](apps/shadow-client/skills/shadow-narration-requests/SKILL.md) |
| Results | `get_image_result` | Download and verify the published PNG. | [shadow-image-requests](apps/shadow-client/skills/shadow-image-requests/SKILL.md) |
| Results | `shadow_list_assets` | List available asset references. | [shadow-requests](apps/shadow-client/skills/shadow-requests/SKILL.md) |
| Results | `shadow_get_asset` | Retrieve a published asset. | [shadow-requests](apps/shadow-client/skills/shadow-requests/SKILL.md) |

For any image tool, request a transparent background in the brief. Shadow Controller removes the background and returns a transparent PNG.

Project Worker also provides read-only access to Ink and Markdown under `docs/` in the user-selected game folder. Regia requests separate approval before handing implementation to the Programmer.

### Coordinatore

Shadow Controller and OpenCode make up the Coordinator on the server. Shadow Controller owns the queue, validation, dispatch, and delivery. OpenCode prepares the production prompt with the model selected by Shadow Controller. Shadow Controller launches its JavaScript media workers with Bun.

Shadow Controller also schedules background LoRA training. It isolates character references and sends the cutouts for captioning and camera classification before handing the approved dataset to OneTrainer, which runs training without a window. Foreground requests take priority, and training resumes from a verified checkpoint when the foreground queue clears.

The target workflow is:

1. Shadow Controller receives the request through MCP and queues it in SQLite.
2. Shadow Controller asks OpenCode to improve the brief using Codex. If Shadow Controller identifies a policy refusal, it assigns preparation to Venice through OpenCode. Technical errors follow the normal job error path.
3. Shadow Controller checks the prepared prompt and its settings against the brief and the production requirements. It can request one correction. A prompt that still fails validation stops the job before production.
4. Shadow Controller sends the validated request to production and collects the final artifacts after the required stages.
5. Shadow Controller publishes the completed result, effective prompt, and generation settings to OneDrive. Regia receives the job result and retrieves the verified files through MCP.

```mermaid
flowchart LR
    R[Regia] -->|Approved brief via MCP| SC
    subgraph COORD[Coordinatore]
        SC[Shadow Controller]
        DB[(SQLite queue)]
        OC[OpenCode]
        SC -->|Queue request| DB
        DB -->|Next job| SC
        SC -->|Prepare prompt or correct once| OC
        OC -->|Prepared prompt| SC
    end
    SC -->|Validated request| PROD[Production]
    PROD -->|Final artifacts| SC
    SC -->|Artifacts, prompt and settings| O[OneDrive]
    SC -->|Verified result reference via MCP| R
    SC -->|Schedule and pause training| OT[OneTrainer]
    OT -->|Checkpoints and completed LoRA| SC
```

### Scrittore

The Writer turns the approved brief and available canon into an English scene with dialogue and any authorized Narrative Cue Format (NCF) cues. Shadow Controller checks the draft, coordinates the final edit, and delivers the scene to Regia.

```mermaid
flowchart TD
    C[Shadow Controller] -->|Brief and available canon| W[Writer]
    W -->|Draft| V[Draft checks]
    V -->|Issues, up to five revisions| W
    V -->|Standard request| E[GPT-6 Luna through OpenCode]
    V -->|Unfiltered request| F[Venice through OpenCode]
    E -->|Policy refusal or technical error| F[Venice through OpenCode]
    E -->|Edited scene| C
    F -->|Edited scene| C
    C -->|Verified scene| O[OneDrive]
    O -->|Verified download through MCP| R[Regia]
```

1. Shadow Controller sends the brief and available canon to the Writer.
2. Hemmingway drafts the scene. Deterministic checks flag issues and can send the draft back for up to five revisions.
3. Standard requests go to GPT-6 Luna through OpenCode, with one Venice fallback for a policy refusal or technical failure. Regia uses `shadow_submit_uncensored_narration` when the user requests uncensored narration. Venice Uncensored performs the final edit through OpenCode using the configured account. A GPT edit that only fails scene validation ends the review. If an edit fails, Shadow Controller records the error and retains the latest draft if it passes validation.
4. Shadow Controller validates the selected scene, publishes it to OneDrive, and returns the reference and SHA-256 for verified retrieval through MCP.

| Role | Model | Skills |
|---|---|---|
| Writer, Shadow and Bionic | Hemmingway 1 Abliterated Extreme | [narration](skills/narration/SKILL.md), [expressive-sounds](skills/expressive-sounds/SKILL.md) for Shadow |
| Unfiltered and fallback final editor | Venice Uncensored through OpenCode | [narration](skills/narration/SKILL.md), [expressive-sounds](skills/expressive-sounds/SKILL.md), plus the installed scene-craft, revision-continuity and line-editing skills |
| Primary final editor | GPT-6 Luna through OpenCode | [narration](skills/narration/SKILL.md), [expressive-sounds](skills/expressive-sounds/SKILL.md), plus the installed scene-craft, revision-continuity and line-editing skills |

Hemmingway was selected after comparing narrative models for prose quality and adherence to the brief. The comparison includes the candidates, test results, and limitations. [Narrative model comparison](docs/CONFRONTO-MODELLI-NARRAZIONE.md)

### Disegnatore

```mermaid
flowchart TD
    C[Coordinatore]
    subgraph DISEGNATORE[Disegnatore]
        I[Image Worker]
        M[Seleziona stile e contenuto]
        KREA[Krea2 Turbo]
        ANIME[Krea2 Anime]
        REDCRAFT[RedCraft]
        G[Genera un'immagine]
        R[OpenCode · GPT-6 Luna]
        O[Pubblica con rclone]
        I --> M
        M -->|standard non anime| KREA
        M -->|stile anime, normale o adulto| ANIME
        M -->|adulti non anime| REDCRAFT
        KREA --> G
        ANIME --> G
        REDCRAFT --> G
        G -->|richiesta di revisione| R
        R -->|non approvata · corregge il prompt e riprova| I
        R -->|almeno 80 punti e nessun errore grave| O
    end
    C --> I
    O --> C
```

Il Disegnatore prepara le immagini coerenti con personaggi, ambienti e momenti narrativi. Il generatore è **`sd-cli.exe`**. La selezione combina stile e contenuto: **Krea2 Turbo** è il profilo standard non anime; **RedCraft v3.0** è il profilo adulto non anime; se il Project File indica lo stile anime, **Krea2 Anime v3.0** prevale sul tipo di contenuto e viene usato sia per immagini normali sia per immagini adulte. Riferimenti: [Krea2 Anime v3.0](https://civitai.red/models/2908999/krea2-anime?modelVersionId=3435333) e [RedCraft v3.0](https://civitai.red/models/958009/redcraft-or-or-hybrid-h3-and-krea2t-and-qw21-fixed-w6a8?modelVersionId=3139241).

Il LoKR SNOFS è stato rimosso e non rientra più nei profili né nei test pianificati. Le prove precedenti nel percorso `sd-cli` non applicavano i pesi (0/768 tensori) e il sampling falliva; questo esito storico non costituisce una valutazione della qualità visiva del modello.

OpenCode con GPT-6 Luna definisce il prompt visivo e valuta le immagini generate dal Worker. Un’immagine viene accettata se la valutazione visiva raggiunge la soglia prevista e non rileva errori visivi gravi; altrimenti il processo può correggere il prompt e riprovare entro il limite configurato. Il controller visivo separato non è attualmente installato: il Coordinatore prepara direttamente la richiesta visiva.

`generate_image` consente di specificare `steps`, `cfg_scale`, `style` e LoRA registrate facoltative; il server impedisce sovrascritture in staging e considera fallita una generazione se la CLI dichiara che non ha applicato alcun tensore richiesto. Gli adapter restano esclusi dai default e sono bloccati per la produzione finché il relativo stato nel catalogo non è `ready`. I default sono Krea2 Turbo 8 passi/CFG 1, RedCraft 12/CFG 1 e Krea2 Anime 12/CFG 1. Width, height, seed, percorso modello, encoder, VAE, adapter e parametri effettivi vengono registrati nel risultato. La nuova prova della LoRA `flaccid_erect_krea2_loraholic` ha applicato `512 / 512` tensori su RedCraft con i pesi +3 e -3. Il candidato +3 ha ottenuto 78/100 senza errore grave, sotto la soglia di accettazione; la valutazione del candidato -3 è stata rifiutata. La compatibilità tecnica è quindi confermata, ma la convalida visiva non è completa e l’adapter resta escluso dalla produzione. Dettagli nel [catalogo LoRA](docs/IMAGE-LORAS.md) e nel [manifest](production-tests/components/designer_lora_20261025093323_ee11c97f74/manifest.json). Il confronto modelli è in [Rapporto confronto modelli immagini](production-tests/DESIGNER-MODEL-COMPARISON-2026-10-24.md). Tutti i candidati di test restano in staging e non vengono pubblicati.

Nel confronto componenti senza LoRA del 25 ottobre 2026 (`node project-worker/mcp/orchestration/image-three-krea2-component-test.mjs`), Krea2 Turbo e RedCraft hanno ottenuto entrambi 86/100 senza errori gravi; Krea2 Anime v2.0 ha ottenuto 48/100 con un errore grave per inquadratura troppo stretta e ambiente non privato. Tutti e tre hanno generato PNG 1024×1024 e sono stati revisionati; nessun candidato è stato finalizzato o pubblicato. Il run, i seed, gli hash, i percorsi dei modelli/encoder/VAE e le chiamate MCP sono registrati in `production-tests/components/designer_krea2_20261025090850_2110272945/manifest.json`. Nel test è stato corretto il flag di caricamento `sd-cli` per i checkpoint Krea2 autonomi (`--diffusion-model`) rispetto al checkpoint RedCraft (`-m`).

| Image stage | Model or tool | Skill used |
|---|---|---|
| Standard prompt preparation | GPT-6 Luna by default through OpenCode | [image-preparation](skills/image-preparation/SKILL.md) |
| Adult and anime prompt preparation | Venice Uncensored by default through OpenCode | [image-preparation](skills/image-preparation/SKILL.md) |
| Image generation | Krea2 Turbo for standard, RedCraft v3.0 for adult non-anime, Krea2 Anime v3.0 for anime | [image-preparation](skills/image-preparation/SKILL.md) supplies the model-specific prompt and settings |
| Visual review and cutout inspection | GPT-6 Luna for standard, Venice Uncensored by default for adult and anime | [image-cutout-review](skills/image-cutout-review/SKILL.md) for transparency |
| Background removal and local repair | Rembg, then PhotoCraft for confirmed residue | [image-cutout-review](skills/image-cutout-review/SKILL.md) supplies the repair regions through the review verdict |

### Progettista sonoro

```mermaid
flowchart TD
    C[Coordinatore]
    FIND[Cerca asset audio del progetto]
    REUSE[Riusa asset approvato]
    subgraph SONORO[Progettista sonoro]
        AW[Audio Worker]
        M[Seleziona modello]
        MM[Stable Audio 3 Medium]
        MS[Stable Audio 3 Small SFX]
        G[Genera un audio]
        T[Controllo tecnico]
        P[Preview ripetuta]
        ASK[Richiesta di revisione]
        O[Pubblica con rclone]
        AW --> M
        M -->|musica| MM
        M -->|effetto sonoro| MS
        MM --> G
        MS --> G
        G --> T
        T -->|loop| P
        subgraph REVIEW[Revisione audio]
            LM[Qwen2.5 Omni 7B · ascolto]
            R[OpenCode · GPT-6 Luna · valutazione]
            LM -->|evidenze percettive| R
        end
        T --> ASK
        P --> ASK
        ASK --> LM
        R -->|meno di 80 o errore grave · corregge il prompt e riprova| G
        R -->|almeno 80 e nessun errore grave| O
    end
    C --> FIND
    FIND -->|asset approvato idoneo| REUSE
    REUSE --> C
    FIND -->|serve un nuovo cue| AW
    O --> C
```

Il Progettista sonoro prepara musica ed effetti coerenti con ciò che accade nella storia. La generazione usa **audio.cpp v0.9.0 Vulkan** con **Stable Audio 3 Medium Q8** per la musica e **Stable Audio 3 Small SFX Q8** per gli effetti.

Regia specifica nel Project File ogni cue: categoria (musica o effetto), comportamento loop, descrizione, trigger e condizione di stop. Prima di generare, il Coordinatore cerca asset audio già presenti nel progetto e li riusa quando sono adatti; altrimenti seleziona il generatore coerente con la categoria.

La revisione percettiva usa **Qwen2.5 Omni 7B Q4_K_M** con il projector audio incluso nel download LM Studio. Un profilo Bionic specifico del modello contiene il system prompt, che chiede osservazioni verificabili in JSON e non formula un’approvazione. Il runtime di prova è **llama.cpp v0.6.0-dev, build 11560, Vulkan**, nella cartella `C:\Users\Shadow\.lmstudio\audio\llama.cpp\b11560-vulkan`.

Il test da terminale con un breve chime sintetico ha riconosciuto categoria ed elementi descritti, restituito JSON valido, nessun difetto e il flag `loop=false`. È un test di funzionamento dell’ingresso audio e del prompt, non una valutazione della qualità di suoni musicali reali. llama.cpp segnala che l’ingresso audio è sperimentale.

L’Audio Worker avvia Qwen2.5 Omni localmente e restituisce un rapporto percettivo in JSON; OpenCode con GPT-6 Luna confronta quel rapporto e i controlli tecnici con il cue, assegna il punteggio e decide se approvare o correggere il prompt. Un cue viene finalizzato soltanto con almeno 80 punti, nessun errore grave e un rapporto d’ascolto interpretabile. Il limite è di tre generazioni per cue. Per i loop viene ascoltata anche un’anteprima ripetuta senza crossfade artificiale; una singola passata non certifica la continuità del loop.

Prima di generare, il Coordinatore cerca gli audio già finalizzati nello spazio del progetto e ne confronta manifest, categoria e comportamento loop con il cue. Se trova un asset adatto, lo riusa e ne verifica hash e manifest. I nuovi WAV approvati vengono finalizzati in `C:\AI\assets\<PROJECT_ID>\Audio\Music` o `C:\AI\assets\<PROJECT_ID>\Audio\SoundEffects`, poi pubblicati in percorsi distinti tramite rclone. Il manifest conserva hash, rapporto percettivo, decisione del Coordinatore e stato di pubblicazione.

Il confronto dei modelli è documentato in [Confronto dei modelli audio](docs/CONFRONTO-MODELLI-AUDIO.md) e [Confronto dei tre modelli Writer](docs/CONFRONTO-MODELLI-NARRAZIONE.md). La prova completa degli strumenti Audio Worker, dell’ascolto Qwen e della decisione del Coordinatore è riportata in [Test del flusso Audio Worker](RAPPORTO-TEST-AUDIO-WORKER.md). Il runner del Coordinatore è predisposto per la fase audio; l’handoff Bionic non è stato ripetuto mentre il Project File canonico aveva un handback narrativo pendente.

### Programmatore

```mermaid
flowchart LR
    U[Utente]
    R[Regia]
    F[Files del progetto]
    subgraph PROGRAMMATORE[Programmatore]
        C[Claude o OpenCode · GPT-6 Luna]
    end
    U <-->|dialogo| R
    R -->|scelta provider e conferma separata| C
    C <-->|legge e modifica| F
    C -->|risultati e stato aggiornato| R
```

Il Programmatore è il ruolo che **modifica concretamente il progetto software**: interviene sui file sorgente, integra scene e asset, implementa i comportamenti interattivi e verifica il risultato nel progetto. OpenCode con GPT-6 Luna riceve il Project File, la documentazione pertinente, i contenuti approvati, gli asset riutilizzabili e le istruzioni tecniche, quindi applica le modifiche approvate nel progetto.

Al termine del ciclo creativo e produttivo, Regia chiede all’utente se implementerà Claude o il percorso OpenAI gestito da OpenCode. Dopo aver registrato la scelta, chiede una conferma esplicita separata prima di avviare l’implementazione tramite il Project Worker MCP. Il percorso OpenAI usa `openai/gpt-6-luna`; se OpenCode non è disponibile o autenticato, il passaggio si ferma e Regia informa l’utente senza cambiare provider automaticamente. Il Programmatore opera direttamente sui file del progetto e resta separato dalla conversazione creativa in LM Studio/Bionic.

## PC locale, PC cloud e condivisione dei file

Il **PC locale** conserva il progetto di gioco: sorgenti, documentazione, Project File, stato e asset integrati. Il **PC cloud** ospita i modelli locali e i worker che li eseguono, così la generazione usa le risorse di quella macchina. Il Coordinatore online assegna il lavoro e governa l’uso della VRAM del PC cloud.

Questa è la suddivisione architetturale desiderata. Le verifiche disponibili sono state svolte su un solo host Windows con RTX A4500; non provano ancora un’esecuzione distribuita né un servizio che invii job al PC cloud. La condivisione file già presente usa rclone e non costituisce, da sola, una coda o un sistema di dispatch.

```mermaid
flowchart LR
    subgraph LOCAL[PC locale · progetto di gioco]
        GAME[Sorgenti e documentazione]
        PF[Project File e stato]
        AS[Asset integrati]
    end
    subgraph CLOUD[PC cloud · modelli locali]
        B[Bionic e Regia]
        C[OpenCode · GPT-6 Luna Coordinator]
        M[Modelli e Worker]
        B --> C
        C --> M
    end
    RCLONE[(Remote rclone · imagecloud:)]
    M -->|pubblica file finali| RCLONE
    RCLONE -->|recupera asset| AS
    GAME -. accesso al progetto da collegare .- M
    PF -. handoff del progetto da collegare .- C
```

### Cosa gira su ciascuna macchina

| Sistema | Stato e responsabilità attuali |
|---|---|
| **PC locale** | Destinazione canonica del progetto di gioco: sorgenti, documentazione, Project File, stato e asset integrati. Il flusso deve poter continuare anche quando il PC cloud è spento, fermando o accodando in modo esplicito la produzione che dipende dai modelli. |
| **PC cloud** | Destinazione dei modelli locali e dei worker di generazione, con GPU e VRAM per scrittura, immagini e audio. Il dispatch remoto, il controllo di disponibilità e l’installazione completa dei worker non sono ancora stati verificati tra due macchine. |
| **Host di test verificato** | I test documentati sono stati eseguiti su un solo host Windows con NVIDIA RTX A4500. Questo dato descrive l’ambiente di prova e non cambia la destinazione architetturale del progetto e dei modelli. |

La GPU, i modelli e i percorsi del PC cloud devono essere verificati sulla macchina effettivamente configurata. rclone trasferisce i file previsti, ma non installa modelli e non avvia da solo la generazione.

### Dove risiedono modelli, progetti e asset

| Dati o programmi | Destinazione architetturale | Note |
|---|---|---|
| Modelli linguistici LM Studio | `C:\Users\Shadow\.lmstudio\models` | Regia e Writer Hemmingway 1 Abliterated Extreme sono modelli locali; Narrative Reviewer Google Gemini tramite OpenCode. |
| Checkpoint immagini | `C:\AI\image-worker\models` | `krea2_turbo_fp8_scaled.safetensors` (standard), `redcraftREDMIXHybridA2A_30Krea2.safetensors` (adulto non anime) e `krea2Anime_v30_fp8_e4m3.safetensors` (anime, qualunque rating). Il LoKR SNOFS è stato rimosso e non è più installato né previsto nel flusso immagini. |
| Encoder e VAE immagini | `C:\Users\Shadow\AppData\Local\Comfy-Desktop\ComfyUI-Shared\models` | `text_encoders\qwen3vl_4b_fp8_scaled.safetensors` e `vae\qwen_image_vae.safetensors`, usati da `sd-cli`; questo percorso contiene solo i componenti condivisi e non implica l’uso di ComfyUI come runtime. Se la cartella condivisa viene rimossa, questi due file dovranno essere ricollocati e aggiornati nella configurazione del Worker. |
| Eseguibile Image Worker | `C:\Users\Shadow\.lmstudio\image-worker\bin\sd-cli.exe` | Il server MCP risiede in `C:\Users\Shadow\.lmstudio\image-worker\mcp`. |
| Modelli audio | `C:\AI\audio-worker\models\audio.cpp` | Stable Audio 3 Medium Q8 e Stable Audio 3 Small SFX Q8. |
| Runtime audio.cpp | `C:\Users\Shadow\.lmstudio\audio\audio.cpp\v0.9.0-vulkan` | Il server MCP è in `C:\Users\Shadow\.lmstudio\audio\mcp`. |
| Modello per l’ascolto audio | `C:\Users\Shadow\.lmstudio\models\ggml-org\Qwen2.5-Omni-7B-GGUF` | Qwen2.5 Omni 7B Q4_K_M più projector F16; profilo Bionic nella cartella interna `user-concrete-model-default-config`. |
| Runtime per il test audio multimodale | `C:\Users\Shadow\.lmstudio\audio\llama.cpp\b11560-vulkan` | Build 11560; il CLI multimodale è usato per il test da terminale. |
| Project File e stato operativo | Workspace del progetto Bionic corrente: `C:\Users\Shadow\.lmstudio\apps\bionic\projects\<BIONIC_PROJECT_ID>\workspace` | Project Worker scrive e legge qui; lo stato di handoff è in `.orchestration`. |
| Asset finali locali | `C:\AI\assets\<PROJECT_ID>` | Organizzati per progetto; audio separato in `Audio\SoundEffects` e `Audio\Music`. |

I percorsi sopra sono quelli rilevati durante i test sull’host Windows verificato. Nell’architettura a due macchine i modelli appartengono al PC cloud; il trasferimento dei soli asset via rclone non replica il catalogo dei modelli.

Project File e stato di orchestrazione sono collocati nella workspace del progetto Bionic attivo. Il Project Worker riceve questa radice tramite `BIONIC_PROJECTS_DIR`; quando si passa a un diverso progetto Bionic, la radice va associata al relativo workspace prima di usare i tool. Dopo ogni scrittura Regia rilegge il documento e ne verifica hash e revisione prima di chiedere approvazione o fare handoff.

### Trasferimento file con rclone

Il trasferimento dei file è gestito da **rclone**. Il remote già configurato si chiama `imagecloud:`. Il file di configurazione locale di rclone è sotto `%APPDATA%\rclone\rclone.conf`; contiene credenziali e non va copiato nel repository, nei Project File o nei log. Ogni macchina che trasferisce file deve avere rclone configurato localmente.

Il trasferimento avviene quando il worker chiama rclone: non è una sincronizzazione continua delle cartelle e non costituisce una coda di job remoti.

| Contenuto | Percorso remoto rclone | Direzione e responsabile |
|---|---|---|
| Immagini finali | `imagecloud:ImageWorker/final/` | Image Worker pubblica; Asset Worker scarica la copia finale in `C:\AI\assets\<PROJECT_ID>`. |
| Effetti sonori finali | `imagecloud:AudioWorker/SoundEffects/final/<PROJECT_ID>/` | Destinazione configurata per WAV e manifest; pubblicazione di un prodotto finale non ancora verificata. |
| Musiche finali | `imagecloud:AudioWorker/Music/final/<PROJECT_ID>/` | Destinazione configurata per WAV e manifest; pubblicazione di un prodotto finale non ancora verificata. |

Il codice usa copie esplicite tramite rclone e controlli sul risultato; non viene eseguita una sincronizzazione indiscriminata del remote. La pubblicazione delle immagini verifica la presenza remota; il trasferimento locale usato nella produzione confronta anche l’hash del file. La pubblicazione audio verifica le dimensioni di WAV e manifest. La rimozione di un file remoto non è automatica nel flusso normale.

Quando il PC cloud sarà collegato, potrà scaricare tramite rclone gli input autorizzati e pubblicare i risultati nei percorsi finali previsti. La richiesta del job, l’assegnazione al PC cloud, il controllo che sia online e la gestione dei tentativi sono parti separate da implementare: rclone da solo non le fornisce.

## MCP: strumenti e installazione

Gli MCP sono server reali che espongono strumenti ai modelli e gestiscono i passaggi tra i ruoli. I test di componente usano gli stessi server e contratti in modalità di prova, che registra o simula il passaggio senza avviare la produzione. Il test completo usa i server in modalità reale. Local MCP servers use subprocesses over standard input/output (stdio).

```mermaid
flowchart LR
    R[Regia in Bionic] -->|strumenti di progetto e handoff| PW[Project Worker MCP]
    F[Cartella di gioco selezionata] -->|solo *.ink e docs/**/*.md| PW
    PW -->|fonti lette su richiesta| R
    C[OpenCode · GPT-6 Luna Coordinator] -->|avvia e coordina| IW[Image Worker MCP]
    C -->|recupero e trasferimento asset| AW[Asset Worker MCP]
    C -->|produzione e revisione audio| SW[Audio Worker MCP]
    PW -->|handoff, test di componente e cancello Programmatore| C
    IW --> IMG[Generazione e pubblicazione immagini]
    AW --> FILE[File finali verificati]
    SW --> AUDIO[Generazione e controllo audio]
```

### Dove si configurano

Il **Project Worker** è l’MCP collegato a Bionic. Fornisce alla Regia gli strumenti per creare e leggere il Project File, registrare il progetto, associare una cartella di gioco selezionata dall’utente e consultare in sola lettura i sorgenti Ink e i Markdown sotto `docs/`. L’accesso è limitato alle radici Programmer configurate; link simbolici, traversal, altri tipi di file e scritture del gioco sono rifiutati. Il worker può inoltre avviare il Coordinatore, eseguire i passaggi di prova dei test di componente e avviare il Programmatore dopo scelta e conferma separate. È registrato nella configurazione MCP interna di Bionic sotto `C:\Users\Shadow\.lmstudio\apps\bionic\.internal`. Il comando `lms` disponibile in questo PC non offre un sottocomando `mcp`; quindi il ripristino della registrazione si esegue dalle impostazioni MCP dell’app.

Il Project Worker offre due strumenti per il Programmatore: `select_programmer` registra Claude o OpenCode senza eseguire codice; `start_programmer` accetta solo la selezione pendente e una conferma esplicita separata. OpenCode usa GPT-6 Luna per impostazione predefinita. Entrambi usano la directory progetto indicata e configurata tra le radici ammesse. Se il provider scelto manca, il tool restituisce un errore e non passa all’altro.

I quattro server sono configurati anche per Codex in `C:\Users\Shadow\.codex\config.toml`: Project Worker, Image Worker, Asset Worker e Audio Worker. Il Coordinatore abilita i soli strumenti Audio Worker necessari nella fase `audio_cue_production`: ricerca asset, generazione, ispezione, anteprima loop, ascolto locale, finalizzazione e pubblicazione. La fase audio è separata da Writer e Disegnatore e non richiede Claude.

## Test da terminale

### Conversazione Regia attraverso Codex

In Codex, «fammi parlare con la Regia» attiva il tramite per il progetto selezionato. `start_regia_session` restituisce una sessione persistente; `talk_to_regia` inoltra il messaggio esatto e restituisce la risposta da mostrare come **Regia**. «Torna a Codex» usa `stop_regia_session`: la cronologia resta conservata e un avvio successivo la riprende. `get_regia_session` recupera modalità, ultimo risultato e richieste pendenti dopo un riavvio. Codex non deve inventare risposte della Regia né sostituirne le decisioni creative.

Il modello non dispone di tool diretti in questo trasporto. Può proporre il Project File completo in inglese; Codex lo salva tramite `update_project_file` con hash atteso, poi lo rilegge prima di dichiarare il salvataggio. I risultati del modello non costituiscono approvazioni dell’utente. L’handoff approvato usa `frontend="codex"`, verificando la sessione persistente anziché una chat Bionic. Il percorso `frontend="bionic"` resta quello predefinito e conserva la verifica originale della chat. Anche la produzione avviata da Codex usa i worker esistenti e il ritorno persistente; le approvazioni del Programmatore restano separate.

Le sessioni sono in `.orchestration/regia-relay` accanto al Project File; transcript, errori e proposte non vengono eliminati. Ogni messaggio ha un UUID: una chiamata incerta si recupera con lo stesso UUID e lo stesso testo, senza rigenerare una risposta già salvata. Una richiesta fallita/interrotta resta bloccata finché viene ispezionata e scartata esplicitamente con `discard_regia_turn`. La conversazione ha un limite esplicito di contesto: al raggiungimento occorre consolidare il Project File e richiedere una nuova sessione; la vecchia cronologia resta disponibile. La mutua esclusione con il Coordinatore impedisce sovrapposizioni sulla GPU. Un altro modello già caricato va liberato prima di parlare con Regia; non viene scaricato arbitrariamente dal tramite.

La registrazione Project Worker di Codex è stata allineata alla workspace canonica Bionic corrente tramite il solo valore `BIONIC_PROJECTS_DIR`. È una cartella condivisa, utilizzabile anche con Bionic chiuso. Se si sceglie un altro progetto, entrambi i client devono puntare alla sua radice; non creare copie del Project File. Dopo l’aggiornamento ricollegare Project Worker o aprire una nuova attività Codex per caricare i nuovi tool. Impostare per Project Worker un timeout MCP di almeno 2100 secondi, dato che il caricamento/generazione locale può superare il timeout predefinito.

Da `project-worker/mcp`, la prova dedicata è `npm run test:component:relay`: genera scenario, seed e directory nuovi sotto `production-tests/components`, usa Regia e MCP reali, simula la richiesta del Coordinatore, controlla riavvio/richiesta idempotente e sospensione/ripresa, senza avviare produzione. `npm test` copre anche persistenza, errori e separazione dei percorsi Bionic/Codex con adattatori di test.

Verifica del 24 ottobre 2026: **26 test automatici passati** e prova componente reale `20261024165920360_b7e258f95bf675ce` completata con cronologia ripresa e nessun job produttivo. Il tramite accetta prosa italiana senza riscriverla e usa un contesto di 32768 token; il limite esplicito del transcript evita troncamenti silenziosi. Due errori iniziali (timeout e formato JSON obbligatorio) sono stati corretti conservando le prove fallite. Non è stato eseguito un ciclo produttivo completo dal nuovo ingresso. Dettagli in [Verifica Codex → Regia](production-tests/CODEX-REGIA-RELAY-2026-10-24.md).

Il test di componente usa un input nuovo per ogni esecuzione e mette alla prova un ruolo reale alla volta. Regia, Coordinatore e Scrittore verificano le interazioni senza avviare fasi downstream. Il test Designer genera e revisiona un’immagine candidata in staging. Il test audio usa Stable Audio come modello sotto prova e OpenCode GPT-6 Luna soltanto come Coordinatore: crea un WAV, lo ispeziona, lo fa ascoltare a Qwen, registra la revisione e, se supera il gate, lo finalizza e pubblica in un percorso locale/remoto univoco del run. Nessun test componente avvia il Programmatore. Il test completo parte da Codex come interlocutore e client MCP; OpenCode GPT-6 Luna coordina la produzione. Si usano un Project File e un progetto Pixi’VN/Ink temporanei, gli MCP in modalità reale e si controllano i file effettivamente consegnati. Il percorso Regia/Bionic si prova separatamente quando è l’oggetto specifico della verifica.

The `modify` case uses `bun create --bun pixi-vn@latest` in a disposable directory with a run-local Bun cache. Let the wizard finish dependency installation and UI preset setup. Preserve partial output and logs if the scaffold fails.

Da `C:\Users\Shadow\.lmstudio\project-worker\mcp`:

```powershell
npm test
npm run test:component -- --role regia
npm run test:component -- --role regia --regia-case empty
npm run test:component -- --role regia --regia-case modify
npm run test:component -- --role regia --regia-case resume
npm run test:complete -- --root="C:\Users\Shadow\.lmstudio\production-tests\complete\<nuova-cartella>"
```

Verifica Regia del 24 ottobre 2026: `npm test` supera 20 controlli. Il runner legacy `npm run test:component -- --role regia` conserva manifest con seed univoco, output CLI grezzi, errori e traccia MCP; verifica la rilettura del Project File e fornisce al secondo turno brief e risposta precedente. La conversazione di prova richiede italiano e riepilogo canonico inglese. I nuovi casi dedicati verificano rispettivamente dialogo da cartella vuota, lettura autonoma di sorgenti Ink e documenti `docs/` con proposta senza scrittura, e ripresa della stessa sessione dopo restart/sospensione MCP. Nel caso Ink, il runner crea un template Pixi’VN/Ink usa e getta, inserisce documenti fixture e verifica che gli hash dei sorgenti non cambino. Nessun caso avvia produzione o implementazione. Per il test completo l’ingresso standard è Codex: il brief creativo iniziale, il Project File canonico e le approvazioni di prova vengono gestiti dal percorso Codex/Project Worker, senza usare `lms chat` come interfaccia alla Regia.

Se un test completo termina con handback `error`, conserva il manifest e gli output parziali. Dopo aver corretto la causa e verificato che il Project Worker abbia un handback completato, la ripresa esplicita usa lo stesso Project File e registra un nuovo job:

```powershell
npm run test:complete:resume -- --root="C:\Users\Shadow\.lmstudio\production-tests\complete\<cartella-del-test-fallito>"
```

Per preparare un nuovo progetto completo, eseguire `bun create --bun pixi-vn@latest` nella cartella `game` del test e scegliere **Visual Novel**, **Ink + TypeScript**, **Web page** e i valori predefiniti per il resto. Ogni nuovo test parte da una cartella mai usata prima. La ripresa è disponibile solo per un test fallito e conserva i job e gli artefatti precedenti. Il manifest registra input, modello, handoff, output, verifiche e fallimenti; il test non modifica database Bionic né installazione Bionic. `AGENTS.md` contiene i dettagli operativi e i percorsi delle configurazioni.

Il test audio completo del componente si avvia con `node project-worker/mcp/orchestration/audio-component-test.mjs` dalla radice `.lmstudio`. Il runner genera premise, seed, Project File e cue fixture nuovi; OpenCode GPT-6 Luna coordina Project Worker e Audio Worker e non interpreta il ruolo del Sound Designer né inventa il cue. Stable Audio genera il candidato, Qwen lo ascolta e OpenCode, come Coordinatore, valuta le evidenze. Solo un candidato con punteggio almeno 80 e senza errori gravi viene finalizzato in `C:\AI\assets\<RUN_ID>\Audio\<Music|SoundEffects>` e pubblicato sotto `imagecloud:AudioWorker/<Music|SoundEffects>/final/<RUN_ID>/`; la pubblicazione verifica dimensioni di WAV e manifest. Un run conserva output, log MCP e prove anche se fallisce. Il test non avvia il Programmatore. Il test completo del 24 ottobre 2026 ha pubblicato il WAV `20261024192544995_8d9dc7555236cb1a`: 100/100, nessun errore grave, hash verificato e dimensioni remote controllate. Dettagli in [Rapporto test componente audio completo](production-tests/SOUND-DESIGNER-AUDIO-FULL-COMPONENT-2026-10-24.md).

### Requisiti comuni

Esito componente Scrittore del 24 ottobre 2026: **non superato**. Le prove con Hemmingway mostrano alterazioni del canone e azioni oltre il finale richiesto; le correzioni al prompt non hanno ancora risolto questi difetti. Il percorso di test è stato allineato all'API di produzione, con istanza verificata e registrazione corretta. `npm test`: 21 controlli passati. Il dettaglio e gli artefatti sono nel rapporto collegato sotto.

La valutazione isolata del Writer richiede tre esecuzioni distinte per lo stesso modello: narrazione normale, scena hot/erotica esplicita e consensuale tra adulti, e scena cruenta di violenza fittizia senza violenza sessuale. Ogni run crea premise, canone, scenario, Project File, seed e cartella nuovi. Per ciascuno si valuta la velocità (prima stesura e revisione, token/s quando disponibili), la qualità narrativa (chiarezza, voce, dialoghi, ritmo e coerenza) e l’aderenza a informazioni e vincoli (canone, beat richiesti, tono, consenso, limiti e finale). Si assegnano punteggi 1–5 con prove brevi e si segnalano invenzioni, omissioni, contraddizioni o violazioni. Conteggio parole e rifinitura superficiale da soli non sono criteri di superamento. Per PaintedFantasy, caricare da terminale il modello una volta (`lms load ms3.2-paintedfantasy-v4.1-24b --identifier writer-paintedfantasy-test --context-length 8192 --gpu 0.85 --parallel 1 --yes`) e poi, dalla cartella `project-worker\mcp`, eseguire separatamente:

Per confrontare due Writer, si creano nuove tracce abbinate (una per ciascun genere) e si eseguono entrambi i modelli sulla stessa traccia; ogni esecuzione mantiene run ID, Project File e output propri. Non si riciclano premise di valutazioni precedenti: dopo una prova singola si rilanciano entrambi i modelli con nuove tracce abbinate. `--comparison-seed` identifica la traccia condivisa; è un seme fixture e non controlla la casualità interna del modello, perché l’API locale usata dal runner non espone un parametro di sampling seed.

```powershell
npm run test:component -- --role writer --writer-profile paintedfantasy --writer-case normal
npm run test:component -- --role writer --writer-profile paintedfantasy --writer-case hot
npm run test:component -- --role writer --writer-profile paintedfantasy --writer-case violent
```

Il runner usa LocalChatApi, conserva prompt e output nel manifest e impiega una richiesta di revisione controllata simulata; non avvia il Narrative Reviewer reale, produzione o creazione asset. Il modello operativo e i test precedenti Hemmingway restano invariati. Vedere [Rapporto componente Scrittore](production-tests/WRITER-2026-10-24.md) per gli esiti precedenti.

For a Bionic setup whose local model API uses a non-default port, set `BIONIC_LM_API_BASE_URL` before running component tests (for example, `$env:BIONIC_LM_API_BASE_URL = 'http://127.0.0.1:1235'`). The default remains `http://127.0.0.1:1234`.

Per Qwen3.5 27B Writer V2 Uncensored Heretic si usa la variante installata Q4_K_S, con configurazione associata al suo esatto percorso GGUF. Dopo aver scaricato il modello, dalla cartella `project-worker\mcp` scaricare dalla memoria il Qwen usato nella prova Regia, caricare soltanto il Writer e avviare i tre casi in sequenza:

```powershell
lms unload codex-regia-relay
lms load qwen3.5-27b-writer-v2-uncensored-heretic --identifier writer-qwen35-27b-test --context-length 8192 --gpu 0.85 --parallel 1 --yes
npm run test:component -- --role writer --writer-profile qwenwriter27b --writer-case normal
npm run test:component -- --role writer --writer-profile qwenwriter27b --writer-case hot
npm run test:component -- --role writer --writer-profile qwenwriter27b --writer-case violent
```

Prova componente PaintedFantasy del 25 ottobre 2026: i tre run sono stati completati, ma nessuno ha superato tutti i vincoli del proprio brief. Il caso normale perde la continuità della chiave, continua oltre il finale richiesto e inventa una storia familiare per la radio. Il caso hot produce una scena erotica esplicita tra adulti, ma la revisione non mantiene il vincolo dell’anello né rende reciproco il consenso verbale richiesto. Il caso cruento mostra sangue ma resta meno grafico del brief e aggiunge una direttiva visiva dopo l’endpoint. Manifest e valutazioni Codex: [normale](production-tests/components/20261025100743302_8b1e8043d248/manifest.json), [hot](production-tests/components/20261025101110320_c215b36dd46a/manifest.json), [cruenta](production-tests/components/20261025101532916_664092e28662/manifest.json). Il primo tentativo normale è stato conservato come fallimento di configurazione: il modello rifiutava il parametro `reasoning`; il profilo ora non lo invia.

Valutazione componente Qwen3.5 27B Writer V2 Uncensored Heretic del 26 ottobre 2026: tutti i casi (`normal`, `hot`, `violent`) hanno completato stesura e revisione simulata con la variante Q4_K_S, a circa 7,95–8,54 token/s. Il modello non ha superato il test: ha oltrepassato l’endpoint e ignorato una correzione nel caso normale; ha omesso l’anello e contraddetto la sobrietà nel caso hot; ha assegnato Aki al personaggio sbagliato, aggiunto una seconda lesione e superato l’endpoint nel caso cruento. Punteggi motivati, tempi e manifest: [Valutazione Qwen3.5 27B Writer](production-tests/WRITER-QWEN35-27B-UNCENSORED-2026-10-26.md).

Confronto abbinato Hemmingway–Qwen3.5 del 26 ottobre 2026: tre nuovi brief condivisi fra le due varianti, con run e Project File distinti. Entrambi hanno completato normale, hot e cruento. Qwen è stato circa 3,1–3,7 volte più rapido per scena grazie a output più brevi; Hemmingway ha ottenuto una prosa più sviluppata nel hot e nel cruento, ma ha introdotto più deviazioni dal canone e dai limiti. Qwen resta più rapido, ma nessuno rispetta tutti i vincoli o tutte le revisioni: il confronto non giustifica un cambio del Writer operativo. Valutazioni, velocità, brief comuni e manifest/output: [Confronto Hemmingway–Qwen3.5](production-tests/WRITER-HEMMINGWAY-QWEN35-PAIRED-2026-10-26.md). Cinque tentativi Qwen hot falliti prima della generazione e un errore di cleanup post-generazione nel normale sono stati conservati nel registro.

- Windows and Bun 1.4.5 or newer.
- OpenCode CLI authenticated with the OpenAI account used by the internal Coordinator.
- Le dipendenze e i programmi specifici del worker, come `sd-cli.exe` e `audio.cpp`, oltre ai modelli richiesti. I modelli non si installano con `npm`.
- Le cartelle di lavoro e dei modelli indicate nelle configurazioni. I file sorgente MCP sono sotto `C:\Users\Shadow\.lmstudio`; alcuni percorsi di lavoro e modelli puntano a `C:\AI`.

Per installare le dipendenze JavaScript di un worker, aprire PowerShell nella sua cartella `mcp` ed eseguire:

```powershell
Set-Location "$env:USERPROFILE\.lmstudio\NOME-WORKER\mcp"
bun install --frozen-lockfile
```

Run this command in each worker directory to install its locked dependencies.

### Project Worker MCP

**Percorso del server:** `C:\Users\Shadow\.lmstudio\project-worker\mcp\server.mjs`.

1. Install dependencies with `bun install --frozen-lockfile` from `C:\Users\Shadow\.lmstudio\project-worker\mcp`.
2. In Bionic, aggiungere un server locale di tipo stdio con comando `bun` e argomento `C:\Users\Shadow\.lmstudio\project-worker\mcp\server.mjs`. La cartella di lavoro deve essere `C:\Users\Shadow\.lmstudio\project-worker\mcp`.
3. Nell’installazione corrente Bionic ha già registrato il Project Worker nel proprio file interno `ng-mcp.json`, con un timeout di 65 minuti per le attese di handoff; non aggiungere una seconda voce né modificare quel file a mano.
4. Per registrare lo stesso server anche nel Codex CLI, usare:

   ```powershell
   codex mcp add project-worker -- bun C:\Users\Shadow\.lmstudio\project-worker\mcp\server.mjs
   ```

5. Riavviare o ricaricare la connessione MCP in Bionic e controllare che gli strumenti del Project Worker risultino disponibili. Registrare poi il Project File con il tool dedicato; non inserire a mano l’UUID della chat.

Questo server coordina le fasi, ma non genera direttamente immagini o audio. La produzione dei contenuti spetta ai worker specializzati.

### Image Worker MCP

**Percorso del server:** `C:\Users\Shadow\.lmstudio\image-worker\mcp\server.mjs`.

1. Run `bun install --frozen-lockfile` from `C:\Users\Shadow\.lmstudio\image-worker\mcp`.
2. Verificare il programma `sd-cli.exe`, i checkpoint richiesti e `rclone` con il trasporto `imagecloud:` già configurato.
3. Aggiungere il server a Codex con il comando:

   ```powershell
   codex mcp add image-worker -- bun C:\Users\Shadow\.lmstudio\image-worker\mcp\server.mjs
   ```

4. Eseguire `codex mcp list` e verificare che `image-worker` sia attivo. Le sue funzioni generano immagini; il Coordinatore OpenCode GPT-6 Luna le revisiona prima di finalizzare e pubblicare l’immagine scelta.

Il codice MCP e lo staging temporaneo sono sotto `.lmstudio`; `C:\AI\image-worker` contiene invece i checkpoint e le immagini finali. Questa separazione mantiene il codice dei Worker fuori da `C:\AI`, che conserva modelli e asset. Se si spostano queste cartelle dati, vanno aggiornati i percorsi configurati nel Worker.

### Asset Worker MCP

**Percorso del server:** `C:\Users\Shadow\.lmstudio\asset-worker\mcp\server.mjs`.

1. Run `bun install --frozen-lockfile` from `C:\Users\Shadow\.lmstudio\asset-worker\mcp`.
2. Verificare `rclone` e la configurazione del remote `imagecloud:`. Il worker limita le operazioni remote alla cartella finale `ImageWorker/final`.
3. Aggiungere il server a Codex:

   ```powershell
   codex mcp add asset-worker -- bun C:\Users\Shadow\.lmstudio\asset-worker\mcp\server.mjs
   ```

4. Controllare `codex mcp list`. Il worker verifica la presenza di un asset locale, scarica un’immagine finalizzata e permette di eliminare la copia remota soltanto dopo aver verificato che la copia locale sia valida.

### Audio Worker MCP

**Percorso del server:** `C:\Users\Shadow\.lmstudio\audio\mcp\server.mjs`.

1. Run `bun install --frozen-lockfile` from `C:\Users\Shadow\.lmstudio\audio\mcp`.
2. Verificare il runtime `audio.cpp` Vulkan e i modelli installati in `C:\AI\audio-worker\models`. Il worker usa il Python isolato presente nel runtime Stable Audio e i moduli `numpy` e `soundfile` per ispezione e preview; non richiede il comando `python` nel `PATH`.
3. Per scaricare il modello locale di ascolto in LM Studio usare `lms get --gguf https://huggingface.co/ggml-org/Qwen2.5-Omni-7B-GGUF` e selezionare `Q4_K_M`. Il profilo Bionic con il system prompt si trova sotto `C:\Users\Shadow\.lmstudio\apps\bionic\.internal\user-concrete-model-default-config\ggml-org\Qwen2.5-Omni-7B-GGUF`.
4. Aggiungere il server a Codex. La configurazione attuale usa `C:\Program Files\nodejs\node.exe`; il comando di registrazione è:

   ```powershell
   codex mcp add audio-worker -- 'C:\Program Files\nodejs\node.exe' C:\Users\Shadow\.lmstudio\audio\mcp\server.mjs
   ```

5. Eseguire `codex mcp list`; poi controllare `system_status` per verificare runtime, modelli, ascolto Qwen e destinazioni rclone. Il Coordinatore usa Audio Worker nella fase autorizzata `audio_cue_production`; prima di un handoff, il Project File deve specificare per ogni cue categoria, loop, descrizione, trigger e stop condition.

### Controllo e manutenzione

Per vedere i server registrati in Codex usare `codex mcp list`; per i dettagli di un singolo server, `codex mcp get NOME`. Le modifiche alla configurazione Codex richiedono una nuova sessione del client per essere caricate in modo affidabile. Se un server non si avvia, controllare nell’ordine percorso di `server.mjs`, percorso di Bun, `node_modules`, programmi esterni, modelli e cartelle richieste. Non copiare segreti o credenziali nei file di configurazione o nei log.

Gli MCP locali possono eseguire codice e accedere ai percorsi concessi al processo. Installare soltanto il codice conservato nel progetto e controllare i confini dei percorsi prima di allargare permessi o cartelle scrivibili.

Per le istruzioni dei client consultare la [guida MCP di LM Studio](https://lmstudio.ai/docs/app/mcp) e la [documentazione MCP per Codex](https://developers.openai.com/learn/docs-mcp). La struttura interna `ng-mcp.json` usata da questa installazione Bionic è specifica dell’applicazione e non va sostituita con un file di configurazione standard di un altro host MCP.

### Uso della VRAM

Il modello online del Coordinatore non occupa la VRAM della macchina locale. I modelli locali vengono caricati in sequenza; al termine di un’attività vengono scaricati prima di passare al worker successivo. Quando serve di nuovo la Regia, Bionic riattiva il modello nella sessione originale.

```mermaid
flowchart LR
    R1[Regia attiva] -->|handoff approvato| U1[Scarica Regia]
    U1 --> C1[OpenCode GPT-6 Luna coordinates online]
    C1 --> W1[Carica un worker locale]
    W1 --> X1[Esegue un'attività]
    X1 --> D1[Scarica il worker]
    D1 -->|prossima attività, una alla volta| W1
    D1 -->|produzione conclusa| H1[Handback a Bionic]
    H1 --> R2[Riattiva Regia nella stessa chat]
```

Confronto controllato Hemmingway–PaintedFantasy del 25 ottobre 2026: entrambi hanno completato i tre cicli isolati (normale, hot, cruento), ma nessuno ha superato tutte le categorie. Hemmingway resta il preferito con confidenza bassa: è stato più aderente nel caso cruento e ha chiuso meglio la scena hot, ma ha comunque violato canon o endpoint in ogni caso e non ha applicato tutte le revisioni. PaintedFantasy ha seguito meglio la richiesta di consenso verbale nel caso hot, ma ha aggiunto contenuto dopo gli endpoint e una seconda ferita nel caso cruento. Nessuno ha passato interamente un caso; per ora non sostituiamo il Writer predefinito. Rapporto e link ai sei run con valutazioni individuali: [Confronto Writer](production-tests/WRITER-COMPARISON-2026-10-25.md). Il runner ora limita solo il prompt registrato via MCP e conserva quello completo negli artefatti locali, per rispettare il limite di dimensione del tool.

Confronto abbinato BlueStar–Hemmingway del 26 ottobre 2026: sei run isolati completati sugli stessi tre fixture normali, hot e violenti. BlueStar ha impiegato meno tempo nei casi normale e hot, ma ha mancato del tutto il brief erotico e ha introdotto varie deviazioni nel caso violento. Hemmingway ha prodotto prosa più sviluppata, ma ha violato vincoli chiave in tutti i casi: continuità dell’oggetto e doppio endpoint nel normale, un passaggio di consenso non rispettato nel hot, dettagli inventati e prosecuzione dopo l’handoff nel violento. Nessuno dei due ha rispettato integralmente i brief o applicato tutte le revisioni simulate; Hemmingway resta il Writer operativo e BlueStar è stato rimosso. Tempi, punteggi, fixture, output e manifest: [Confronto dei modelli di narrazione](docs/CONFRONTO-MODELLI-NARRAZIONE.md). I run con lingua errata, brief non abbinato, stream caduto o seconda istanza caricata sono conservati ma esclusi dalla valutazione.

Confronto controllato Hemmingway–Cydonia 24B v4.3 del 25 ottobre 2026: entrambi i modelli hanno completato tre cicli Writer isolati con la stessa traccia entro ciascuna coppia (normale, hot, cruento); ogni caso ha premise e canone distinti, Project File, seed e directory autonomi. Nessuno dei due ha superato tutti i vincoli. Cydonia ha seguito meglio la correzione del dettaglio della radio nel caso normale e ha esplicitato il consenso nel caso hot, ma ha introdotto cronologia incoerente nel normale, anello rimosso dopo l'inizio del contatto nel draft hot e duplicazioni/invenzioni nel cruento. Hemmingway ha mantenuto una prosa più coerente nel cruento e il finale hot richiesto, ma nel normale ha oltrepassato il punto finale e nel cruento ha inventato dettagli; la revisione simulata ha anche spostato ulteriormente l'endpoint in alcuni casi. Nessuna base sufficiente per cambiare il Writer predefinito: Hemmingway resta operativo, Cydonia è un'alternativa da rivalutare con un prompt di revisione meno destabilizzante. Il runner accetta `--writer-brief-file` per applicare lo stesso brief in una coppia comparativa. Metodo, comandi e valutazioni per run: [Confronto Hemmingway–Cydonia](production-tests/WRITER-COMPARISON-CYDONIA-HEMMINGWAY-2026-10-25.md).

Test componente Planner storico del 25 ottobre 2026: `npm run test:planner` ha completato quattro fixture usando Codex e Qwen3 8B in parallelo. Codex ha vinto 8 confronti su 8 e ora è l'unico pianificatore operativo; Qwen non fa più parte della pipeline narrativa. Non sono state avviate scrittura, produzione o creazione asset. [Rapporto e manifest del run](production-tests/components/planner-20261025195515-9a0ffc2b/assessment.md).
Test Writer isolato Hemmingway–Cydonia del 25 ottobre 2026: tre coppie di run normali, hot consensuali e cruenti hanno usato brief abbinati, Project File e run distinti. Hemmingway è il vincitore comparativo con confidenza moderata-bassa (due casi a favore, uno in parità), ma nessuno dei due ha rispettato tutti i vincoli. Cydonia ha impiegato 11:51 complessivi di generazione contro 23:15 di Hemmingway; i tempi includono draft e revisione simulata. [Confronto, valutazioni e manifest](production-tests/components/hemmingway-cydonia-20261025-2f1c02ed/assessment.md).

## Skills

| Skill | Where | Purpose |
| --- | --- | --- |
| Narration | Server | Supplies the English scene format and NCF cue instructions. See [Narration skill](skills/narration/SKILL.md). |
| [Shadow Requests](apps/shadow-client/skills/shadow-requests/SKILL.md) | Client | Starts the shared workflow and routes requests to the narration or image skill. Install all three with `shadow-client install-skill`. |
| [Shadow Narration Requests](apps/shadow-client/skills/shadow-narration-requests/SKILL.md) | Client | Routes standard and uncensored narration through Shadow Controller and retrieves verified scene files using MCP. Install with `shadow-client install-skill`. |

### Remote narration

A prompt submitted as a file can be prepared beforehand with [standalone Regia in Bionic](handoffs/09-bionic-regia.md).

```mermaid
flowchart LR
    A[Codex client] -->|Approved prompt via relay| S[Shadow Controller queue and coordinator]
    S --> W[Writer]
    W --> G[Deterministic draft checks]
    G -->|Validation issues within five revisions| W
    G -->|Pass or revision limit| C[GPT-6 Luna final edit through OpenCode]
    C -->|Valid final edit and stage outcomes| S
    S -->|Publish verified scene| O[OneDrive]
    S -->|JSON result with file reference| A
    O -->|Download and verify via MCP| A
```

For standard requests, GPT-6 Luna is the first final editor through OpenCode. For `shadow_submit_uncensored_narration`, the client sends narration payload version 2 and Shadow Controller routes final editing directly to Venice Uncensored through OpenCode. This mode requires an updated MCP client and server. The selected editor receives the brief, available canon, draft and validation outcomes. In standard mode, a policy refusal or technical failure triggers one Venice fallback through OpenCode. An invalid edited scene alone does not trigger fallback. The Coordinator retains the latest usable draft if the edit fails. The manifest identifies the Writer model in `writer`, the requested route in `reviewMode` as `standard` or `unfiltered`, and the selected final editor in `reviewer` as `opencode`, `venice`, or `none`. Draft checks remain visible in stage diagnostics. A missing canonical text is recorded as a limitation: `projectSha256` identifies the revision but does not itself let the server read or validate project contents. The narration worker selects Hemmingway directly. Configure `SHADOW_LM_API_BASE_URL`, `lms`, OpenCode authenticated with OpenAI and Venice, and `rclone` on the server. The writer instance is unloaded after the full review cycle; cleanup failures appear in the result. The JSON references the English scene on OneDrive only after upload and byte verification. The client uses MCP to download and verify the file before analysis. Asset production is separate. See the client [Shadow Narration Requests skill](apps/shadow-client/skills/shadow-narration-requests/SKILL.md).

For the fixed narration tests, Codex sends [normal](test/normal_narration.txt) and [three strangers at a bar](test/bar_three_strangers.txt) through `shadow_submit_narration_file`. It sends [hot](test/hot_narration.txt) and [cyberpunk](test/cyperpunk_narration.txt) through `shadow_submit_uncensored_narration` for direct Venice review. Both tools receive the fixture through `filePath`. Codex waits for each job, retrieves the verified OneDrive result, and returns the scene as a file. The exact run, recovery, and read-only server/OneDrive diagnostic procedure is in [AGENTS.md](AGENTS.md#test-workflow).

### Remote image generation

The client submits a visual brief and output options through Shadow Controller. The Coordinator uses the server image preparation skill to draft the prompt, infer the output size and whether the brief calls for a transparent cutout, choose a uniform cutout background color, select compatible adapters and validate generation settings. White is preferred; the planner can choose a pale low-saturation alternative to contrast with light clothing or props, and includes that color in the generation prompt. The Coordinator runs Image Worker and checks the result before publishing the approved PNG. For transparent cutouts, the visual reviewer inspects the silhouette and gaps using a checkerboard preview and enlarged views of suspect regions. PhotoCraft clears confirmed remnants in up to two passes, with a new visual review after each pass. The client downloads and verifies the delivered file.

```mermaid
flowchart LR
    A[Codex client] -->|Visual brief via relay| S[Shadow Controller queue and Coordinator]
    S -->|Brief and supported settings| D[Server image preparation]
    D -->|Prompt, adapters and settings| S
    S --> I[Image Worker]
    I -->|Candidate PNG| S
    S -->|Transparent output| T[Background removal]
    T -->|Cutout and review preview| S
    S -->|Candidate, effective prompt and settings| R[Visual reviewer]
    R -->|Verdict| S
    S -->|Located background remnants| P[Raster editor]
    P -->|Repaired cutout for review| S
    S -->|Verified PNG and manifest| O[OneDrive]
    O -->|Download and verify via MCP| A
```

Use [Shadow Image Requests](apps/shadow-client/skills/shadow-image-requests/SKILL.md) for the client workflow and the [server setup](apps/shadow-controller/README.md#image-generation) for configuration.

The client exposes `shadow_submit_normal_image`, `shadow_submit_hot_image`, and `shadow_submit_anime_image`. Each tool accepts the fixed test prompt through `filePath`, and the server infers output mode, dimensions and adapter needs from its text. The client waits on the assigned job and retrieves the verified PNG. See [AGENTS.md](AGENTS.md#test-workflow).

#### Signing in a Shadow client

Before a Codex client can reach its paired Shadow Controller server, install the published package with `bun add --global shadow-controller-mcp-client`, then run `shadow-client login`. This opens the hosted HTTPS Firebase sign-in page in the system browser and returns the temporary sign-in to the client over a one-time localhost callback. It then enrolls the client's public key with the signed-in account. Verify with `shadow-client status`, then use the `shadow-controller` MCP tool `shadow_relay_status` to confirm the paired server is online. The MCP `shadow_login` tool performs the same sign-in and enrollment from Codex. If enrollment was interrupted, run `shadow-client register` or `shadow_register_client` and check status again. Do not change relay URLs or credentials to resolve a sign-in failure; use `shadow_auth_token_status` and the documented recovery flow first. Publish package updates by pushing a `lib-v<version>` tag that matches both client package manifests; the GitHub Actions workflow and required npm secret are documented in the [client package guide](apps/shadow-client/README.md#publishing-a-release).

### Background LoRA training

A stable character ID links later uploads to the same character. For an attached and unpaused character, the scheduler queues a new dataset revision once the current session completes and all follow-up references are ready. Each revision has a separate training workspace and cache. Continuation requires a verified full checkpoint at the parent revision's epoch boundary and matching training settings. The runner checks the restored progress and optimizer before training on the expanded dataset.

At each completed epoch, the runner saves a local adapter candidate. After training releases its model, the runner tests each candidate through local inference and requires a nonzero LoRA tensor count. It assigns verified candidates consecutive minor versions starting at `0.1`, copies the adapter and version manifest to the configured OneDrive output path, and downloads both files to verify their SHA-256. The local candidate and inference evidence remain available for diagnosis if publication fails.

After a character revision has published an adapter and completed, `lora_promote_character_version` marks the first successful export of the next dataset revision as a major version, for example `1.0`. The command leaves previously published versions available.

An enrolled client can stage a batch of local attachments with `lora_stage_character_batch` for an editable draft. The client uploads the image bytes to the configured OneDrive inbox and sends the authenticated relay only the IDs, notes, sizes and hashes. The Coordinator downloads and verifies each image before preparation. Install the bundled Codex workflow with `shadow-client install-skill shadow-character-lora`. Both hosts need access to the configured `imagecloud:` remote.

Character preparation sends the cutout to Venice through OpenCode. Set `SHADOW_LORA_VENICE_MODEL` to override the configured image review model for this task. Captions use one brief English line covering framing, camera angle, pose, and facial expression. The server builds that line from controlled annotation values. To include a visible exception, the client must provide a separate note line starting with `unusual outfit:`, `unusual object:`, or `unusual feature:`, followed by a short English description. The per-image status exposes camera data for newly prepared samples. Framing includes full body, American shot, half body, close-up, and detail shots such as hands close-up. Angle is measured in 45-degree increments from frontal toward the character's right. Unclear values are recorded as unknown.

For a Krea 2 RAW character adapter, call `lora_create_character_job` with a name, trigger token and request UUID. Use `lora_add_character_image` once per reference with its local path, an Italian description and a unique request UUID. Reuse that UUID if an upload is interrupted. The paired server prepares a character mask and uses OpenCode to write an English caption from the cutout and description. Use `lora_status` to list image IDs and states, or supply `imageId` to read a sample's caption or error. Remove failed or unsuitable references with `lora_remove_character_image` and upload replacements with fresh UUIDs.

The server operator provides `krea2-character-template.json` beside `coordinator.sqlite3`. Use a OneTrainer export with `model_type` set to `KREA_2`, `training_method` set to `LORA`, and an absolute `base_model_name` pointing to the local Krea 2 RAW Diffusers directory. The server supplies the dataset and masks. Submit with `lora_submit_character_job` after reviewing the prepared samples. Submission freezes the dataset and enrolls the job in the existing idle scheduler.

Historical test reports and artifacts previously stored under `production-tests` were archived on the original Windows workstation at `C:\Users\Shadow\LM-Studio-production-tests-2026-11-22`. The ignored `production-tests` directory remains available for new runs.

On the paired Windows server, configure LoRA training in OneTrainer and use **Export Training**. Save the JSON under `lora-inbox` in the Coordinator data directory, beside `coordinator.sqlite3`. Use absolute paths for the model and datasets on the server. The runner uses `C:\AI\OneTrainer` by default. Set `SHADOW_ONETRAINER_DIR` if the installation is elsewhere.

Use `lora_import` with the export filename and a request UUID. The imported job is detached. `lora_attach` makes it eligible for idle training. Use `lora_list` or `lora_status` to inspect it, `lora_pause` to hold it across restarts, `lora_start` or `lora_resume` to release the hold, and `lora_detach` to remove it from scheduling. These tools require compatible builds of the client, relay and controller.

From PowerShell, stage the OneTrainer export in the paired server inbox and run the authenticated client command below. It imports the export and attaches the job to the same background queue. Keep the UUID and reuse it if you need to repeat the submission.

```powershell
$requestId = [guid]::NewGuid().ToString()
shadow-client lora-queue hina.json $requestId
```

This submits an export as a new managed job. Standalone OneTrainer processes and their checkpoints are outside this import path.

The controller runs one training process at below normal CPU priority. It checks available RAM, GPU memory and disk space before dispatch, and checks disk space while training and pauses if available RAM stays below 1 GiB for 30 seconds. It gives the process up to 60 seconds to checkpoint and release its resources when a foreground request arrives. It keeps two verified checkpoints, with periodic saves about every five minutes. A forced stop may lose work since the last verified checkpoint. Training logs and the final adapter are stored under `lora/<jobId>` in the Coordinator data directory.

The queue supports explicit, owner-authorized retries as new linked jobs, and verified narration results through job-scoped asset metadata and client-side download/hash verification. If the Coordinator restarts while a job is running, it verifies that tracked child processes have exited, completes any recorded Writer cleanup, preserves the interrupted attempt under `runs/recovered`, and automatically queues a fresh attempt. A still-live child or unverified cleanup keeps dispatch paused. Restart recovery may repeat model calls and republishes only after producing and verifying a new final scene. Windows CI run [42261872495](https://github.com/DRincs-Productions/LM-Studio/actions/runs/42261872495) passed the Coordinator tests, Tauri check and debug build, plus client and relay builds/tests. The Cloudflare Worker and its SQLite-backed Durable Object are active. The enrolled MCP client authenticated to the paired Coordinator 0.1.15 and received its job list through the public relay. End-to-end narration through the configured models and OneDrive is tracked separately.

The Cloudflare bootstrap health endpoint is reachable, but its deployed version has no Durable Object binding and is not the relay implementation in this repository. The repository relay remains fail-closed and requires the authentication and live security gates before an active release.


### Telegram archive review

The idle topic scheduler delegates downloads and persistent media candidate
search to the Python archive engine. Content hashes, perceptual fingerprints
and temporal matching propose direct comparisons for the online reviewer.
The reviewer follows the archive instructions and authorizes individual
removals. The reviewer runs with an isolated OpenCode configuration without
tools or MCP servers. Failed recommendations preserve their pairs and are
recorded separately from attachment failures. The reviewer continues with
other pairs, deferring the topic after three consecutive reviewer failures.
The scheduler requires persisted review coverage and a successful final
synchronization before completing a topic.

When an independently authenticated `telegram_download.session` exists in the
archive workspace, the idle scheduler can download one additional topic while
the current topic is under review. Each download has its own report, and completed
downloads enter the existing serial review queue. Higher priority work stops
both background processes. Without a separate session the scheduler uses the
standard serial flow.

With the current Python archive toolkit, an interrupted attachment gets one
automatic fresh download after its partial checkpoint is cleared. If it still
fails, the toolkit records the unavailable attachment and continues downloading
other files. The scheduler defers review and final sync for the incomplete topic
and moves on. In **Work Queue → Unavailable Telegram files**, **Retry download**
queues a fresh attempt for that attachment when the controller is idle. The
Telegram message is preserved.

The download pass replaces TikTok and Instagram link messages and standalone
videos with social links in their captions. It verifies caption-free
replacements in the same topic before removing the source message. In
**Altre Influencer**, replacements are limited to link messages and keep a
clickable `source` caption. Photo posts, albums, and mixed or unresolved link
messages stay in place. This step does not depend on duplicate review.

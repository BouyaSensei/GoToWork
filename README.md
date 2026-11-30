# GoToWork

**Copilote desktop de recherche d'emploi.** Une application de bureau (Tauri 2, cœur en Rust) qui lit votre CV, le note contre les ATS populaires, détecte le style « AI-slop », recherche des offres compatibles avec votre profil — en respectant strictement votre séniorité — et peut candidater. Propulsé par une IA locale (Ollama, LM Studio, Strata, ou n'importe quel endpoint OpenAI-compatible).

Un seul écran : CV du projet → recherche et candidatures → sources → historique des candidatures, avec le copilote en panneau et les réglages en tiroir. L'interface est en français.

---

## Fonctionnalités

- **Lecture et analyse de CV** (`.pdf` / `.docx` / `.txt` / `.md`) : contacts, sections, compétences, estimation de l'expérience et de la séniorité. Le parseur est déterministe — la porte de séniorité ne dépend pas de l'IA.
- **CV persistant dans le projet** : il est enregistré dans l'état du projet et réutilisé (analyse, recherche, copilote). Il ne quitte la machine que vers l'endpoint IA configuré.
- **Scoring ATS** pour 8 systèmes : Workday, Greenhouse, Lever, iCIMS, SuccessFactors, SmartRecruiters, BambooHR, Taleo. Note agrégée, points faibles, recommandations en français.
- **Détection « AI-slop »** : lexique EN/FR avec sévérités et suggestions de réécriture.
- **Surlignage IA du CV** : les passages signalés sont ancés dans le texte ; une ancre qui n'existe pas est jetée.
- **Sources d'offres configurables** : flux RSS/Atom, API JSON, **API officielle France Travail** (OAuth2). Interrogées en parallèle, dédoublonnées par URL ; une source morte n'interrompt pas la course. Coller des offres reste la voie principale (pas de scraping Indeed/LinkedIn).
- **Filtre géographique** (pays / région) appliqué **avant** le scoring : aucune candidature automatique hors de la zone.
- **Matching sensible à la séniorité** : un CV junior n'est **jamais** éligible à l'auto-candidature sur une offre senior ou lead, quel que soit le mode. Les écarts sont expliqués en français.
- **3 modes** : `basique` (recommandations seules), `hybride` (la course s'arrête et demande votre validation), `total` (candidature des offres éligibles).
- **Copilote** : questions sur la recherche, l'avancée, les candidatures. Il reçoit le CV résumé, l'état de la course active et le nombre de candidatures du projet. L'historique est borné à 20 tours.
- **Profil persistant** (nom, email, téléphone, LinkedIn, portfolio, lettre de motivation) et **historique des candidatures**.

## Organisation

```
rust/
  gotowork-core/   # toute la logique métier, sans Tauri ni interface : testable par cargo test
  gotowork-app/    # application Tauri 2 : service, commandes IPC, événements
  ui/              # React (Vite), une seule surface de travail ; types générés par ts-rs
specs/            # spec, plan, tâches, contrats (spec-kit)
.specify/         # constitution et gabarits
```

- `gotowork-core` ne connaît ni Tauri, ni le réseau réel dans les tests : la logique passe par un trait `Fetch`, bouchonné par les tests.
- Les types exportés (`bindings/`) sont la source du contrat côté interface : ils sont générés, copiés dans `ui/src/bindings`, et l'interface est compilée contre eux.
- L'état est un fichier JSON que l'utilisateur peut ouvrir et sauvegarder : `%APPDATA%/dev.gotowork.app/gotowork-state.json` sous Windows. Les noms de champs restent ceux écrits par la version Electron, lue sans code de migration.

## Construire et exécuter

Il faut : Rust (MSVC), Node, WebView2, et les chemins de Visual Studio Build Tools.

```bash
source scripts/msvc-env.sh          # si MSVC n'est pas déjà dans l'environnement
cd rust/ui && npm install && npm run build
cd ../gotowork-app && ../ui/node_modules/.bin/tauri build
```

L'exécutable est `rust/target/release/gotowork-app.exe` ; les installeurs sont dans `rust/target/release/bundle/`.

## Tests

```bash
cd rust
source ../scripts/msvc-env.sh
cargo test -p gotowork-core                                  # la suite complète, sans réseau
cargo clippy -p gotowork-core -p gotowork-app                # attendue silencieuse
GTW_BASE_URL=http://localhost:8090 GTW_MODEL=<modèle> \
  cargo test -p gotowork-core --features test-util --test live_provider -- --ignored
```

La suite normale est sans réseau et sans interface. Les deux tests `live_provider` sont marqués `ignore` : ils interrogent explicitement un modèle local (santé, liste des modèles, réponse du copilote sur l'état d'une course, relecture IA d'un CV et vérification que chaque surlignage demandé correspond à un vrai offset du texte).

`cargo run -q --release -p gotowork-core --example bench_match` mesure la notation de 40 offres (le critère est < 100 ms).

## La version Electron

La version Electron (TypeScript) est la specification comportementale de ce port : ses 88 tests ont été portés un par un, et chaque module n'est déclaré « porté » que lorsque son test l'a été. Elle est conservée dans l'histoire Git au tag `electron-last`. La suite Rust (160 tests) est la suite de référence ; l'application livrée est celle de `rust/`.

## Limite connue

La source **France Travail** (OAuth2) est implementée et testée avec des réponses bouchonnées ; elle n'a pas été vérifiée avec des credentials réels.

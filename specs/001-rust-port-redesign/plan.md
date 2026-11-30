# Implementation Plan: Reprise — surface de travail unique & portage Rust

**Branch**: `001-rust-port-redesign` | **Date**: 2026-11-30 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from [specs/001-rust-port-redesign/spec.md](./specs/001-rust-port-redesign/spec.md)

## Summary

Transplanter la logique métier de GoToWork dans un crate Rust sans interface (`gotowork-core`), prouvé par `cargo test`, avec la suite de 87 tests TypeScript comme spécification comportementale ; faire tourner l'application sur Tauri 2 en gardant le frontend React, puis le redesigner en **une seule surface de travail** (CV persistant → sources → recherche → résultats → candidatures) avec le chatbot et les réglages en panneaux latéraux. Electron est supprimé après la parité.

L'ordre est imposé par la dépendance : la logique est portée et testée module par module ; l'hôte Tauri expose les mêmes commandes ; l'UI est redesignée au-dessus ; Electron disparaît quand la suite Rust est verte et que l'application Tauri est lancée.

## Technical Context

**Language/Version**: Rust 1.100.0 (`x86_64-pc-windows-msvc`), TypeScript 5.6 pour l'UI, Node ≥ 18 pour la toolchain

**Primary Dependencies**: `serde` + `serde_json`, `reqwest` (rustls), `zip`, `quick-xml`, `pdf-extract`, `regex`, `thiserror`, `ts-rs` (dev, génération des types TS), `tauri` 2 + `@tauri-apps/cli` 2.13, React 18 + Vite 6

**Storage**: JSON local dans le répertoire de données de l'application (`gotowork-state.json`), format conservé depuis la version Electron, écrit via `std::fs` (temp + rename)

**Testing**: `cargo test` (unitaires purs, aucun réseau : `fetch` remplacé par un trait injecté, flux servis par un serveur HTTP local dans les tests d'orchestration) + `npm test` (référence comportementale tant que le TS vit) + `cargo clippy -D warnings`

**Target Platform**: Windows 10/11 x64 (WebView2 runtime présent). Le code cœur est portable ; la livrable est l'installeur Windows.

**Project Type**: desktop app (hôte Tauri + UI web + crate de logique)

**Performance Goals**: 40 offres scorées en < 100 ms ; démarrage de l'application < 1 s ; installeur ≤ 10 Mo (mesuré, contre ~200 Mo pour Electron).

**Constraints**: zéro appel réseau dans les tests ; le CV ne sort de la machine que vers l'endpoint configuré ; gate de séniorité figée (`AUTO_APPLY_MAX_GAP = 1`) ; UI en français, un seul accent, contrastes ≥ 4.5:1, lisible à 900 px.

**Scale/Scope**: ~4 500 lignes TS existantes, ~3 500 lignes Rust attendues, 87 tests portés + ~20 nouveaux (ATS, slop, parser), 4 vues → 1 surface + 2 panneaux.

## Constitution Check

| Principle | Gate | Result |
|---|---|---|
| I. Moteurs déterministes sans IA ni réseau | Les tests Rust n'appellent ni réseau ni modèle ; le provider est injecté par trait | ✅ |
| II. La suite de tests est la spécification | Chaque module est porté avec son test ; la suite Rust atteint ≥ 87 tests | ✅ |
| III. Pas de scraping des sites protégés | Aucune source Indeed/LinkedIn/APEC/WTTJ ; France Travail + RSS + JSON + entrée manuelle | ✅ |
| IV. Garde-fou de séniorité | `SENIORITY_ORDER` + `AUTO_APPLY_MAX_GAP = 1` portés, tests dédiés + explication en français dans l'UI | ✅ |
| V. IA locale uniquement | Client OpenAI-compatible en `reqwest`, sans SDK ; réparation JSON + relance sur complétion vide | ✅ |
| VI. Confidentialité du CV | Le CV part uniquement vers l'endpoint configuré ; store JSON local lisible | ✅ |
| VII. Une seule surface de travail | 1 flux visible + panneaux latéraux, français, un accent, pas de décor | ✅ |

**Gates non passés**: aucun. Pas de Complexity Tracking.

## Project Structure

### Documentation (cette feature)

```text
specs/001-rust-port-redesign/
├── spec.md            # spécification (scénarios, FR-001…FR-022, SC-001…SC-009)
├── plan.md            # ce fichier
├── research.md        # décisions de portage et arbitrations
├── data-model.md      # types du cœur et mapping TS ↔ Rust
├── quickstart.md      # commandes de build/test/lancement mesurées
├── contracts/
│   └── ipc.md         # contrat de commandes (source de vérité)
└── tasks.md           # liste de tâches tracer-bullet, implémentée
```

### Source Code (racine du dépôt)

```text
rust/
├── Cargo.toml                     # workspace
├── gotowork-core/
│   ├── Cargo.toml
│   ├── src/
│   │   ├── lib.rs
│   │   ├── types.rs               # types du domaine (serde + ts-rs)
│   │   ├── hash.rs                # hashString (ids d'offres)
│   │   ├── manual.rs              # parsing des offres collées + détection de séniorité
│   │   ├── matcher.rs             # scoring + gating de séniorité
│   │   ├── location.rs            # filtre géographique
│   │   ├── slop.rs                # détecteur AI-slop EN/FR
│   │   ├── ats.rs                 # 8 scoring ATS
│   │   ├── cv/mod.rs + cv/read.rs # lecture .pdf/.docx/.txt/.md (zip + quick-xml + pdf-extract)
│   │   ├── cv/parse.rs            # extraction des sections, contact, compétences, séniorité
│   │   ├── ai/provider.rs         # client OpenAI-compatible (reqwest) + trait Fetch
│   │   ├── ai/json_repair.rs      # extractJson / repairJson / closeTruncated
│   │   ├── ai/chatbot.rs          # prompt système + historique borné
│   │   ├── cv/ai_review.rs        # prompt + parse/validation du rapport IA
│   │   ├── cv/ai_highlight.rs     # prompt + résolution des ancres en offsets
│   │   ├── search/sources.rs      # RSS/Atom, API JSON, France Travail, entrée manuelle
│   │   ├── search/run_manager.rs  # machine à états des runs
│   │   └── store.rs               # état JSON (providers, profil, CV, sources, historique)
│   └── tests/
│       ├── matcher.rs  sources.rs  run_manager.rs  provider.rs
│       ├── ai_review.rs  ai_highlight.rs  ats.rs  slop.rs
│       ├── cv_parse.rs  store_service.rs  location.rs
├── gotowork-app/                  # hôte Tauri 2 : commandes + chemins + navigateur
│   ├── Cargo.toml, src/main.rs, src/commands.rs, src/lib.rs, tauri.conf.json
src/renderer/                      # frontend React conservé, redesigné (1 surface + 2 panneaux)
├── App.tsx, panels/ (ChatPanel, SettingsPanel), views/(CvPanel, SearchPanel), styles.css
src/shared/                        # contrat, types générés depuis Rust
test/ + package.json              # suite TS de référence, jusqu'à la parité
```

**Structure Decision**: un workspace Cargo de deux crates. `gotowork-core` ne dépend pas de Tauri : il est testable en `cargo test` pur, et son `Fetch` est un trait pour bouchonner les appels réseau. `gotowork-app` est la couche mince qui expose les commandes, résout les chemins de données et ouvre le navigateur. L'UI reste React/Vite : le design se fait en CSS/React.

**Contrat d'interface**: les types Rust (avec `ts-rs`) sont la source de vérité. Un `build.rs` de `gotowork-app` régénère `src/shared/generated/*.ts` depuis les types du cœur ; le TS importé n'est jamais écrit à la main. Une commande `npm run gen:contract` régénère et un test vérifie que le dépôt est à jour (`cargo run -p gotowork-app --bin gen` + diff).

## Phases

1. **Portage du cœur** (module par module, test d'abord) : types → hash/manual → matcher/location → sources (parsing seul, sans réseau) → provider + json_repair → run_manager → store + service → cv/parse + cv/read → ats + slop → ai_review + ai_highlight + chatbot. Chaque module est commité avec son test.
2. **Hôte Tauri** : commandes `cv_get`, `cv_save`, `cv_clear`, `cv_parse`, `cv_ai_review`, `cv_ai_highlight`, `provider_*`, `profile_*`, `source_*`, `search_run`, `search_approve`, `chat_ask`, `chat_reset`, `open_external`. Push de statut par événement Tauri (`search:status`).
3. **Design** : une surface de travail, panneaux latéraux, explication de la gate de séniorité, thème clair/sombre, raccourcis. Vérifié par capture d'écran à chaque étape (SC-003, SC-004, SC-007, SC-008).
4. **Suppression d'Electron** : la suite Rust est la référence, `npm test` est remplacé par `cargo test` dans la CI, `package.json` ne garde que le frontend.

## Decisions (research.md résumé)

- **Tauri 2 stable** : Tauri 3 est en alpha, l'API 2.x est stable et documentée ; `@tauri-apps/cli` 2.13 est installable. Décision : 2.x.
- **`ts-rs` pour le contrat** : une source de vérité unique (FR-022). Le coût est un `build.rs` ; la dérive est impossible.
- **Trait `Fetch`** : le provider et les sources prennent un `Box<dyn Fetch>`, ce qui rend les tests sans réseau possibles et reproduit les bouchons des tests TS.
- **`.docx` lu avec `zip` + `quick-xml`** sur `word/document.xml` : pas d'`mammoth`, pas de dépendance à un runtime JS. **`.pdf` lu avec `pdf-extract`** : extraction de texte simple, suffisante pour les CV.
- **La génération d'ids** (`hashString`) est portée à l'identique (base 36, polynomial 31) : les ids sont comparés dans les tests et stockés dans l'état.
- **Le store JSON conserve le format v1** : la migration est une lecture tolérante, pas un changement de format.
- **Les 8 scoring ATS et le slop revivent dans le cœur** (FR-008, FR-009) : ils existaient avant le retrait du 2026-11-30 (`git show 52a9b81^:src/main/cv/ats.ts`, `.../slop.ts`), leurs tests aussi. Ils sont portés avec leurs tests restaurés, et l'affichage garde la note agrégée.
- **Le CV parser n'avait pas de test TS** : il reçoit des tests écrits en Rust (contact, sections, compétences, années, séniorité, titre, rejet d'extension). C'est une augmentation de la couverture, pas une perte.
- **Le chatbot et les réglages ne sont pas des routes** : ils sont des panneaux. Le flux principal garde le focus, la liste des résultats est le premier élément visible.
- **L'explication de la gate est générée côté cœur** (français), pas côté UI : elle est testée en `cargo test`, identique pour toutes les vues.

## Complexity Tracking

Aucune violation. Deux additions justifiées par la spec : `ts-rs` (contrat sans dérive, FR-022) et les tests du CV parser (couverture manquante, FR-014).

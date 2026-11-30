# Contract: commandes entre l'hôte et l'interface

**Source de vérité** : les types du crate `gotowork-core`, générés en TypeScript par `ts-rs` dans `src/shared/generated/`. Ce fichier liste les noms de commandes et leurs payloads ; il est vérifié par un test de génération (`npm run gen:contract` puis `git diff --exit-code`).

## Types (générés depuis Rust)

`ParsedCV`, `ContactInfo`, `ProviderConfig`, `ProviderHealth`, `ChatMessage`, `JobPosting`, `MatchScore`, `SearchRun`, `LogEntry`, `Application`, `UserProfile`, `JobSourceConfig`, `LocationFilter`, `CvAiReport`, `CvSkillGroup`, `CvHighlight`, `AtsReport`, `AtsSystemReport`, `AtsCheck`, `SlopReport`, `SlopFinding`, `SearchMode`, `SeniorityBand`, `JobSourceKind`, `ApplicationStatus`.

## Commandes

| Commande | Entrée | Sortie | Rôle |
|---|---|---|---|
| `cv_parse` | `{ file_path }` | `ParsedCV` | lire un `.pdf`/`.docx`/`.txt`/`.md` |
| `cv_get` | — | `ParsedCV \| null` | le CV persisté du projet |
| `cv_save` | `{ cv }` | — | persister le CV pour tout le projet |
| `cv_clear` | — | — | éjecter le CV |
| `cv_ai_review` | `{ cv }` | `CvAiOutcome \| null` | lecture recruiter (null si aucun provider activé) |
| `cv_ai_highlight` | `{ cv }` | `CvHighlightOutcome \| null` | ancres de surlignage, offsets résolus |
| `cv_ats` | `{ cv }` | `AtsReport` | score agrégé + points faibles (déterministe, sans IA) |
| `cv_slop` | `{ cv }` | `SlopReport` | détecteur AI-slop EN/FR (déterministe, sans IA) |
| `provider_list` | — | `ProviderConfig[]` | providers configurés |
| `provider_save` | `ProviderConfig` | — | ajouter/remplacer |
| `provider_remove` | `id` | — | retirer |
| `provider_set_active` | `id` | — | activer |
| `provider_health` | `{ provider_id }` | `ProviderHealth` | joignabilité + modèles |
| `provider_active_health` | — | `ProviderHealth \| null` | santé du provider activé |
| `provider_probe_models` | `{ provider }` | `ProviderHealth` | sonder une config non enregistrée |
| `profile_get` | — | `UserProfile` | profil |
| `profile_save` | `{ profile }` | — | enregistrer |
| `source_list` | — | `JobSourceConfig[]` | sources d'offres |
| `source_save` | `{ source }` | — | ajouter/remplacer (refuse France Travail sans identifiants) |
| `source_remove` | `id` | — | retirer |
| `search_run` | `{ mode, query, manual_blob?, cv?, location? }` | `SearchRun` | lancer un run ; le CV par défaut est celui persisté |
| `search_approve` | `{ run_id, job_id, approved }` | — | répondre à la gate d'hybride |
| `chat_ask` | `{ message, context }` | `string` | tour de chatbot contextuel |
| `chat_reset` | — | — | vider l'historique |
| `open_external` | `{ url }` | — | ouvrir dans le navigateur (http/https seulement) |
| `pick_file` | `{ title?, filters? }` | `string \| null` | dialogue de sélection d'un CV |

## Événements

| Événement | Charge | Émetteur |
|---|---|---|
| `search:status` | `SearchRun` (snapshot cloné, `jobs`/`results`/`log` copiés) | l'hôte, à chaque changement de statut du run |

## Garde-fous du contrat

- `search_run` **refuse** de lancer sans CV persisté : `Aucun CV enregistré — chargez-en un dans « Analyse CV »`.
- `search_run` sans aucune source finit en `status: "error"` avec `Aucune source d'offres…`, pas une liste vide.
- Un run ne marque `eligibleForAutoApply` que si le mode le permet **et** l'écart de séniorité ≤ 1 (`basic` : jamais, `hybrid` : score ≥ 0.5, `total` : score ≥ 0.65 et écart = 0).
- Le filtre géographique est appliqué **avant** le scoring.
- Les ids (`job.id`, `run.id`, `application.jobId`) sont produits par `hashString`/UUID côté cœur et ne sont jamais recomposés côté UI.
- Les valeurs textuelles affichées à l'utilisateur (explication de la gate, journal) sont produites côté cœur, en français.

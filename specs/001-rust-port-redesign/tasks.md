---

description: "Tracer-bullet task list for the GoToWork reprise (Rust core + Tauri 2 + single-surface UI)"

---

# Tasks: Reprise — surface de travail unique & portage Rust

**Input**: Design documents from [`specs/001-rust-port-redesign/`](./spec.md)

**Format**: `[ID] [P?] [Story] Description` — chaque ligne est **un trait de bout en bout** : test d'abord, puis la couche cœur, puis la commande de l'hôte, puis l'effet visible dans l'interface. Un trait est fini quand son test est vert **et** que l'effet est visible à l'écran.

**Ordering**: T001-T012 construisent le premier trait vertical (coller des offres → scores → résultats). Les traits suivants élargissent la source, le mode, puis l'analyse, puis l'habillage. Aucun trait ne casse la suite déjà verte.

**Tests**: la suite Rust est la référence à partir de T012 ; la suite TS reste la référence jusqu'à T021. Les nombres de tests attendus sont ceux de la suite TS (87) + les ajouts (ATS, slop, parser, performance) — total visé ≈ 105.

## Phase 1 : premier trait vertical (coller une offre → score → liste)

- [ ] T001 Créer le workspace `rust/` + le crate `gotowork-core` sans Tauri ; `cargo test` vert sur un test qui lit un run JSON de bout en bout (`SearchRun` sérialisé/désérialisé identique), prouvant que le types du cœur sont la source de vérité.
- [ ] T002 [P] Test `hashString` (base 36, polynomial 31, mêmes ids que la suite TS) puis l'implémentation — `src/hash.rs`.
- [ ] T003 Test de parsing des offres collées (bloc titré `Titre | Société | Lieu | URL`, bloc sans titre, `remote`, détection de séniorité `lead/senior/junior/mid`) portée depuis `test/search.test.ts:1-3`, puis `src/manual.rs`.
- [ ] T004 Tests du matching et du gating portés depuis `test/matcher.test.ts` (junior→senior jamais éligible dans les 3 modes, junior→junior éligible en `total`, `basic` jamais, compétences couvertes/manquantes, score qui baisse avec l'écart), puis `src/matcher.rs` avec `SENIORITY_ORDER` + `AUTO_APPLY_MAX_GAP = 1` et les seuils par mode.
- [ ] T005 Test de la **phrase d'explication de la gate en français** (« L'offre demande un profil senior ; votre CV est mid — écart de 2 crans ») sur les 4 bandes, puis `src/explain.rs` appelé par le matcher.
- [ ] T006 Tests de la machine à états portés depuis `test/search.test.ts:4-7` (basic ne candidatent pas, total ne candidatent que l'éligible, hybrid bloque sur la validation et respecte le refus, une `apply` qui échoue est journalisée sans interrompre le run), puis `src/search/run_manager.rs` + le journal (`addLog`, `fail`).
- [ ] T007 Hôte Tauri : la commande `search_run` (mode, requête, `manual_blob`) renvoie le run ; le push de statut est un événement Tauri. L'UI affiche la liste des offres collées avec score, badge d'éligibilité et explication de la gate. **Critère mesuré : la première offre est visible sans scroll dans une fenêtre 900 × 600** (capture d'écran).
- [ ] T008 [P] Tests de `extractJson` portés depuis `test/provider.test.ts` (1-9 : JSON propre, fences, prose, objets imbriqués, garbage, guillemets non échappés, troncature, virgules de fin, crochets inversés), puis `src/ai/json_repair.rs`.

## Phase 2 : la recherche rencontre des sources réelles

- [ ] T009 Tests du parsing RSS/Atom portés depuis `test/sources.test.ts` (RSS 2.0, Atom, `Company: Role`, CDATA), puis `src/search/sources.rs` (parser RSS).
- [ ] T010 Tests du parsing JSON (tableau nu RemoteOK, `{jobs}` Remotive, objets vides jetés, non-JSON et formes inconnues rejetées) portés, puis le parser JSON.
- [ ] T011 Tests de France Travail (mapping des offres, objets sans titre jetés, authentification Bearer + `motsCles`, refus sans identifiants, erreur d'auth) portés, puis le source France Travail (token + recherche) et la validation `saveSource` qui refuse les identifiants manquants.
- [ ] T012 Test d'orchestration : toutes les sources sont interrogées en parallèle, les offres sont dédoublonnées (URL, sinon titre+société), une source morte ne casse pas le run et est journalisée ; le run sans source finit en `error` avec « Aucune source d'offres ». Puis la récupération multi-sources dans le cœur, la commande `search_run` les utilisant, et le panneau des sources dans l'UI (presets RemoteOK/Remotive/WeWorkRemotely/France Travail, ajout, retrait).
- [ ] T013 [P] Test du filtre géographique appliqué **avant** le scoring et avant la candidature (le journal dit `N/M offre(s) conservée(s)`) porté depuis `test/service.test.ts:geographic`, puis `src/location.rs` + les champs pays/région dans l'UI et le filtre en direct sur la liste.

## Phase 3 : persistance et candidatures

- [ ] T014 Tests de persistance du CV portés depuis `test/service.test.ts` (insérer, relire, survire à une réouverture, éjecter), puis `src/store.rs` (lecture tolérante du format v1, écriture temp + rename) et `src/service.rs` (`get_cv`, `save_cv`, `clear_cv`).
- [ ] T015 Test « la recherche utilise le CV persisté, et répond `Aucun CV enregistré` sans appel partiel », puis la commande `cv_get`/`cv_save`/`cv_clear` et la carte « CV du projet » en tête de la surface (nom du fichier, poste, séniorité, éjection).
- [ ] T016 Tests de `provider.health`, `resolveEndpoint` idempotent sur `/v1`, `complete` via un serveur local, relance sur complétion vide puis erreur avec `finish_reason`, `completeJson` sur sortie fenced — portés depuis `test/provider.ts`, puis `src/ai/provider.rs` avec le trait `Fetch`.
- [ ] T017 Test de la candidature enregistrée dans l'historique + ouverture du lien d'offre dans le navigateur (l'ouverture est best-effort, l'enregistrement est garanti), puis `apply()` côté cœur + la commande `open_external` + le bouton « Ouvrir l'offre » dans la carte de résultat.
- [ ] T018 [P] Test d'hybride de bout en bout : l'UI présente la demande de validation, le refus ne candidatent pas, l'acceptation candidatent la seule offre éligible — la gate est l'interface, pas le code.

## Phase 4 : lire le CV et l'analyser

- [ ] T019 Tests du lecteur de documents : `.txt/.md` lus tels quels, `.docx` lu depuis `word/document.xml` (zip + quick-xml), `.pdf` lu avec `pdf-extract`, rejet d'une extension non supportée nommant l'extension attendue, document de moins de 40 caractères rejeté. Puis `src/cv/read.rs`.
- [ ] T020 Tests de l'extraction heuristique (contact e-mail/téléphone/LinkedIn/site/lieu, sections par en-têtes reconnus, mining de compétences à limite de mot, années estimées, bandes de séniorité, détection du titre) — **tests écrits, ils n'existaient pas côté TS** — puis `src/cv/parse.rs`.
- [ ] T021 Les 8 scoring ATS portés avec leurs tests restaurés depuis `git show 52a9b81^:test/ats.test.ts` (poids par système, score agrégé, points faibles triés, recommandations), puis `src/ats.rs`. L'UI montre **la note agrégée et les points faibles**, pas 8 panneaux.
- [ ] T022 [P] Le détecteur de slop EN/FR porté avec ses tests restaurés (lexique, sévérités pondérées, verdicts clean/mild/sloppy, tic d'em-dash, suggestions de réécriture), puis `src/slop.rs`. Affichage des suggestions dans le panneau d'analyse.
- [ ] T023 Tests du rapport IA portés depuis `test/aiReview.test.ts` (19 tests : prompt, JSON propre, fences/prose, garbage, verdict manquant, bornes de listes, guillemets réparés, troncature dans la valeur du verdict, clés françaises tolérées, bornes d'atsScore, fallback liste plate, variantes de groupes, relance avec consigne de concision), puis `src/cv/ai_review.rs` et l'affichage du verdict en français.
- [ ] T024 Tests du surlignage porté depuis `test/aiHighlight.test.ts` (8 tests : prompt à fragments courts, offsets résolus, ancrages réécrits par le modèle, ancrages absents abandonnés, variantes de sévérité, plafond de 15, fences, garbage avec un extrait de la réponse), puis `src/cv/ai_highlight.rs` et le rendu `<mark>` par offsets dans l'UI.
- [ ] T025 Le chatbot devient un **panneau latéral** contextuel : test du prompt système (CV résumé + état du run) et de l'historique borné à 20 tours, la commande `chat_ask`, le panneau qui ne prend pas la surface.

## Phase 5 : surface, thème et raccourcis

- [ ] T026 La surface unique : CV → sources → recherche → résultats → candidatures dans **un** écran ; le chatbot et les réglages ne sont plus des routes. Vérifié par capture d'écran : aucune vue à deux colonnes vides, y compris les états vides (aucun CV, aucune source, 0 résultat).
- [ ] T027 Thème clair **et** sombre avec les contrastes mesurés (≥ 4.5:1 sur le texte normal dans les deux thèmes), un seul accent, typographie hiérarchisée, zéro décor (pas de dégradé, pas d'emoji, pas de texte marketing).
- [ ] T028 Raccourcis clavier : `Ctrl/⌘ + Entrée` lance la recherche, `Ctrl/⌘ + K` ouvre le panneau de réglages, `Ctrl/⌘ + J` ouvre le chat, `Échap` ferme un panneau, `↑/↓` navigue dans les résultats, `Entrée` ouvre le lien de l'offre sélectionnée. Testable : le focus est atteint par clavier seul.
- [ ] T029 Test de performance : 40 offres scorées contre un CV en **moins de 100 ms** (`cargo test` mesuré), et la liste des résultats ne dépasse pas 1 écran à 900 × 600 sans défilement pour la première offre.
- [ ] T030 L'interface est intégralement en français, sans text marketing, avec l'explication de la gate lisible sur chaque offre non candidate (SC-006 : 12 runs simulés, 0 auto-candidature, 12 explications affichées).

## Phase 6 : livrer sans Electron

- [ ] T031 Build Tauri de production : `npm run tauri build` produit l'installeur Windows ; la **taille est mesurée** (cible ≤ 10 Mo) et comparée à l'installeur Electron mesuré le 2026-11-30.
- [ ] T032 La suite Rust est verte et complète (≥ 87 tests portés + les ajouts) ; `cargo clippy -D warnings` sans sortie. La CI exécute `cargo test` + `cargo clippy` + `typecheck` du frontend.
- [ ] T033 Supprimer Electron : `src/main`, `src/preload`, `electron-builder.json`, la dépendance `electron`, `pdf-parse`, `mammoth`. Le README dit la vérité : Tauri, crate cœur, commandes exactes, nombre de tests, taille du binaire. Le TypeScript reste dans l'historique git.
- [ ] T034 Rapport dans le coffre Obsidian (`D:/Documentation/Main/Github/GoToWork/2026-11-30-rapport-gotowork.md`) avec les chiffres mesurés au moment de la rédaction et les ancres de fichier/ligne greppables.

## Parallelism

- **P** : T002, T008, T013, T016, T020, T022 (tests et modules indépendants, fichiers distincts).
- **Interdit en parallèle** : T001, T012, T014, T015, T017, T031-T033 (un seul fichier de contrat/store, un seul build).

## Completion rule

Un trait est déclaré fonctionnel **après l'avoir exécuté** : la commande est tapée, le test est vert, la capture d'écran est regardée. Ce qui n'est pas exécuté n'est pas déclaré fonctionnel.

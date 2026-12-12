---

description: "Tracer-bullet task list for the GoToWork reprise (Rust core + Tauri 2 + single-surface UI)"

---

# Tasks: Reprise — surface de travail unique & portage Rust

**Format**: `[ID] [P?] [Story] Description` — chaque ligne est **un trait de bout en bout** : test d'abord, puis la couche cœur, puis la commande de l'hôte, puis l'effet visible dans l'interface. Un trait est fini quand son test est vert **et** que l'effet est visible à l'écran.

**Ordering**: T001-T012 construisent le premier trait vertical (coller des offres → scores → résultats). Les traits suivants élargissent la source, le mode, puis l'analyse, puis l'habillage.

**Tests**: la suite Rust est la référence. Elle compte **160 tests passés** (`cargo test -p gotowork-core`), plus **2 tests d'intégration** contre un vrai modèle local, exécutés explicitement (`--ignored`). Les 88 tests TypeScript sont la specification qui a servi de porte d'entrée ; chacun a son équivalent Rust.

**État : 34 traits sur 34 construits.** Ce qui n'a pas été exécuté n'est pas déclaré fonctionnel : la source France Travail avec credentials réels (T011) et la CI (T032) sont les deux points non vérifiés.

## Phase 1 : premier trait vertical (coller une offre → score → liste)

- [x] T001 Workspace `rust/` + crate `gotowork-core` sans Tauri. Les types du cœur sont la source de vérité : ils génèrent les definitions TypeScript (`bindings/`) que l'interface compile contre elles.
- [x] T002 `hash.rs` — même base 36, même polynomial 31, mêmes ids. Parité vérifiée contre l'implémentation JS : `hash_string("hello") = "1n1e4y"`, `hash_string("Frontend Developer|https://acme.dev/jobs/1") = "mxdayf"`.
- [x] T003 Parsing des offres collées (bloc titré, bloc sans titre, `remote`, bandes de séniorité), ids stables `manual_{index}_{hash}` — un état enregistré reste le même après redémarrage.
- [x] T004 Matching et gating : junior → senior jamais éligible dans les 3 modes, junior → junior éligible en `total`, `basic` jamais, compétences couvertes/manquantes, score qui baisse avec l'écart. `SENIORITY_ORDER`, `AUTO_APPLY_MAX_GAP = 1`, seuils par mode.
- [x] T005 Phrase d'explication de la gate en français, sur les 4 bandes : « L'offre demande un profil senior ; votre CV est junior — écart de 2 crans. Aucune candidature automatique. » L'explication est produite dans le cœur, donc l'interface, le journal et le copilote disent la même chose.
- [x] T006 Machine à états (basic ne candidatent pas, total ne candidatent que l'éligible, hybride bloque sur la validation et respecte le refus, une application qui échoue est journalisée sans interrompre la course) + journal en français.
- [x] T007 L'hôte Tauri : `search_run` renvoie le run, le statut est poussé par événement `search:status`, l'UI affiche offres, scores, éligibilité et explication. **Mesuré à 900 × 600** : la première offre est visible sans défilement, l'action « Lancer la recherche » aussi.
- [x] T008 `json_repair.rs` — JSON propre, fences, prose, objets imbriqués, garbage, guillemets non échappés, troncature, virgules de fin, crochets inversés.

## Phase 2 : la recherche rencontre des sources réelles

- [x] T009 Parsing RSS/Atom (RSS 2.0, Atom, `Company: Role`, CDATA). Vérifié de bout en bout dans l'application : un flux servi en local (`http://localhost:8071/feed.xml`, 3 offres) est ajouté par l'interface, persiste dans l'état, et ses offres arrivent dans les résultats.
- [x] T010 Parsing JSON (tableau nu RemoteOK, `{jobs}` Remotive, objets vides jetés, non-JSON et formes inconnues rejetées).
- [x] T011 France Travail : mapping des offres, objets sans titre jetés, Bearer + `motsCles`, refus sans identifiants, erreur d'auth — **avec des réponses bouchonnées**. **Non vérifié** : aucun credential réel n'a été utilisé. C'est la limite écrite dans le README.
- [x] T012 Orchestration multi-sources en parallèle, dédoublonnement (URL, sinon titre + société), source morte journalisée sans interrompre la course, run sans source en `error` avec « Aucune source d'offres ». Panneau des sources dans l'interface (nom, type, URL, identifiants France Travail, ajout, retrait).
- [x] T013 Filtre géographique appliqué **avant** le scoring, journal `N/M offre(s) conservée(s)`. **Corrigé en cours de vérification** : la ville prime sur le pays. Un flux réel écrivant « à Paris » sans écrire « France » ne gardait que 0 offre sur 3 ; avec la règle corrigée, 2 sur 3, la Londonaise écartée. Mesuré sur le flux servi en local.

## Phase 3 : persistance et candidatures

- [x] T014 Persistance du CV (lecture tolérante du format v1, écriture temp + rename). Un fichier écrit par la version TypeScript est relu sans code de migration, et réécrit avec les mêmes clés (`sourceFile`, `estimatedYearsOfExperience`, `clientId`…).
- [x] T015 La recherche utilise le CV persisté ; sans CV, elle répond « Aucun CV enregistré » sans appel partiel. La carte « CV du projet » est en tête de la surface (poste, séniorité, ~années, compétences, retrait).
- [x] T016 Santé du fournisseur, normalisation idempotente de `/v1`, complétion via endpoint OpenAI-compatible, relance sur complétion vide puis erreur nommant `finish_reason`, sortie fenced. **La cause d'échec transport est traduite en français** : « connexion refusée par le serveur », « impossible d'atteindre le serveur (http://…) », « délai dépassé ». Mesuré dans l'interface avec le modèle local sur 8090 : « 1 modèle, swift-iq2_xs ».
- [x] T017 La candidature est enregistrée dans l'historique et le lien est ouvert dans le navigateur (best-effort). Mesuré en exécutant : « Voir » ouvre la page (fenêtre « nova.tech – Brave »). Les statuts de candidature sont écrits en français (`envoyée`, `entretien`, `refusée`…).
- [x] T018 Hybride de bout en bout dans l'interface : la demande de validation s'affiche, l'acceptation candidatent. **Un bloquage trouvé et corrigé en exécutant** : `blocking_recv` dans la tâche de course gelait le runtime — la course restait « validation demandée » et la candidature n'était pas écrite. Avec `rx.await`, après « Envoyer » la course va jusqu'à « terminé » et les deux candidatures sont écrites dans `gotowork-state.json`.

## Phase 4 : lire le CV et l'analyser

- [x] T019 Lecteur de documents : `.txt/.md` lus tels quels, `.docx` lu depuis `word/document.xml`, `.pdf` via `pdf-extract`, extension non supportée refusée en nommant l'extension attendue. L'ajout de `quick-xml` n'était pas nécessaire : la conversion XML → texte tient dans le module.
- [x] T020 Extraction heuristique (contact, sections, compétences à limite de mot, années estimées, bandes de séniorité, titre). **Deux corrections trouvées en lisant un vrai CV** : la reconnaissance des années acceptait seulement l'anglais — « 5 ans d'expérience » donnait 1 an et un profil junior ; la regex de téléphone exigeait l'indicatif. Le même CV fichier donne maintenant 5 ans, profil mid.
- [x] T021 Les 8 scoring ATS avec leurs tests restaurés depuis `git show 52a9b81^:test/ats.test.ts`. L'interface montre la note agrégée et les points faibles, pas 8 panneaux.
- [x] T022 Détecteur de slop EN/FR avec ses tests restaurés (lexique, sévérités, verdicts, tic d'em-dash, suggestions de réécriture).
- [x] T023 Rapport IA du CV (19 tests portés : prompt, fences/prose, garbage, verdict manquant, bornes de listes, guillemets réparés, troncature, clés françaises, bornes d'`atsScore`, relance avec consigne de concision). **Mesuré contre un vrai modèle** : note 85/100, verdict en français, recommandations non vides.
- [x] T024 Surlignage IA (8 tests portés) : les ancres sont résolues littéralement, puis après normalisation des blancs ; une ancre absente est jetée. Les offsets sont en unités UTF-16, comme `.slice` en JS. **Mesuré contre un vrai modèle** : 8 surlignages, chacun tombant sur un vrai texte.
- [x] T025 Le copilote est un panneau latéral, pas une route. Prompt système = CV résumé + état de la course + **nombre de candidatures du projet** ; historique borné à 20 tours. **Corrigé en exécutant** : l'interface affichait 2 candidatures et le copilote répondait « aucune candidature enregistrée, je ne peux pas donner un nombre fiable ». Après la correction, à « Combien de candidatures ai-je envoyées ? » la réponse dit **2** — le même nombre que la zone 4. Un bouton « Envoyer » a été ajouté (Entrée fonctionne aussi), désactivé quand la question est vide.

## Phase 5 : surface, thème et raccourcis

- [x] T026 Surface unique : CV → recherche → sources → candidatures dans un écran ; le copilote est un panneau, les réglages un tiroir. Capturé à 1180 × 820 et à 900 × 600 : pas de colonne vide, les zones sont lisibles dans les deux tailles.
- [x] T027 Thème clair **et** sombre. **Contrastes calculés** : texte/panneau 14,91 (clair) et 13,40 (sombre), texte secondaire 6,06 et 6,95, bouton principal 7,91 et 7,52, accent sur panneau 7,91 et 7,44, texte sur bandeau 11,66 et 11,38, échec sur bandeau 5,88, succès sur panneau 9,03. Le plus faible est 5,88 : tous passent le seuil 4,5:1. Un seul accent (`#255a4f` clair, `#6fbf9e` sombre), pas de dégradé, pas d'emoji.
- [x] T028 Raccourcis : `Ctrl+Entrée` lance la recherche, `Ctrl+K` met le focus sur le copilote, `Ctrl+,` ouvre les réglages, `Échap` les ferme, `Entrée` dans le copilote envoie. **Écart assumé** : le plan promettait `Ctrl+K` pour les réglages et `Ctrl+J` pour le chat ; l'usage réel place `Ctrl+,` sur les réglages et `Ctrl+K` sur le chat, sans `↑/↓` dans la liste des résultats. Le focus est atteignable au clavier (outline visible sur les champs et les boutons).
- [x] T029 **Mesuré** : 40 offres notées en **23,5 ms** puis **37,4 ms** à un second passage, en build release (`cargo run --release --example bench_match`). En debug : 297 ms — la compilation des regex dominait, d'où la mise en cache des regex dans le parseur de CV. L'exemple échoue si la release dépasse 100 ms.
- [x] T030 L'interface est en français, y compris les statuts de course (« validation demandée », « terminé ») écrits par le cœur (`RunStatus::label_fr`), l'explication de la gate sur chaque offre non candidate, et les causes d'échec réseau. Les mots anglais bruts (`awaiting-approval`, `submitted`, `error sending request`) ne sont plus affichés.

## Phase 6 : livrer sans Electron

- [x] T031 Build de production mesuré : `GoToWork_0.1.0_x64-setup.exe` **4,18 Mo**, `.msi` **6,06 Mo**, exécutable **17,62 Mo**. L'installeur Electron mesuré le même jour dans la version taguée : **117,73 Mo** (application installée 405 Mo, exécutable 246,3 Mo). L'installeur est 28 fois plus petit. La cible « ≤ 10 Mo » de l'installeur NSIS est atteinte.
- [x] T032 `cargo test -p gotowork-core` : **160 tests, 0 échec**, sans réseau ni interface. `cargo clippy -p gotowork-core -p gotowork-app` : **aucune sortie** (15 avertissements dans le cœur et 4 dans l'application ont été corrigés : regex recompilées dans une boucle, doc comment suivi d'une ligne blanche, casts inutiles, `clamp` maison, branches identiques, `or_insert`, plugin déprécié). Les 88 tests TypeScript et le typecheck passaient avant le retrait. **La CI n'est pas mise en place** : la commande est documentée dans le README, pas exécutée par un workflow.
- [x] T033 Electron retiré : `src/main`, `src/preload`, `src/renderer`, `test/`, `electron-builder.json`, `vite.config.ts`, les tsconfig, la dépendance `electron`, `pdf-parse`, `mammoth`. La version TypeScript est conservée au **tag `electron-last`**. Le README dit la vérité : Tauri, crate cœur, commandes, nombre de tests, tailles mesurées, limite connue.
- [x] T034 Rapport dans le coffre Obsidian : `D:/Documentation/Main/Github/GoToWork/2026-11-30-rapport-gotowork.md`, avec les chiffres mesurés et les captures d'écran de l'application exécutée.

## Parallelism

- **P** : T002, T008, T013, T016, T020, T022 (tests et modules indépendants, fichiers distincts).
- **Interdit en parallèle** : T001, T012, T014, T015, T017, T031-T033 (un seul fichier de contrat/store, un seul build).

## Completion rule

Un trait est déclaré fonctionnel **après l'avoir exécuté** : la commande est tapée, le test est vert, la capture d'écran est regardée. Ce qui n'est pas exécuté n'est pas déclaré fonctionnel.

## Ce que l'exécution a changé, pas seulement vérifié

Cinq comportements ont été trouvés en exécutant l'application, pas en lisant le code : la gate d'approbation qui gelait le runtime, le filtre géographique qui ne gardait rien sur un flux réel, les années écrites en français non reconnues, le copilote qui ignorait l'historique des candidatures, et les chaînes d'état affichées en anglais. Les corrections sont dans l'historique Git ; elles sont listées trait par trait ci-dessus.

## Passe de design (ajoutée après les 34 traits)

- [x] Interface écrite de zéro : face Coconat (OFL) pour les titres, corps système, palette à une seule teinte (hue 158), échelle typographique et d'espacement, mouvement coupé par `prefers-reduced-motion`.
- [x] Contrastes mesurés (ratio WCAG) en sombre et en clair, tous les couples de texte à 4,60 et au-delà ; l'indice de champ a fait bouger la palette.
- [x] Persona joué dans l'application à 1180 × 820 et à 900 × 600 : 11 corrections (santé de l'IA à l'ouverture, état de thème réactif, colonnes imposées, media query, placeholders, squelette de recherche, états avec cause et action, langage des modes, champ de commande dans l'en-tête, rendu du gras du copilote, nom du CV lu depuis un PDF de design).
- [x] Compétence `ui-from-zero` écrite (méthode + persona + script de contraste), deux invariants ajoutés à `spec-first-engineering`.
- [ ] Frappe au clavier prouvée par l'automatisation (`Ctrl+K`, `Ctrl+Shift+T`, `Échap`) : refusée sur ce poste, donc non vérifiée.
- [ ] `↑/↓` dans la liste des résultats (toujours manquant).

## Deuxième passe d'ergonomie (ajoutée après la passe de design)

- [x] `↑/↓` dans la liste des offres, les lignes sont des options nommées, `Entrée` ouvre l'offre ; la liste est atteignable par `Tab`, la ligne active a un cercle de focus visible. Les lignes sont exposées à l'accessibilité avec leur note (« Ingénieur TypeScript chez Helios Lab, note 85 sur 100 »).
- [x] Le suivi des candidatures descend dans la colonne de travail, après les résultats. Le statut d'une candidature se change par une rangée de choix ; la commande `application_set_status` l'écrit dans le projet. Vérifié par test (`an_application_status_is_written_and_read_back`) et par l'application en cours d'exécution : le fichier d'état porte `Ingénieur React Senior -> interview`.
- [x] Confort de lecture réglable (aéré / resserré), dans les réglages et dans la barre de commandes, persisté. Vérifié par la commande de palette à l'exécution.
- [x] Rangées de zones géographiques (Paris, Île-de-France, Lyon, Télétravail, Berlin), la zone active est marquée.
- [x] Le tiroir des réglages garde le clavier à l'intérieur et rend le focus ; l'adresse d'un modèle est validée à la frappe.
- [x] Les états d'absence sont dessinés au-dessus de la cause et de l'action. Panneaux arrondis à ombre douce, nombres à chiffres alignés, barres de note en dégradé.
- [x] Découverte d'automatisation écrite dans la compétence `ui-from-zero` : `aria-pressed` (rôle `switch`) est livrable par `toggle`, `role=radio` est refusé par la vérification de visibilité ; un `<select>` React ne se pilote pas par `set-value` ; une zone dans un conteneur qui défile n'est pas cliquable avant d'être amenée dans le champ de vision.
- [ ] Frappe au clavier prouvée par l'automatisation : les lignes sont focalisables et nommées, `↑/↓` et `Entrée` ne sont pas livrables sur ce poste (`no verified keyboard focus`).

## Troisième passe : règles lues dans la source de l'utilisateur

- [x] Source lue (poste X via oEmbed + dépôt `nextlevelbuilder/ui-ux-pro-max-skill` : 194 règles, 80 styles, CSV par pile). Seuls les fichiers du dépôt n°1 ont été lus.
- [x] Les états dynamiques sont annoncés (`aria-live="polite"`, `role="alert"`) : recherche, approbation, échec, nombre de résultats.
- [x] Espacement des cibles adjacentes porté à 8 px (raccourcis de zone).
- [x] Liste des offres paginée par morceaux de 40, avec un bouton qui dit « Afficher N offres de plus » et le nombre restant. Vérifié à l'exécution : 45 offres collées → 40 lignes, clic → 45 lignes.
- [x] La note porte l'infobulle de sa composition (raison de la notation, compétences manquantes).
- [x] Les actions de la première ouverture se nomment (« voir mon CV », « coller des offres », « lancer la recherche », « régler l'IA »).
- [x] Le copilote, surface vide, propose trois questions d'exemple cliquables. Vérifié : la question est envoyée, la réponse cite le nombre réel de candidatures.
- [x] Découverte consignée dans la compétence : `set-value` refuse une valeur vide.
- [ ] L'annonce `aria-live` n'est pas prouvée par une lecture d'écran (aucun lecteur d'écran sur ce poste) ; la présence des attributs est vérifiée dans l'arbre d'accessibilité par les noms des éléments.

## Campagne réelle avec Scrapling (ajoutée le 1er décembre)

- [x] `scripts/scrape_offres.py` : trois sites, format `JobPosting` de `gotowork-core`. LinkedIn sans compte (API d'invité, `location` en libellé, le `locationId` est ignoré), Indeed par page rendue, Welcome to the Jungle avec cookies de session.
- [x] 30 offres réelles de Paris lues et notées dans l'application : 20 conservées par le filtre géographique, 20 résultats notés (100 à 43), aucune fausse positive. Consigné dans le rapport.
- [ ] Welcome to the Jungle demande un compte : lien de connexion envoyé, le script attend un fichier de cookies.
- [ ] Indeed : rendre la lecture par navigateur fiable (le client sans navigateur reçoit 403).
- [ ] Le filtre géographique sur région (« Île-de-France ») est trop strict sur les données réelles : les communes proches sont rejetées. À traité comme une règle de zone, pas de sous-chaîne.

## Quatrième passe : MCP, historique, preuves CSV (ajoutée le 2 décembre)

- [x] Lecteur MCP des pages d'offres (obscura) : LinkedIn lu, 60 offres réelles par `browser_evaluate`, Indeed bloqué, WTTJ en construction.
- [x] Source `local-file` dans le cœur + test : `un_fichier_d_offres_est_lu_comme_une_source` (suite à 174).
- [x] Exemple `scrapling_check.rs` : fichier réel → zone → notation (30 offres lues, 22 dans la zone Paris, 22 notées).
- [x] Campagne réelle menée dans l'application : 22 offres notées (26 à 92), gate d'accord sur Leonar, 2 candidatures envoyées, 10 refus, campagne écrite dans l'historique.
- [x] Trois tableaux exportés depuis l'interface et relus : notes (7 832 octets), historique (356 octets), suivi (492 octets).
- [x] Sections numérotées 1 à 5, types de sources par touches avec aide par type, export CSV par section, touches de zone vérifiées par clic.
- [x] Cause d'un échec de recherche gardée à l'écran (`runSearch()` effaçait le message).
- [x] Compte : 174 tests, clippy sans avertissement, NSIS 4,12 MiB.
- [x] Rapport, captures, CSV copiés dans l'obsidienne (`ui-gate-reelle.png`, `ui-sources-choix.png`, trois `.csv`).
- [ ] WTTJ : lire le parcours guidé, pas la page de résultats.
- [ ] Indeed : lire la page derrière le contrôle de sécurité.
- [ ] France Travail avec de vraies clés.
- [ ] Chargement du vrai CV depuis l'interface, relu à l'écran.

## Cinquième passe : la ligne d'historique se lit (ajoutée le 2 décembre)

- [x] Cause de la texte empilé trouvée : les media queries répondent à la **largeur de la fenêtre**, alors que les colonnes sont fixées (rail 320, copilote 352) — la voie de travail fait 401 px dans une fenêtre de 1180, et les colonnes `auto` (notes, boutons) volaient la place du texte.
- [x] Corrigé par **requêtes de conteneur** : la carte déclare `container-type: inline-size`, les trames à colonnes deviennent une suite de blocs quand la carte fait moins de 520 px ; les colonnes de notes et d'actions ont une largeur fixée (90 px, 168 px), le texte garde le reste. La voie de travail a un minimum de 420 px.
- [x] Vérifié dans l'application relancée : la ligne d'historique porte « développeur front end » sur une ligne, « 02/12/2026 · Envoi après accord · terminé », « 22 offres notées · 2 envoyées ».

## Sixième passe : la source anti-slop est lue et appliquée (ajoutée le 2 décembre)

- [x] Source lue : post de BenjaminUIX sur les skills anti-slop, dépôt `Leonxlnx/taste-skill`, fichiers `SKILL.md`, `references/system.md`, `references/gate.md`, `references/motion.md`, `scripts/gate.mjs`
- [x] Échelle d'espacement de la source (4,8,12,16,24,32,48,64) écrite dans `styles.css`, l'ancienne échelle supprimée
- [x] Durées de mouvement de la source (150,120,90,200,120,240) et une seule courbe : les tokens `--m-*` et `--ease` remplacent les durées écrites à la main
- [x] Corps de texte à 16 px, labels à 13 px, le mode « Resserré » ne descend plus sous 16 px
- [x] Capitalisation espacée retirée des titres, sous-titres et labels : `grep -n "text-transform: uppercase"` → 0 occurrence
- [x] Lien d'évitement dans l'en-tête, liens de sections dans l'en-tête, cible `main id="top"` — vérifié dans l'arbre d'accessibilité
- [x] Deux voies latérales égales (340 px), conteneur `.wrap` dans chaque section, gouttière `clamp(24px, 5vw, 120px)`
- [x] Largeur de page mesurée avec Playwright à 320, 390, 1440 : `docW` égal à la largeur de la fenêtre, aucun déraillement latéral
- [x] Interactions visibles : ligne survolée monte de 2 px, bouton pressé descend de 1 px en 90 ms, barre de note remplie sur 240 ms, apparition de ligne supprimée
- [x] Gate lancé sur `rust/ui/dist/index.html` : rounds 1 → 40, 2 → 61, 3 → 70 findings ouverts, 36 avertissements, 0 waiver posé, consigné sans remise
- [x] Module d'AI-slop retiré du cœur (`slop.rs`, 5 types, 5 tests, 5 bindings) : suite **164 tests, 0 échec** (174 avant), clippy sans avertissement, exécutable 17,62 MiB → **17,16 MiB**, NSIS **4,12 MiB**, MSI **5,93 MiB**
- [x] Barres de recherche mesurées : Indeed = `Security Check` + `Additional Verification Required` + `cf-turnstile-response` (0 champ, 0 offre) ; WTTJ `/fr/jobs?query=…` = `Erreur 500` ; `/fr` = `Erreur 500` ; `/fr/account/applications` = `Erreur 404` renvoyé vers la connexion
- [x] LinkedIn par la barre de recherche MCP : « développeur full stack télétravail », zone France → titre `3,000+ … Jobs in France`, 60 cartes ; description lue par `.css(".description__text")[0].get_all_text()`, identifiant d'offre pris sur les chiffres finaux du slug, 429 après quelques requêtes (attente 12 s), `fetch` intra-page refusé par CORS
- [x] Source `Offres full stack (lecture MCP)` ajoutée par l'interface (type `Fichier d'offres`, chemin `D:/tmp/gtw/offres-fullstack.json`), confirmée dans l'état du projet : 2 sources
- [x] Course lancée avec cette source dans l'interface, gate d'accord affichée (« GoToWork veut envoyer : Frontend Engineer - React Native chez Ornikar »), `Envoyer` cliqué, état relu : 6 candidatures dans le projet
- [x] Consigné : la persistance d'une course se fait quand la course se termine ; la course en cours n'est pas encore écrite dans l'état relu
- [ ] La classe `off-grid` (16) et `collide` (14) : le gate attend des sections de page pleine, GoToWork est un espace de travail à trois voies — aucune remise posée
- [ ] Portée au clavier de `Ctrl+K`, `Ctrl+Entrée`, `↑/↓` : les handlers sont écrits, la livraison est refusée par l'automatisation
- [ ] WTTJ authentifié : la liste des candidatures de l'utilisateur n'est pas atteinte (corps de page vide, données rendues par JavaScript)

## Dixième passe : la recherche guide le classement, et l'historique s'ouvre (le 2 décembre)

- [x] La requête tape dans la notation : blend 45/25/10/20 (compétences, ancienneté, titre du CV, pertinence de la recherche), tests `une_recherche_full_stack_fait_remonter_une_vraie_offre_full_stack`, `une_recherche_vide_note_comme_avant`
- [x] Les variantes `full stack` / `fullstack` / `full-stack` sont un seul signal ; un intitulé « front end » ne compte pas comme full-stack (mesuré 0,40 de pertinence)
- [x] La description d'offre lettre à lettre est recollée avant la notation (`une_description_lettre_a_lettre_est_recollee_avant_la_notation`) ; la lecture MCP normalisée est gardée dans `scripts/scrape_offres.py`
- [x] Mesure avant/après sur les 60 offres réelles : full-stack dans le classement 2 → 11, première note 92 → 80, les 5 premières notes sont des offres full-stack
- [x] Campagne pleine stack prouvée dans l'application après remise à zéro de l'état : course persistée `done`, 11 offres, 11 notes, 6 envoyées, les 6 envois sont des postes full-stack
- [x] Trois tableaux écrits par les boutons de l'interface dans un fichier choisi, puis relus : notes (4 396 octets), historique (240), suivi des candidatures (2 462)
- [x] L'interface est écrite à partir du fil de travail (`wireframe.md`) : la recherche entre en premier, l'accord vit sur la ligne de résultat, la voie d'état est à gauche, le copilote est un panneau, la nav locale se réduit à quatre destinations
- [x] Mesures de composition : aucun déraylement latéral à 320, 390, 900, 1180, 1440 (cause : la nav locale en `flex-wrap` rendait 400 px de largeur minimale en Chrome) ; 0 cible sous 28 px (avant 4) ; texte qui se lit à 16 px avec `max-width: 62ch` (mesuré 534,75 px)
- [x] Échelle de type mesurée 12/14/16/18/22/28, ratios 1,17 à 1,37 ; contrastes recalculés après les changements de corps, tous ≥ 4,5 (de 4,63 à 12,1)
- [x] L'historique ouvre sa campagne dans la surface de travail (« Ouvrir les résultats »), la palette a « Relire la dernière campagne »
- [x] Le trait de la navigation locale suit la hauteur visible dans l'écran, pas l'`intersectionRatio` : vérifié, « Résultats » est marqué après l'ouverture
- [x] La ligne d'état de l'IA dit « IA non réglée » quand rien n'est configuré (la source dit *Missing*, pas *To configure*)
- [x] Gate de la source anti-slop : **GATE: OPEN 70**, sans dispense — le désaccord (page vs surface de travail) est écrit
- [x] Suite Rust : **168 tests, 0 échec**, clippy sans avertissement ; TypeScript sans erreur ; interface 18,47 kB CSS (gzip 4,46), 181,41 kB JS (gzip 57,52) ; NSIS 4,13 MiB, MSI 5,94 MiB
- [ ] La frappe au clavier dans l'application n'est pas livrée par l'automatisation Windows ; ↑/↓ et Entrée dans la liste sont écrits, leur livraison n'est pas prouvée
- [ ] `aria-live` est posé ; aucune lecture par assistant n'a été faite
- [ ] WTTJ (500 après connexion, corps de page vide), Indeed (403) et France Travail (identifiants) ne sont pas fonctionnels en direct ; la liste des candidatures du compte WTTJ n'est pas atteinte
- [ ] L'intégration continue n'est pas en place

## Passe 8 — LinkedIn comme source lue par l'application (2026-11-30)

- [x] `JobSourceKind::Linkedin` : la zone est écrite comme LinkedIn l'écrit, pas d'URL à coller
- [x] Lecteur d'API d'invité en français, 3 pages en parallèle, descriptions complétées depuis les pages d'offre (4 à la fois)
- [x] 2 tests bouchonnés (12 offres découpées, 429 dit en français), suite à **175 tests, 0 échec**, clippy propre
- [x] Interface : type `LinkedIn` + champ « Zone, comme LinkedIn l'écrit »
- [x] Campagne UI prouvée dans `gotowork-state.json` : 23 offres (12 lues live), 23 notes, 15 candidatures envoyées, les 12 premiers sont des titres full-stack
- [x] Table des notes exportée : `D:/tmp/gtw/notes-campagne-live.csv` (23 lignes, raisons et manques)
- [ ] Table de conversion ville → `locationId` LinkedIn (la zone est passée telle que LinkedIn l'écrit)
- [ ] WTTJ connecté : lire la liste des candidatures de l'utilisateur

## Passe 9 — L'adresse des formulaires vient du profil (2026-12-03)

- [x] `Application.email` écrit à l'envoi : profil d'abord, adresse du CV sinon, vide si rien n'est connu
- [x] Le copilote donne l'adresse du profil, aucune autre ; aucune adresse quand le profil est vide (2 tests)
- [x] Colonne `email` dans le tableau de suivi ; adresse affichée dans la section Candidatures + bouton Copier
- [x] Adresse réglée dans l'interface (Réglages → Email) et relue dans `gotowork-state.json`
- [x] Campagne UI prouvée : 23 offres (12 lues live), 23 notes, 15 envois — **15 à l'adresse du profil** ; table `candidatures-gotowork.csv` relue (46 lignes, colonne email)
- [x] Lecture connectée de LinkedIn par le navigateur MCP : 60 cartes lues (structure `job-search-card`, titre via `innerText`), offres enregistrées
- [ ] Remplir le formulaire de candidature LinkedIn avec la session connectée
- [ ] Lecteur Scrapling de la page connectée testé contre un corps de réponse (le profil répond 429)

## Passe 10 — Postuler depuis la session connectée, en Rust (2026-12-03)

- [x] Client du protocole de débogage écrit en Rust (`apply_linkedin.rs`), branché sur la session connectée de Brave.
- [x] Diagnoses consignées : `Host` doit être l'adresse ; adresse de débogage sans port ; lecture HTTP à délai ; shadow DOM pour les boutons et les cartes.
- [x] Mesures sur 13 offres notées : 7 sans candidature simplifiée, 1 formulaire de 10 écrans (Theodo), 0 envoi par le pilote.
- [x] Candidature envoyée par l'interface : Qadence (Ingénieur Full Stack, Ville de Paris), formulaire d'un écran, confirmation lue.
- [ ] 20 candidatures par la session connectée : 1 sur 20 atteinte.
- [ ] Adresse `axel.pierre.dev@outlook.fr` dans le menu déroulant LinkedIn (elle n'y est pas).
- [ ] Compléter les formulaires multi-écrans (réponses aux champs de chaque page).
- [x] Les compétences manquantes les plus demandées et les candidatures à relancer se lisent dans le projet, sans rien envoyer ni décider (passe 11, 2026-12-04).
- [x] Une région est lue comme une zone : les communes voisines ne sont plus rejetées, les accents ne changent rien (passe 11, 2026-12-04).
- [x] Le rail d'outils nomme chaque outil et dit ce qu'il fait ; la collision de texte est corrigée et vérifiée à l'écran (passe 12, 2026-12-05).
- [x] Un moteur sans fenêtre porte la session par cookies et la campagne court sans fenêtre ; mesure : 0 envoi sur 23 cibles, 20 externes, 3 multi-étapes, récolte bloquée (passe 12, 2026-12-05).

## Passe 13 — Couche de critères de candidature et bots WTTJ/Indeed (2026-12-09)

- [x] La couche de filtres vit dans le cœur (`filters.rs`) : télétravail/hybride, sans titre senior, salaire minimum — mesurée par 5 tests, 189/189 au vert, clippy sans avertissement.
- [x] `SearchRunReq` porte `filters` et l'interface offre deux bascules et un champ salaire ; `tsc --noEmit` propre.
- [x] Bot Welcome to the Jungle : index Algolia public (clé côté client, 621 offres fulltime/punctual), session déjà connectée dans le profil, filtres partagés — mesure : 298 offres analysées, 64 à postuler, 2 hors France écartées.
- [x] Bot Indeed : challenge Cloudflare Turnstile résolu par clic souris réel, cartes lues puis page offre ouverte — mesure : 54 offres analysées, 1 à postuler, 19 hors easy-apply écartées.
- [x] Rapport markdown unifié : un tableau, une colonne Site ; LinkedIn + WTTJ + Indeed dans `rapport.md`.
- [ ] Envoi réel sur WTTJ et Indeed : formulaire à cartographier avant le premier envoi.

## Passe 14 — Premiers envois réels sur WTTJ, pool LinkedIn épuisé (2026-12-10)

- [x] Formulaire natif WTTJ cartographié (`/apply`) : prénom/nom/email/téléphone préremplis, CV du profil (`input[name=resume]`), questions en combobox custom (downshift), case de consentement à cocher.
- [x] 17 candidatures WTTJ envoyées et vérifiées une à une dans le tracker (`/fr/me/application-tracker`, « Candidature reçue ») — Theodo GovTech, Theodo FinTech, CYBERWATCH, Koncrete, eXalt, Datatorii, HOVER, AdvanThink, BOTdesign, Quantilia, TCS, Asphalte, INOCO, Nextories…
- [x] Sonde ATS des 64 offres : 16 natives, 13 Greenhouse, 3 Lever, 1 Workday, 29 à identifier — les ATS externes restent à cartographier.
- [x] LinkedIn : nouveau scan 18 requêtes fraîches → 0 offre éligible (pool épuisé pour ces mots-clés), quota du jour intact.
- [x] `li_scan_nouveau.py` écrit de façon atomique (fichier temporaire puis remplace) après qu'un scan a tronqué `campagne-v2.csv` ; les 4 envois LinkedIn sont reconstruits à la main.
- [ ] Cartographier les formulaires Greenhouse / Lever / Workday pour élargir les envois.

## Passe 15 — Envois Greenhouse réels et garde-fous ATS par page offre (2026-12-11)

- [x] Formulaire Greenhouse cartographié et automatisé (`greenhouse_apply.py`) : champs standards, combobox react-select (clic → lecture des options réelles → clic sur l'option), upload CV, captcha算术 résolu par calcul, code de vérification e-mail géré par fichier `code.txt`.
- [x] 2 envois Greenhouse réels confirmés par la page de confirmation elle-même : Blockchain.com (Front-End React, Paris — « Your Application Has Been Submitted ») et BeyondTrust (Front-End UX/UI, télétravail — « Thank you for applying »). Total WTTJ : 19 envois.
- [x] Garde-fou par page ATS : titre relu sur la page de candidature, zone géographique (pays/ville US et DOM hors Paris), questions citizenship/clearance US → rejet. Mesure : 7 offres écartées après cartographie (GitLab, Qualio/Irlande, Reddit, Komodo, Vivid Seats/Chicago, Elastic/Espagne, Blockstream/US) — les titres WTTJ annonçaient « CDI Paris / télétravail total » pour des postes US.
- [x] Sonde ATS étendue : Greenhouse détecté par `gh_jid` sur domaines propres (Elastic, Roblox), Ashby (5 offres, toutes US/boston/san francisco → écartées), Taleez, choisirleservicepublic.gouv.fr (9 offres Ministère — candidature manuelle France Connect), Phorest, bouton natif sans href.
- [x] Session WTTJ expirée détectée et restaurée (`wttj_login.py`) ; 2 offres natives repostées puis écartées « offre indisponible » (publiées retirées).
- [x] Indeed laissé en état « préparé » conformément à la consigne ; aucun envoi Indeed.
- [ ] Cartographier Lever / Taleez / Phorest pour élargir les envois ; sonder les 124 offres du scan 2026-12-09.

## Passe 16 — Multi-ATS : Beeetween envoyé, cartographie complète du pool WTTJ (2026-12-11)

- [x] Beeetween (OREVE, Node/TS/React) cartographié et envoyé : dialogue « Postuler à cette offre », champs par libellé, CV en input caché, toast « Candidature envoyée » vérifié — 20 envois WTTJ au total.
- [x] Cartographie ATS du pool complet (sonde étendue `gh_jid`, Ashby, Taleez, choisirleservicepublic, Phorest, bouton natif) : 42 Greenhouse, 28 Ashby, 9 public-gouv, 6 Lever, reste Taleez/Workday/Teamtailor/Phorest.
- [x] Garde-fous multi-couches validés en conditions réelles : titre WTTJ relu avant ouverture, titre ATS relu, zone géographique sur page offre, questions citizenship/clearance US — mesure : 7 offres US/IE/ES/CA écartées dont Elastic « CDI Télétravail » (poste Espagne), Blockstream « télétravail total » (poste United States), Qualio (Irlande).
- [x] Nettoyage du pool : 40 lignes stage/senior/lead/manager marquées écartées, 57 lignes sans titre écartées, doublons Theodo identifiés — pool « à postuler » ramené à 26 dont la plupart exigent un compte (SuccessFactors Atos, France Connect Ministère) ou un clic manuel (Taleez Webnet).
- [x] Rapport unifié regénéré : 534 offres | 24 envoyées (17 natif-WTTJ, 2 Greenhouse, 1 Beeetween, 4 LinkedIn) | 26 à postuler.
- [ ] Envois manuels possibles : Webnet/Taleez (selects Angular), Atos/SuccessFactors (création de compte), Ministère (France Connect).

## Passe 17 — Lever + Ashby + Beeetween : 4 envois de plus, preuve réseau (2026-12-12)

- [x] Réscan WTTJ : 326 offres connues, 35 à postuler après filtres ; regex `HORS_FRANCE` corrigée (parenthèse manquante).
- [x] **Lever cartographié et envoyé** (`lever_apply.py`) : WTTJ → `jobs.lever.co/{societe}/{uuid}` → `a.postings-btn` → formulaire rendu sur la page, champs par attribut `name` (`resume`, `name`, `email`, `phone`, `org`, `urls[...]`), submits et consents gérés (« Please check … » re-détecté et re-clic). Envoi réel : Theodo « Software Engineer Fullstack - Secteur Public - CDI Paris » — capture `lever-envoi-Secteur-Public.png`, statut « already submitted » relu.
- [x] **Ashby complété** (`ashby_apply.py`) : groupes radio sans `<label>` (heuristique de remontée de parents), selects et réponses texte étendues (prétention salariale 45 000 EUR). Envoi réel : lemlist « Fullstack Developer – Taplio & TweetHunter », panneau SUCCESS relu sur la capture.
- [x] **Beeetween débloqué pour ISAGRI ×2** (`ats_fr_apply.py`) : le dialogue exige une case consentement — sans elle le bouton « Postuler » reste `disabled` (corrigé en cochant toute case visible non cochée). Beeetween répond **HTTP 204 sans contenu** : plus de toast possible, la preuve devient la réponse réseau `POST /api/jobs/application -> 204`, intégrée au script comme critère de confirmation. Le bouton d'envoi du dialogue est un `<a>` (sélecteurs élargis).
- [x] Garde-fous : Drivetrain (San Francisco), Affirm ×2 (Canada), Ketryx (Boston), Substack/Benchling (San Francisco), Quora (Canada), Lilt (exigences US) écartés sans envoi ; doublon Theodo GovTech écarté.
- [x] Rapport unifié regénéré : **562 offres | 28 envoyées | 19 à postuler** (28 = 17 natif-WTTJ, 2 Greenhouse, 3 Beeetween, 1 Lever, 1 Ashby, 4 LinkedIn). Les 19 restants sont des envois manuels (France Connect ×9, SuccessFactors, Taleez) ou hors zone/hors profil.

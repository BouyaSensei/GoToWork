# Feature Specification: Reprise — surface de travail unique & portage Rust

**Feature Branch**: `001-rust-port-redesign`

**Created**: 2026-11-30

**Status**: Draft

**Input**: User description: « Reprise complète de GoToWork : design, fonctionnalités, portage en Rust, avec la discipline spec-kit. Carte blanche : décide, tranche, note tes décisions. Objectif : un résultat cohérent et 100 % fonctionnel, simple et ergonomique. »

## Why this feature

GoToWork fonctionne (87 tests verts) mais son interface est **4 vues égales** : l'utilisateur doit comprendre l'outil avant de l'utiliser, et les résultats arrivent après la configuration. La logique métier tourne dans Node, ce qui impose Electron (~200 Mo d'installeur) et un runtime dans l'application.

Cette reprise fait deux choses, dans cet ordre :

1. **Porter la logique métier en Rust** dans un crate sans interface graphique, testable sans fenêtre ni réseau, avec la suite de tests TypeScript comme spécification comportementale.
2. **Redessiner l'interface** en une seule surface de travail orientée résultats, avec l'explication de la gate de séniorité en français.

Le portage est la condition de la seconde : une logique qui tient dans un binaire de quelques mégaolets rend l'application rapide à lancer et petite à distribuer.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Comprendre et agir sur les résultats d'un seul écran (Priority: P1)

L'utilisateur ouvre l'application. Son CV est déjà là (persisté), ses sources aussi. Il tape une requête, optionnellement un pays et une région, lance la recherche, et voit **immédiatement** la liste des offres triée par affinité : le badge d'éligibilité (auto-candidature possible / présentation seulement / exclue), le score, les compétences couvertes et manquantes, et **une phrase en français qui explique pourquoi une offre n'est pas candidate**. Il ouvre le lien d'une offre dans son navigateur.

**Why this priority**: c'est la raison d'exister de l'outil. Sans cette lisibilité, l'utilisateur ne peut pas faire confiance aux scores, et un CV junior candidatera sur des offres senior — le problème que l'outil est censé résoudre.

**Independent Test**: l'application démarre, on colle 2 offres (une mid, une senior) dans la zone d'entrée collée, on lance en mode `basic`. La liste affiche les 2 offres, la senior porte l'explication de séniorité, aucune candidature n'est envoyée.

**Acceptance Scenarios**:

1. **Given** un CV mid persisté et 2 offres collées (mid, senior), **When** la recherche est lancée en mode `basic`, **Then** les 2 offres sont listées par score décroissant, la senior est marquée « non candidate » avec la phrase « L'offre demande un profil senior ; votre CV est mid — écart de 2 crans », et 0 candidature est envoyée.
2. **Given** la même configuration en mode `total`, **Then** seule la mid est candidatisée, la journal le dit, et le lien de la mid s'ouvre dans le navigateur.
3. **Given** une fenêtre de 900 × 600 px, **When** l'utilisateur lance une recherche, **Then** le premier résultat et son explication sont visibles sans défilement.

---

### User Story 2 - Le CV et les sources restent d'un lancement à l'autre (Priority: P2)

L'utilisateur insère son CV une fois. Il est persisté dans l'état du projet et utilisé par toutes les vues (analyse, recherche, chat) jusqu'à ce qu'il l'éjecte. Les sources d'offres (RSS/Atom, API JSON, France Travail) sont configurées une fois et réutilisées à chaque recherche. Le CV ne quitte la machine que vers l'endpoint IA configuré.

**Why this priority**: sans persistance, chaque recherche demande de recharger le CV, et le matching dépend d'un fichier que l'utilisateur ne voit pas.

**Independent Test**: insérer un CV, redémarrer l'application, lancer une recherche sans recharger de fichier : le run utilise le CV persisté. Retirer une source la rend absente de la recherche suivante.

**Acceptance Scenarios**:

1. **Given** un CV inservé, **When** l'application est fermée puis rouverte, **Then** le CV est chargé et la recherche fonctionne sans nouvelle sélection de fichier.
2. **Given** une source France Travail sans identifiants, **When** on l'enregistre, **Then** l'enregistrement est refusé avec la raison (« client ID et le secret sont requis »).
3. **Given** une source morte (port fermé) et des offres collées, **When** on lance la recherche, **Then** le run aboutit avec les offres collées et le journal signale la source indisponible.

---

### User Story 3 - L'automatisation s'arrête où l'utilisateur l'a décidé (Priority: P3)

Trois modes : `basic` (recommandations seules), `hybrid` (chaque offre éligible est présentée, l'utilisateur valide, puis candidature), `total` (candidature automatique de toute offre éligible). Dans tous les modes, l'écart de séniorité de plus d'un cran interdit la candidature.

**Why this priority**: c'est le comportement qui distingue l'outil d'un envoi de CV en masse.

**Independent Test**: sur un feed de 2 offres (mid, senior) avec un CV mid : `basic` → 0 candidature ; `hybrid` → 1 demande de validation pour la mid, la senior n'est pas présentée ; `total` → la mid est candidatisée, la senior non.

**Acceptance Scenarios**:

1. **Given** un run `hybrid` en attente de validation, **When** l'utilisateur refuse, **Then** aucune candidature est envoyée et le run passe à l'offre suivante.
2. **Given** un CV junior et une offre lead, **Then** l'offre n'est jamais éligible à l'auto-candidature, dans aucun mode.

---

### User Story 4 - Lire son CV avec l'IA locale, avec le détail anchored (Priority: P4)

L'utilisateur lance l'analyse de son CV : verdict de recruteur en français, lisibilité ATS, poste lu, seniorité lue, compétences groupées, points forts / à améliorer / recommandations. Un bouton « détail avancé » affiche le CV avec les passages critiqués surlignés (rouge = bloque, orange = amélioration), chaque surlignage étant ancré sur un passage réel du CV.

**Why this priority**: c'est la valeur ajoutée de l'IA, mais elle n'est utile que si les scénarios 1-3 fonctionnent ; elle dégrade proprement (aucun provider → la section est absente).

**Independent Test**: avec un provider bouchonné renvoyant un JSON coupé au milieu, l'analyse répond quand même (réparation) et propose une nouvelle réponse plus courte; avec un provider hors connexion, la section n'apparaît pas.

**Acceptance Scenarios**:

1. **Given** un provider configuré et joignable, **When** l'analyse est lancée, **Then** le verdict est affiché en français, sans texte inventé.
2. **Given** une réponse JSON tronquée au milieu d'une valeur, **When** elle est réparée, **Then** le verdict est conservé et les listes sont tronquées proprement.
3. **Given** un ancrage qui n'existe pas dans le CV, **When** le surlignage est calculé, **Then** l'ancrage est abandonné (aucune hallucination rendue).
4. **Given** aucun provider activé, **When** l'analyse est lancée, **Then** rien n'est demandé au réseau et la section IA reste absente.

---

### User Story 5 - Poser des questions sans quitter la surface (Priority: P5)

Le chatbot est un panneau latéral contextuel (CV résumé, état de la recherche en cours). Il répond en français, ne fabrique pas de résultats d'offres.

**Why this priority**: utile, mais secondaire : il n'ajoute de valeur qu'après le flux principal.

**Independent Test**: ouvrir le panneau, demander « où en est ma recherche ? » avec un run en cours : la réponse cite l'état réel du run. Fermer le panneau laisse la surface intacte.

**Acceptance Scenarios**:

1. **Given** un run en `awaiting-approval`, **When** l'utilisateur demande l'état, **Then** la réponse dit quelle offre attend sa validation.
2. **Given** une conversation de plus de 20 tours, **Then** l'historique envoyé au modèle reste borné à 20 tours.

---

### User Story 6 - Régler l'outil dans un panneau, pas dans une route (Priority: P6)

Les réglages (providers IA, modèles, sources, profil) vivent dans un panneau latéral. Tester une connexion, lister les modèles servis, activer un provider.

**Why this priority**: nécessaire, mais ce n'est pas le flux de travail quotidien.

**Acceptance Scenarios**:

1. **Given** un provider désactivé, **When** on teste sa connexion, **Then** le résultat est rouge et la raison est lue.
2. **Given** un endpoint joignable, **When** on demande la liste des modèles, **Then** ils sont listés et sélectionnables.

---

### Edge Cases

- **Aucun CV persisté** : la recherche répond « Aucun CV enregistré — chargez-en un », sans appel partiel.
- **Aucune source** : le run se termine en état `error` avec le message « Aucune source d'offres… », pas une liste vide.
- **Une source meurt en cours de récupération** : les autres sources sont conservées, le journal note la source indisponible.
- **Flux avec objets vides** (RemoteOK renvoie `{ tags: [] }`) : l'objet est jeté, le run continue.
- **Titres au format `Company: Role` / CDATA** dans un flux RSS : la société est récupérée, le titre est dé-wrappé.
- **Filtre géographique** : appliqué **avant** le scoring, donc une candidature automatique ne sort jamais de la zone demandée ; le journal dit `N/M offre(s) conservée(s)`.
- **Modèle qui renvoie une complétion vide** : 2 relances, puis l'erreur avec le `finish_reason`.
- **Réponse non-JSON d'une API d'offres** : la source est signalée morte, la source n'est pas supprimée de la configuration.
- **CV de moins de 40 caractères lisibles** : erreur « document vide », pas de pseudo-analyse.
- **Fichier non pris en charge** (.rtf, .doc) : erreur nommant l'extension attendue.
- **Aucun provider** : aucune demande réseau, aucune section IA, l'application reste utilisable.
- **Texte long** : la liste des résultats reste défilable, le panneau latéral ne pousse pas la liste hors de l'écran.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: Le système MUST persister le CV du projet (insérer / lire / éjecter) et l'utiliser par défaut pour toute recherche.
- **FR-002**: Le système MUST gérer des sources d'offres configurables et persistées : RSS/Atom, API JSON (Array ou `{jobs}`), France Travail (OAuth2 client-credentials), plus l'entrée manuelle collée.
- **FR-003**: Le système MUST interroger toutes les sources en parallèle, dédoublonner les offres (URL, sinon titre+société), et ne jamais interrompre un run parce qu'une source est morte.
- **FR-004**: Le système MUST appliquer le filtre géographique (pays / région) avant le scoring et avant toute candidature.
- **FR-005**: Le système MUST scorer une offre avec les trois signaux existants (compétences 55 %, séniorité 30 %, affinité de titre 15 %) et arrondir à 3 décimales.
- **FR-006**: Le système MUST marquer une offre éligible à l'auto-candidature selon le mode **et** l'écart de séniorité : `basic` jamais, `hybrid` score ≥ 0.5 et écart ≤ 1, `total` score ≥ 0.65 et écart = 0.
- **FR-007**: Le système MUST refuser l'auto-candidature sur tout écart de séniorité > 1, dans tous les modes, et exposer la raison en français.
- **FR-008**: Le système MUST suivre les 8 scoring ATS (Workday, Greenhouse, Lever, iCIMS, SuccessFactors, SmartRecruiters, BambooHR, Taleo) avec un score agrégé, les points faibles et des recommandations actionnables — la spec 001 réintroduit ce moteur, retiré de l'interface le 2026-11-30, dans la couche cœur et dans les tests.
- **FR-009**: Le système MUST détecter le style « AI-slop » d'un texte de CV avec un lexique EN/FR, des sévérités et des suggestions de réécriture.
- **FR-010**: Le système MUST parler aux providers OpenAI-compatible sans SDK (`/chat/completions`, `/models`), avec timeout, relance sur complétion vide, et réparation des réponses JSON.
- **FR-011**: Le système MUST analyser un CV par IA (verdict, ATS, poste, seniorité, compétences groupées) et produire des ancres de surlignage résolues sur des offsets réels du texte.
- **FR-012**: Le système MUST tenir un chatbot contextuel à historique borné (20 tours).
- **FR-013**: Le système MUST enregister chaque candidature dans l'historique du projet, et ouvrir le lien d'offre dans le navigateur de l'utilisateur.
- **FR-014**: Le système MUST lire un CV depuis `.pdf`, `.docx`, `.txt`, `.md` et rejeter les autres extensions avec une erreur nommant l'extension attendue.
- **FR-015**: L'interface MUST être en français, avec une seule surface de travail (CV → sources → recherche → résultats → candidatures), le chatbot et les réglages en panneaux latéraux.
- **FR-016**: L'interface MUST afficher, pour chaque offre non candidate, la phrase d'explication de la gate de séniorité en français.
- **FR-017**: L'interface MUST fonctionner en thème clair et sombre avec des contrastes vérifiés (texte normal ≥ 4.5:1, texte petit ≥ 4.5:1), un seul accent, une densité compacte, des raccourcis clavier pour les actions principales, et aucune décoration « AI-slop ».
- **FR-018**: Le système MUST rester fonctionnel sans IA : tout ce qui ne demande pas de complétion (parsing, scoring, sources, filtrage, runs, candidatures) fonctionne provider coupé.
- **FR-019**: La logique métier MUST vivre dans un crate Rust sans dépendance à Tauri, et être prouvée par `cargo test` sans réseau ni fenêtre.
- **FR-020**: La suite Rust MUST reproduire le comportement des 87 tests TypeScript, un module à la fois, avec le même nombre d'assertions par comportement ; les tests Rust deviennent la référence à la fin du portage.
- **FR-021**: L'application MUST être produite par Tauri 2 (stable), avec le frontend React/Vite conservé ; Electron est supprimé après la parité prouvée.
- **FR-022**: Le contrat d'interface (types + canaux) MUST avoir une source de vérité unique partagée par l'hôte et l'UI, sans dérive.

### Key Entities

- **CV persisté** (`ParsedCV`) : texte normalisé, contact, sections, compétences, séniorité estimée, années estimées, poste détecté, fichier source.
- **Source d'offres** (`JobSourceConfig`) : label, URL (vide pour France Travail), format (`rss` | `json` | `france-travail`), identifiants OAuth2.
- **Offre** (`JobPosting`) : titre, société, lieu, remote, séniorité requise, URL, source, description.
- **Score d'affinité** (`MatchScore`) : score, bande effective, compétences couvertes/manquantes, raisons, éligibilité.
- **Run de recherche** (`SearchRun`) : mode, requête, statut, offres trouvées, scores, candidatures, journal, validation en attente.
- **Provider** (`ProviderConfig`) : base URL, modèle, clé, activation, santé (joignabilité, modèles, latence).
- **Candidature** (`Application`) : offre, statut, horodatage.
- **Score ATS** (`AtsReport`) : score agrégé, score par système, points faibles, recommandations.
- **Slop** (`SlopReport`) : occurrences, sévérités, suggestions de réécriture.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo test` passe avec **≥ 87 tests verts**, sans réseau ni fenêtre, en moins de 10 s.
- **SC-002**: l'installeur produit par Tauri est **≤ 10 Mo**, contre l'installeur Electron mesuré le 2026-11-30 (~200 Mo) ; les deux chiffres sont mesurés, pas estimés.
- **SC-003**: la page des résultats est lisible dans une fenêtre de **900 × 600 px**, et la première offre + son explication sont visibles **sans défilement** après une recherche.
- **SC-004**: **aucune** vue n'a deux colonnes vides simultanément (vérifié par capture d'écran de chaque état vide).
- **SC-005**: 40 offres scorées contre un CV en **moins de 100 ms** en `cargo test` (mesuré par un test de performance).
- **SC-006**: sur un panel de 12 runs simulés avec un CV junior contre des offres senior/lead, **0** auto-candidature est envoyée, et **12/12** explications sont affichées.
- **SC-007**: les contrastes texte/fond du thème clair **et** du thème sombre mesurés ≥ 4.5:1 pour le texte normal, avec un seul accent.
- **SC-008**: le flux complet (insérer CV → coller 2 offres → lancer en `total`) demande **≤ 3 interactions** de clavier et **0** saisie de texte superflue.
- **SC-009**: `npm run typecheck` + `npm test` restent verts à chaque commit tant que le TypeScript vit ; `cargo clippy` sans warning à chaque commit du portage.

## Assumptions

- L'utilisateur a Node pour le développement, et un toolchain MSVC (la machine est vérifiée : `rustc 1.100.0 x86_64-pc-windows-msvc`, VS Build Tools 2022, Windows SDK 10.0.22621, runtime WebView2 présent).
- L'IA locale est hors du périmètre de la suite de tests : les providers sont bouchonnés.
- Les sites protégés (Indeed, LinkedIn, APEC, WTTJ) ne sont pas source d'offres ; ce n'est pas une régression, c'est un choix assumé et documenté.
- Le portage ne change **aucun** comportement d'interface : il ne fait pas disparaître de test, et la suite TypeScript reste la référence jusqu'à la parité.
- L'interface reste React/Vite : le design se fait en CSS/React, pas en Rust.
- Le store JSON reste le format de persistance, lisible par l'utilisateur ; les états existants produits par la version Electron sont lus sans cassure.

## Out of scope

- Le scraping des sites protégés, l'automatisation de formulaire (Remplir les champs des sites d'offres), la génération de lettre de motivation.
- Linux/macOS : la cible est Windows ; le portage doit rester portable, la distribution Windows est la livrable.
- La mise à jour automatique, la telemetry, la création de compte.
- Les scoring ATS dans l'interface : le moteur est porté et testé, son affichage dans l'UI est réduit à la note agrégée (les 8 panneaux ne reviennent pas).

## Decisions taken (carte blanche)

- **Tauri 2 stable**, pas Tauri 3 (alpha), pas d'UI en Rust pur : le frontend React est gardé et redesigné.
- **Un crate `gotowork-core` sans Tauri** pour la logique métier ; l'hôte Tauri est une couche mince (commandes + chemins + navigateur).
- **Réintroduire les 8 scoring ATS et le détecteur de slop dans la couche cœur** (principes I et IV de la constitution) : ils avaient été retirés de l'interface le 2026-11-30, ils restent la partie déterministe de l'analyse. L'affichage garde une note agrégée, pas 8 panneaux.
- **Panneaux latéraux** pour le chatbot et les réglages : ils ne sont plus des routes.
- **Un seul accent**, thème clair/sombre, typographie hiérarchisée, aucun décor.
- **Electron supprimé** quand la parité est prouvée par la suite Rust ; le TypeScript reste dans l'historique.
- Les seuils d'éligibilité et la table de séniorité ne bougent pas : ils sont la spécification, pas un réglage.

# GoToWork Constitution

**Version**: 1.0 | **Ratified**: 2026-11-30 | **Last Amended**: 2026-11-30

## Core Principles

### I. Moteurs déterministes, testables sans IA ni réseau
Le scoring ATS, la détection de slop, le matching, le gating de séniorité, le parsing des CV, des offres collées, des flux RSS/JSON et de la réponse France Travail sont **déterministes** : mêmes entrées, mêmes résultats, vérifiables par des tests unitaires purs. Aucun test de la suite n'appelle l'IA ni le réseau (les flux sont simulés par un serveur HTTP local ou un `fetch` bouchonné). L'IA **enrichit** (chatbot, lecture recruiter du CV, surlignage), elle ne remplace jamais un moteur.

### II. La suite de tests est la spécification comportementale
Les tests sont écrits **avant** le code qu'ils décrivent. Une logique n'est déclarée portée que quand son test est porté : un module TypeScript n'est transplanté en Rust que lorsque son test l'est aussi. Le nombre de tests ne diminue pas sans justification écrite dans la spec. À la fin du portage, la suite Rust (`cargo test`) prouve le comportement; la suite TypeScript reste la référence jusqu'à la parité.

### III. Pas de scraping des sites protégés
Indeed, LinkedIn, APEC, WTTJ et consorts sont bloqués par des murs de robots et contraires à leurs ToS : GoToWork ne les scrape pas. Les sources d'offres sont l'entrée manuelle (coller des offres), les flux RSS/Atom, les API JSON publiques, et l'API officielle France Travail. Ouvrir le lien d'offre dans le navigateur de l'utilisateur est le geste d'« appliquer » réel.

### IV. Garde-fou de séniorité (non négociable)
`SENIORITY_ORDER = { junior: 0, mid: 1, senior: 2, lead: 3 }` et `AUTO_APPLY_MAX_GAP = 1`. Un CV junior n'est **jamais** éligible à l'auto-candidature sur une offre senior ou lead, quel que soit le mode, et la raison est **expliquée en français clair** dans l'interface (« pourquoi cette offre n'est pas candidate »). Les seuils d'éligibilité par mode (`basic` : aucune auto-candidature, `hybrid` : score ≥ 0.5 et écart ≤ 1, `total` : score ≥ 0.65 et écart = 0) sont figés par des tests dédiés.

### V. IA locale uniquement
Les complétions partent vers un endpoint OpenAI-compatible configuré par l'utilisateur (Ollama, LM Studio, vLLM, llama.cpp). Pas de SDK, pas de fournisseur cloud par défaut. Les réponses sont réparées (JSON tronqué, guillemets non échappés, crochets inversés) et les complétions vides sont relancées 2 fois avant d'échouer, avec le `finish_reason` dans le message d'erreur.

### VI. Confidentialité du CV
Le CV ne sort de la machine que vers l'endpoint configuré. Il est stocké en JSON local (`gotowork-state.json`) dans le répertoire de données de l'application, lisible par l'utilisateur. Aucun télémétrie, aucune statistique, aucun appel à un service tiers non configuré.

### VII. Une seule surface de travail
L'interface a **un** flux visible : CV persistant → sources → recherche → résultats → candidatures. Le chatbot et les réglages sont des **panneaux latéraux**, pas des routes. L'interface est en français, compacte, avec un seul accent, des raccourcis clavier, un thème clair et sombre dont les contrastes sont vérifiés, et **aucun décor « AI-slop »** (pas de dégradés, d'emoji, de texte marketing).

## Constraints techniques

- La logique métier vit dans un crate Rust `gotowork-core` **sans Tauri**, testable en `cargo test` pur (pas de fenêtre, pas de réseau).
- L'hôte applicatif est Tauri 2 (stable), avec le frontend React/Vite gardé. Electron est supprimé **après** que la parité de comportement est prouvée; le TypeScript reste dans l'historique git.
- Crates autorisées : `serde`/`serde_json`, `reqwest` (rustls), `zip`, `quick-xml`, `pdf-extract`, `regex`, `thiserror`, API de chemin Tauri. Pas de SDK IA, pas d'ORM, pas de framework UI en Rust.
- Le contrat d'interface (types + canaux) est une source de vérité unique, partagée entre l'hôte et l'UI. Il ne doit pas y avoir de dérive entre les deux côtés.
- Un commit cassé n'est pas poussé : `typecheck` + `npm test` tant que le TS vit, puis `cargo test` + `cargo clippy` + build Tauri à chaque commit.

## Development Workflow

- Commits petits et fréquents, messages en français, précis, `feat(...)` / `fix(...)` / `refactor(...)`.
- Les artifacts `.specify/specs/*` sont commités et restent la référence. Si un ticket est dévidé, la décision s'écrit dans la spec, pas seulement dans le code.
- Les critères mesurables du design (lisible dans une fenêtre de 900 px, action principale atteignable sans scroll, aucune vue à deux colonnes vides) se vérifient **par capture d'écran à chaque étape**, pas par avis esthétique.
- Le code est mesuré, pas affirmé : le nombre de tests, la taille du binaire, la latence d'un scan sont des chiffres relevés au moment de la rédaction.

## Governance

La constitution prime sur les autres pratiques. Une entorse doit être justifiée dans la section Complexité Tracking du plan, avec l'alternative plus simple rejetée. Les revues vérifient la conformité aux principes I–VII. Un changement des non-négociables (séniorité, pas de scraping, IA locale, périmètre du CV) exige une amendement de ce fichier, documenté, avec la date et la raison.

**Ratifiée** : 2026-11-30 par le propriétaire du dépôt (carte blanche donnée à Cindy pour la reprise).

# Research: portage Rust & surface de travail unique

**Date**: 2026-11-30 | **Spec**: [spec.md](./spec.md) | **Plan**: [plan.md](./plan.md)

## R1. Tauri 2, pas Tauri 3, pas d'UI en Rust

`rustc 1.100.0` (x86_64-pc-windows-msvc), VS Build Tools 2022 (MSVC 14.44.35207), Windows SDK 10.0.22621, runtime WebView2 présent, crates.io joignable, `@tauri-apps/cli` 2.13.0 installable via npm. Tauri 3 est en alpha à la date de reprise : son API n'est pas stabilisée et la documentation du plugin shell/chemins bouge. **Décision : Tauri 2 stable.** Le frontend React/Vite est gardé : les 4 vues sont du React qui a un comportement prouvé, les réécrire en Rust (Leptos/Slint) casserait la parité sans rien gagner.

Ce que Tauri 2 fournit et que la reprise utilise : commandes `invoke`, événements vers le renderer (le push de statut des runs), résolution des chemins de données (`app_data_dir`), `shell.open` pour ouvrir un lien dans le navigateur, installeur Windows (NSIS/msi).

## R2. Le contrat d'interface en une seule source de vérité

Aujourd'hui `src/shared/types.ts` + `src/shared/ipc.ts` décrivent le contrat, et `src/preload/index.ts` en recopie les noms de canaux **à la main** (le commentaire du fichier dit explicitement « they mirror @shared/ipc exactly ») : c'est la dérive qui a produit les corrections de type dans les derniers commits.

**Décision : les types du cœur Rust sont la source de vérité.** `ts-rs` (dépendance de développement uniquement) génère les définitions TS à partir des structs, dans `src/shared/generated/`. Le TS généré est commité, jamais édité. Le contrat de commandes (`contracts/ipc.md`) est la liste des noms et des payloads ; l'hôte et l'UI les consomment, et la génération est vérifiée en CI (`npm run gen:contract` + `git diff --exit-code`).

Coût mesuré : un `build.rs` + une commande npm. Bénéfice : les types d'une offre, d'un score, d'un run ne peuvent plus diverger entre les deux côtés.

## R3. Pas de réseau dans les tests : le trait `Fetch`

Les tests TypeScript bouchonnent `globalThis.fetch` ou servent un serveur HTTP local. En Rust, `reqwest` n'offre pas d'indirection. **Décision : `pub trait Fetch { async fn get/post … }` dans le cœur**, avec une implémentation `reqwest` et une implémentation de test (bouchon + serveur local sur loopback). Les tests d'orchestration (RSS, JSON API, France Travail) utilisent un `tokio` server local comme la suite TS ; les tests de parsing n'appellent rien.

Conséquence : `gotowork-core` est testable en `cargo test` pur, sans fenêtre, sans réseau, ce qui rend la suite exécutable en CI sans secrets.

## R4. Lecture des documents

- `.docx` : `zip` + `quick-xml` pour lire `word/document.xml`, en conservant les sauts de paragraphe (`<w:p>` → `\n`) et les tabulations. `mammoth` n'a pas d'équivalent nécessaire : la structure d'un docx est plate.
- `.pdf` : `pdf-extract` (extraction de texte, sans mise en page). Suffisant pour la suite heuristique, qui ne lit que du texte.
- `.txt` / `.md` : lecture directe.
- Rejet : l'erreur nomme l'extension attendue (comportement existant, testé).

Risques mesurés : les PDF à mise en page multi-colonnes produisent un texte décousu — l'heuristique de sections (`splitSections`) ne reconnaît pas les en-têtes sur une ligne, ce qui baisse le score ATS. C'est le comportement actuel, conservé : le score est déterministe, pas exact.

## R5. Les ids d'offres

`hashString` (polynomial 31, `>>> 0`, base 36) produit des ids stockés dans l'état (`appliedJobIds`, `jobId` des candidatures) et comparés dans les tests. **Décision : porter l'algorithme à l'identique**, avec un test comparant les ids aux valeurs de la suite TS. Un changement d'encodage casserait l'état existant.

## R6. Les scoring ATS et le slop

Les deux moteurs sont sortis de l'interface le 2026-11-30 (`52a9b81`), pas de l'histoire : `git show 52a9b81^:src/main/cv/ats.ts` (293 lignes), `…/slop.ts` (149 lignes), `test/ats.test.ts` (6 tests), `test/slop.test.ts` (5 tests). Ce sont les parties **déterministes** de l'analyse (principe I). **Décision : porter les moteurs et leurs tests, et n'afficher que la note agrégée + les points faibles triés** — les 8 panneaux ne reviennent pas (la surface doit rester une, la densité rester compacte).

## R7. L'explication de la gate de séniorité

La raison est produite par le matcher (`reasons`), en anglais aujourd'hui (`"Seniority mismatch: you are junior, role requires senior."`). La spec demande une phrase en français lisible. **Décision : la traduction est produite côté cœur** (`src/explain.rs`), pas côté UI : elle est testée en `cargo test`, identique pour la liste des résultats, le journal du run et le chatbot. Les motifs de skills restent techniques (`Compétences couvertes : react, typescript`).

Règle de formulation : `L'offre demande un profil {bande requise} ; votre CV est {bande} — écart de {n} crans. Aucune candidature automatique.` pour un écart > 1 ; `Séniorité alignement direct ({bande}).` pour un écart nul.

## R8. La surface unique

Le flux est un seul écran, ordonné comme l'usage : **CV persistant (résumé, 1 ligne) → sources → requête + filtre géographique + offres collées → résultats → candidatures**. Les résultats sont l'élément principal : la première offre et son explication sont atteignables sans scroll à 900 × 600.

Le chatbot et les réglages sont des panneaux latéraux ouverts par raccourci (`Ctrl/⌘ + K` réglages, `Ctrl/⌘ + J` chat), fermés par `Échap`, qui ne déplacent pas la liste. Pas de routes, pas d'onglets.

Typographie : une seule famille, trois tailles (12, 13.5, 15 px) et un poids fort pour les titres. Un seul accent (celui du thème). Contrastés mesurés dans les deux thèmes. Aucun dégradé, aucun emoji, aucun texte marketing dans l'interface.

## R9. Suppression d'Electron

La parité est prouvée par la suite Rust (≥ 87 tests) et par le lancement de l'application Tauri sur les mêmes scénarios. **Décision : supprimer Electron, `pdf-parse`, `mammoth`, `electron-builder`, `src/main`, `src/preload`** dans le dernier commit, en gardant l'historique. La CI bascule sur `cargo test` + `cargo clippy` + `typecheck` du frontend. Ce qui est perdu : les tests TS deviennent une référence historique ; la suite Rust devient celle qui prouve le comportement.

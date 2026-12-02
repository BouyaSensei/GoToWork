# Wireframe de la surface de travail

Source lue : `owl-listener/designer-skills` (`prototyping-testing/skills/wireframe-spec`,
`ui-design/skills/visual-hierarchy`, `ui-design/skills/layout-grid`,
`ui-design/skills/law-of-proximity`, `ui-design/skills/readable-measure`,
`interaction-design/skills/form-design`, `interaction-design/skills/search-ux`,
`interaction-design/skills/onboarding-design`, `interaction-design/skills/hicks-law`,
`interaction-design/skills/fitts-law`, `ui-design/skills/von-restorff-effect`,
`interaction-design/skills/jakobs-law`, `visual-critique/commands/critique-screen`).
Fidélité : mid-fi annotée. Aucun choix de couleur ici — la couleur vient après la structure.

## Le travail de l'utilisateur, dans l'ordre

`CV → offres → recherche → résultats → candidatures`. Le point d'entrée est la recherche :
c'est la tâche. Le CV et les sources sont l'état dont la recherche a besoin, ils ne sont
pas la tâche. Une seule action primaire par écran : `Lancer la recherche`.

## Trame

- 12 colonnes, gouttière 24 px, marges de page 32 px (base 8 px).
- Rail d'état : 3 colonnes, 320 px. Colonne de travail : 9 colonnes, minimum 460 px
  (une phrase ne se lit pas en dessous).
- Le copilote n'est pas une troisième colonne permanente : c'est un panneau hors-flux,
  ouvert depuis l'en-tête, fermé par `✕` ou `Échap`.
- Points de bascule : 1100 (page qui défile, en-tête collant), 900 (les champs s'empilent),
  480 (téléphone). Les règles de bascule viennent après les règles de base.

## Fil de lecture

L'œil entre par le titre de la tâche, descend aux champs, tombe sur l'action primaire,
puis lit les résultats ligne par ligne. Les lignes se lisent en F : note à gauche
(colonne fixe 90 px), titre, société, lieu, puis l'action de la ligne.

```
+---------------------------------------------------------------------------------+
| GoToWork   [ champ de commande __________________ ]      Copilote   Réglages      |  <- utilitaire, une ligne
| Axel Pierre · Développeur full stack · IA connectée                              |  <- etat, poids faible
+---------------------------------------------------------------------------------+
| RAIR D'ETAT (320)      |  NAV locale : Recherche | Résultats | Candidatures | Historique |
|                        |  ----------------------------------------------------------------
|  CV                    |  1 · Recherche
|  Votre CV est prêt     |  Lancer une recherche
|  nom, intitulé, niveau |  Que cherchez-vous ?  [________________________]
|  [voir]                |  Mode d'envoi  [ Recommandations ][ Après accord ][ Automatique ]
|                        |  Ville [Paris]  Pays [France]   [ Paris ][ Île-de-France ][ Télétravail ]
|  Sources               |  Coller des offres  [ zone ]
|  flux / fichier        |  [ Lancer la recherche ]   <- seule action primaire de l'écran
|  [ajouter]             |  2 · Résultats
|                        |  Offres classées (32)   Trier par [ note | intitulé | société ]
|                        |  ┌ 92  Développeur Full Stack · Basikon · Paris   [Voir] ┐
|                        |  │ la raison du score, les manques, en 62 caractères      │
|                        |  │ GoToWork veut envoyer cette candidature.               │  <- l'accord est SUR la ligne
|                        |  │ [ Envoyer ] [ Ne pas envoyer ]                        │
|                        |  └ 89  Frontend Engineer · Ornikar · Paris     [Voir]     ┘
|                        |  3 · Candidatures  (2)
|                        |  4 · Historique  (1 campagne)
+---------------------------------------------------------------------------------+
```

## Priorité de contenu

| # | Bloc | Charge | Anotation |
|----|------|--------|-----------|
| 1 | En-tête | identité + commande + utilitaire | l'identité ne se confond pas avec un bouton ; le statut d'IA est une ligne d'information, pas une pilule en relief |
| 2 | Nav locale | les 4 sections de la recherche | l'section active se voit sans couleur seule (trait + graisse) |
| 3 | Recherche | champs + action primaire | un seul panneau, une seule colonne de champs, labels au-dessus, labels persistants ; la zone géographique est un groupe nommé |
| 4 | Guide (première fois) | ce qui manque, avec un bouton par manque | il ne se superpose à rien, il se retire quand il n'a plus de manque |
| 5 | Résultats | lignes à lire | la ligne qui attend l'accord porte son action ; les actions ne quittent pas la ligne qu'elles changent |
| 6 | Candidatures, Historique | suivi, preuve | une ligne par entrée, colonnes fixes pour les nombres et les actions |
| 7 | Rail d'état | CV, sources | l'identité (nom) d'abord ; les champs d'ajout sont une suite, pas un formulaire à colonnes |
| 8 | Copilote | hors-flux | il n'occupe pas la place de la lecture ; il se ferme à la portée du pouce |

## États (chaque état dit une cause et une action)

| État | Écran | Ce qui se voit |
|------|-------|----------------|
| vide | première fois | le guide nomme les manques et y mène ; la zone de résultats n'est pas dessinée avant d'avoir du contenu |
| attente | recherche en cours | squelette à la forme des lignes futures, une ligne calme qui dit ce qui se lit |
| accord en attente | une ligne de résultat | l'action est dans la ligne, pas dans un panneau à côté |
| vide après recherche | zéro résultat | ce qui a été cherché, ce qui a été gardé par le filtre, comment élargir |
| échec | source / IA injoignable | la cause en français, l'adresse concernée, le bouton qui mène au réglage |
| absence | pas de CV, pas de source, pas de candidature | le dessin d'absence + la première action |
| terminé | campagne finie | nombre noté, nombre envoyé, export du tableau |

## Mesure et typographie

- Corps 16 px minimum, interligne 1.5 ; texte courant limité à 62 `ch`.
- Échelle 12 / 14 / 16 / 18 / 22 / 28 (ratio ≥ 1.25 entre niveaux), une seule face de
  caractère pour les titres et les nombres, la face système pour la lecture.
- Cibles : action primaire 44 px de haut, action courante 40, action dans une ligne 32,
  pastilles de choix 28.

## Critique de l'état d'avant (7 dimensions, priorités de la source)

| # | Dimension | Observation | Problème | Correction |
|----|-----------|-------------|----------|------------|
| 1 | Hiérarchie | le titre de section est écrit deux fois (petit puis grand), l'action primaire est au milieu de l'écran | quatre zones de même poids : identité, liste de sections, champs, copilote | une tête par section, une seule action primaire par écran, la recherche en tête de colonne |
| 2 | Composition | le guide se superpose à la carte CV, la carte Historique chevauche sa propre tête | deux colonnes de même poids, aucune séparation première / seconde | le copilote sort de la trame, le guide ne se superpose plus, les sections tiennent dans leur conteneur |
| 3 | Densité | sept zones visibles à la première ouverture, seuils internes affichés en clair | trop de choix simultanés | les seuils restent en divulgation progressive, le copilote devient un panneau, la nav est locale |
| 4 | Affordance | trois boutons pleins en vue, l'accord est un panneau sans ligne | aucune isolation, l'action quitte la ligne qu'elle change | un seul bouton plein : `Lancer la recherche` ; l'accord est rendu dans la ligne |
| 5 | Proximité | l'accord et les filtres sont posés loin de la ligne concernée | l'action n'est pas à portée de la chose qu'elle change | les actions vivent dans la ligne ; les champs d'une même décision sont groupés sous un nom |
| 6 | Typographie | le titre de section dépasse le corps de 1,1 × ; lignes de texte à 100 % de la carte | pas d'échelle, pas de mesure | échelle 12-28, mesure 62 `ch`, nombres à chiffres tabulaires |
| 7 | Convention | les sections sont dans l'en-tête avec les réglages, l'IA est une pilule en relief | la navigation locale concurrence la navigation utilitaire | en-tête conventionnel : identité à gauche, commande au centre, utilitaire à droite ; statut d'IA en ligne de texte |

Les corrections de la table ci-dessus sont la liste P1 de cette passe. Elles sont appliquées
dans le code, mesurées dans le navigateur (largeur de page, chevauchements, tailles de
cibles, contrastes), puis vérifiées en lançant l'application.

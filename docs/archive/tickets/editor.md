# Archive — Épic `editor`

Pages et éditeur de blocs. 18 livraisons, avril 2026.
Journal historique : ce qui a été livré, pas ce qui reste à faire.
Les décisions durables qui en sont issues vivent dans `MEMORY.md`.

Référence d'origine : anciennes stories 1.1 à 1.17 (numérotation BMad
abandonnée), artefacts détaillés dans `archive/bmad/implementation-artifacts/`.

| Ticket | Ce que ça a apporté | Ex-story |
| --- | --- | --- |
| `editor/bootstrap-project` | Squelette de l'application et première page affichée de bout en bout | 1.1 |
| `editor/create-pages` | Créer une page, la nommer, la retrouver | 1.2 |
| `editor/edit-text-blocks` | Saisie de texte riche dans des blocs | 1.3 |
| `editor/add-slash-menu` | Menu contextuel à la barre oblique pour insérer un bloc | 1.4 |
| `editor/support-block-types` | Titres, listes, citations, code, séparateurs | 1.5 |
| `editor/migrate-to-plate` | Bascule du moteur d'édition vers Plate — remplace l'essentiel des trois lots suivants par des extensions | 1.5.1 |
| `editor/drag-and-drop-blocks` | Déplacement des blocs à la souris et menu par bloc | 1.6 |
| `editor/nest-blocks` | Imbrication hiérarchique des blocs | 1.7 |
| `editor/navigate-sidebar` | Arborescence des pages dans la barre latérale | 1.8 |
| `editor/add-keyboard-shortcuts` | Raccourcis clavier, annuler et rétablir | 1.9 |
| `editor/show-empty-states` | États vides et chargements explicites plutôt qu'écrans blancs | 1.10 |
| `editor/expose-graphql-api` | Interface de lecture des blocs | 1.11 |
| `editor/sync-realtime` | Mise à jour en direct entre onglets et appareils | 1.12 |
| `editor/polish-editor` | Finitions d'édition : sélection, curseur, comportements au clavier | 1.13 |
| `editor/polish-page-system` | Finitions du système de pages : favoris, récents, corbeille | 1.14 |
| `editor/embed-media` | Images, fichiers et contenus embarqués | 1.15 |
| `editor/add-advanced-blocks` | Blocs avancés : tableaux, dépliants, colonnes | 1.16 |
| `editor/operate-on-blocks` | Dupliquer, déplacer, supprimer, restaurer | 1.17 |
| `editor/align-the-page-body-with-its-title` | Titre et texte sur un seul bord gauche, poignée dans la marge ; pages en pleine largeur par défaut, largeur normale au choix par page | — |
| `editor/never-lose-a-pending-edit` | Plus aucune frappe perdue : ce qui est tapé part avant de quitter la page ou de fermer l'onglet, reste gardé sur l'appareil tant que le serveur ne l'a pas reçu, et est renvoyé au retour du réseau sans jamais écraser une version plus récente. L'en-tête dit « Saving… / Saved / Offline / Not saved » | 25 sept. 2026 |
| `editor/surface-the-insert-menu` | Une page vide dit comment ouvrir le menu d'insertion, un bouton « + » dans la marge l'ouvre aussi, tous les types de blocs y figurent, et la recherche marche en français comme en anglais | 25 sept. 2026 |
| `editor/restore-page-history` | Historique des pages et des entrées : versions regroupées par dix minutes, auteur, aperçu, restauration ; conservation réglable (90 jours par défaut) | 25 sept. 2026 |
| `editor/anchor-live-editing-server-side` | Le serveur garde la copie de référence de chaque page éditée à plusieurs : un redémarrage ne perd rien, deux appareils qui se reconnectent fusionnent au lieu de s'écraser, la frappe reste gardée sur l'appareil tant que le serveur ne l'a pas confirmée | 26 sept. 2026 |

## Archived with the doc-kit migration, 26 December 2026

Written and tested. Trials left: `docs/tickets/trials/`.

| Ticket | What it brought | Delivered |
| --- | --- | --- |
| [`editor/embed-editable-pages`](editor/embed-editable-pages.md) | A page shown and edited inside another, one level deep | 27 Sep 2026 |
| [`editor/run-action-buttons`](editor/run-action-buttons.md) | A button that runs steps: insert, create, set, open, with the rights of who clicks | 27 Sep 2026 |

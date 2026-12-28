# TICKETS — Backlog actif

Tout ce qui reste à construire. Un ticket = une unité livrable qui a
un « fini quand » vérifiable.

**Ce qui appartient ici :** le travail à faire.
**Ce qui n'appartient pas ici :** les décisions durables (→ `MEMORY.md`),
le récit de ce qui a été livré (→ `archive/tickets/`).

## Conventions

- **Épics et tickets sont nommés, jamais numérotés.** Identifiant =
  `epic/verbe-objet`, kebab-case anglais. Un numéro ne dit rien ;
  un nom se cite de mémoire.
- **Statut** : `todo` · `doing` · `blocked` (avec la raison).
  Un ticket fini quitte ce fichier pour `archive/tickets/<epic>.md`.
- **Origine** : d'où vient l'exigence, pour pouvoir y revenir.
- Un ticket marqué **à spécifier** n'est pas implémentable en l'état :
  il faut d'abord écrire ses critères d'acceptation.

## Vue d'ensemble

| Épic | Tickets | Ce que ça apporte |
| --- | --- | --- |
| `databases` | 1 | Une base affichée dans une autre page, avec ses propres filtres |
| `editor` | 2 | Page intégrée modifiable sur place, boutons d'action |
| `dashboards` | 5 | Le tableau de bord est l'écran d'accueil ; dashboards from agents, widgets that unlock |
| `access` | 7 | Connexion sans mot de passe, foyer, niveaux de chiffrement, protected spaces, menu du compte |
| `global-query` | 0 | Terminé : chercher et voir à travers toutes les bases |
| `calendar-server` | 3 | Devotion vu comme un serveur d'agenda et de contacts, événements avec lieu et alarme |
| `capture` | 10 | Photo, voix, mail (lecture, recherche, lu/non lu, envoi) : la saisie sans saisie, bank and payslips |
| `intelligence` | 17 | Questions, assistant qui agit dans l'espace, agents extérieurs (MCP) depuis tous les appareils, partage page par page avec Claude et son activité, dépôt d'une réflexion, plafond de dépense, cache des modèles, automatisations, lending protected data |
| `alerts` | 5 | Notifications proactives et briefing quotidien |
| `platform` | 8 | Applis natives (plus tard), hors-ligne, mobile (fin), menus, signalement, démarrage avec la machine, tests instables |
| `plugins` | 8 | Services outside Devotion that bring panels and actions; the desk knob first |

---

## Épic `databases`

Corrections sur du déjà livré. Les vues et les bases existent, mais
s'écartent de ce qu'on attend d'un outil de cette famille.

### `databases/embed-linked-views` · doing

**Pourquoi** — Afficher dans une page une base qui vit ailleurs, avec
des filtres propres à cet endroit. C'est ce qui permet à une page de
projet « Maison » de montrer seulement les tâches du projet Maison
d'une base de tâches commune, sans rien dupliquer : les fiches restent
à un seul endroit, chaque page n'en garde que sa façon de les regarder.

**Périmètre**

*Insérer une vue liée*
- Dans une page, la commande « / Vue liée » ouvre un sélecteur des
  bases que la personne peut lire (recherche par nom, bases rangées
  dans d'autres pages comprises). Choisir une base pose la vue à
  l'endroit du curseur.
- La vue démarre comme une copie de la première vue de la base
  d'origine (présentation, filtres, tris, regroupement, colonnes
  masquées), puis vit sa vie : la régler ne touche jamais la base ni
  ses autres vues liées.
- Une vue liée se reconnaît : le titre de la base d'origine, précédé
  d'une petite flèche de lien, et un clic sur ce titre ouvre la base
  d'origine. Ce titre ne se renomme pas depuis la vue liée.
- Hypothèse v1 : **une seule vue par insertion**, sans onglets. Pour
  deux regards différents dans la même page, on insère deux vues
  liées.

*Ce qui appartient à la vue liée, ce qui appartient à la base*

| Appartient à la vue liée (donc à la page) | Appartient à la base d'origine |
| --- | --- |
| Présentation (tableau, colonnes, calendrier, galerie, chronologie) | Les colonnes elles-mêmes : noms, types, options |
| Filtres, tris, regroupement | Les fiches et leurs valeurs |
| Colonnes masquées | Formules, agrégats, totaux de pied de tableau |
| | Le titre et l'icône de la base |

- Modifier une fiche depuis une vue liée modifie la fiche de la base :
  toutes les autres vues, liées ou non, le voient en direct.
- Ajouter une colonne ou changer ses options depuis une vue liée
  modifie la base d'origine (comme depuis la base elle-même), avec les
  mêmes droits. Une colonne ajoutée à la base apparaît dans les vues
  liées, comme dans les vues de la base.

*Qui voit quoi (droits)*
- Voir une vue liée demande de pouvoir lire **la page et la base
  d'origine**. Qui lit la page sans lire la base ne voit **rien** à cet
  endroit : ni titre, ni nombre de fiches, ni message, ni noms de
  colonnes, ni valeurs de filtre. Exactement ce qu'il verrait si la
  vue n'avait jamais existé ou si la base avait été supprimée.
- Régler la vue (filtres, tris, présentation, colonnes masquées)
  demande de pouvoir **modifier la page** : c'est la mise en page de la
  page. Ajouter ou modifier des fiches demande de pouvoir **modifier la
  base**. Donc :
  - éditeur de la page, simple lecteur de la base : il peut changer le
    filtrage, mais n'a ni bouton « Nouveau » ni cellule modifiable ;
  - lecteur de la page, éditeur de la base : il modifie les fiches
    depuis la vue liée, mais ne peut pas changer son filtrage ;
  - éditeur de la page qui ne lit pas la base : il ne voit rien, et
    peut seulement retirer l'emplacement vide au clavier.
- Un accès à la base retiré fait disparaître la vue liée pour cette
  personne, partout et tout de suite.
- **Partager une page par lien ne partage pas les bases qu'elle
  montre en vue liée.** L'invité voit la page ; les vues liées vers une
  base hors de son partage sont absentes pour lui.
- La base visée par une vue liée ne se change jamais après coup : pour
  viser une autre base, on retire la vue et on en insère une nouvelle.

*Créer une fiche depuis une vue liée*
- La fiche est créée **dans la base d'origine**, jamais dans la page.
- Elle est pré-remplie avec ce que les filtres de la vue imposent sans
  ambiguïté :
  - « est égal à » sur une colonne texte, nombre, date, case à cocher,
    choix unique ou relation → la valeur est posée ;
  - « contient toutes » sur un choix multiple → toutes les valeurs
    sont posées ; « contient l'une de » → posée seulement s'il n'y a
    qu'une valeur ;
  - dans une présentation en colonnes, la colonne où l'on clique
    l'emporte, comme aujourd'hui ;
  - rien d'autre n'est deviné : « avant », « après », « supérieur à »,
    « est vide », « n'est pas vide », « différent de » ne pré-remplissent
    pas, et une formule ou un agrégat ne se remplit jamais.
- Ce que la personne saisit elle-même l'emporte sur le pré-remplissage.
- La même règle vaut pour une nouvelle fiche créée depuis une vue de la
  base elle-même : une seule règle, au même endroit.
- Une fiche qui, une fois créée, ne correspond pas aux filtres (par
  exemple un filtre « après aujourd'hui ») ne disparaît pas en silence :
  un message dit « Créée dans « Tâches », masquée par les filtres de
  cette vue », avec un lien pour l'ouvrir.

*Corbeille*
- Page mise à la corbeille : ses vues liées partent avec elle et
  reviennent avec elle, réglages compris. La base d'origine n'est pas
  touchée.
- Base d'origine mise à la corbeille : toutes ses vues liées
  disparaissent, pour tout le monde, sans message (même réponse qu'une
  base illisible). Leurs réglages sont gardés.
- Base d'origine restaurée : ses vues liées réapparaissent telles
  quelles, sans rien refaire.
- Base d'origine supprimée définitivement : ses vues liées sont
  supprimées avec elle ; il ne reste dans les pages qu'un emplacement
  vide, invisible, que l'éditeur peut retirer.
- Retirer la vue liée du texte de la page ne supprime rien dans la
  base, et « Annuler » la ramène avec ses réglages.
- Dupliquer une page duplique ses vues liées : la copie a ses propres
  réglages, indépendants, et vise la même base d'origine.
- Copier-coller une vue liée dans une autre page crée une nouvelle vue
  liée, rattachée à la page de destination, avec les mêmes réglages.

*Recherche, index, exports*
- Une vue liée ne contient aucune fiche : la recherche et la requête
  globale ne la voient pas et ne comptent jamais une fiche deux fois.
  Chercher une fiche mène à la fiche, chercher la base mène à la base.
- Elle n'apparaît ni dans la barre latérale ni seule dans la corbeille.
- L'export Markdown d'une page remplace la vue liée par un lien vers
  la base d'origine, seulement si la personne qui exporte peut la lire ;
  sinon elle est omise.
- L'historique d'une page montre « [Vue liée] » à cet endroit.

*Appareils restreints*
- Un appareil restreint (écran mural, tablette de cuisine) ne voit
  aucune page, donc aucune vue liée. Il continue de voir directement les
  bases de sa liste. Rien ne change pour lui.

**Hors périmètre**
- Plusieurs onglets dans une même vue liée.
- Un filtre relatif à la personne qui regarde (« mes tâches à moi ») :
  il n'existe ni colonne « personne » ni filtre « moi » ; c'est un
  ticket à part, qui profitera ensuite aux vues liées sans travail en
  plus.
- Une vue liée dans un tableau de bord (les widgets ont leur propre
  source).
- Un titre propre à la vue liée, différent de celui de la base.

**Étapes**
1. Le serveur sait porter une vue liée : rattachée à la page, visant
   une base, avec ses réglages ; lecture refusée comme introuvable dès
   que la page ou la base n'est pas lisible, sur tous les chemins
   (lecture directe, requêtes groupées, temps réel, export, historique).
2. Réglages de la vue liée : mêmes contrôles que pour une vue de base,
   validés contre les colonnes de la base d'origine, droit de modifier
   la page exigé.
3. Pré-remplissage des nouvelles fiches à partir des filtres d'une vue,
   décidé côté serveur, pour les vues liées comme pour les vues de base.
4. Cycle de vie : suppression définitive de la base qui emporte ses vues
   liées, duplication de page qui duplique les vues liées, export.
5. Dans l'éditeur : commande « / Vue liée », sélecteur de base, rendu de
   la vue liée (réutilise l'affichage des bases déjà posées dans une
   page), copier-coller, historique.

**Fini quand**
- La même base « Tâches » apparaît dans deux pages avec deux filtrages
  différents ; modifier une fiche depuis l'une se voit dans l'autre et
  dans la base, sans recharger.
- Une fiche créée depuis la vue « Projet = Maison » arrive dans la base
  avec « Projet = Maison » déjà rempli.
- Une personne qui lit la page mais pas la base ne reçoit, par aucun
  moyen (écran, requête directe, temps réel, export, lien de partage),
  ni le titre, ni les colonnes, ni les filtres, ni les fiches : la
  réponse est identique à celle d'une vue qui n'existe pas.
- Base mise à la corbeille puis restaurée : les vues liées disparaissent
  puis reviennent avec leurs réglages. Base supprimée définitivement :
  plus rien ne la vise.
- Dupliquer une page avec une vue liée donne deux vues liées aux
  réglages indépendants.
- Un lecteur de la page éditeur de la base modifie une fiche mais ne
  peut pas changer le filtrage ; l'inverse vaut pour un éditeur de la
  page simple lecteur de la base.

**Risques**
- ⚠️ Un emplacement vide peut rester dans une page (base supprimée ou
  devenue illisible) : c'est le prix de ne rien laisser deviner. Il se
  retire au clavier.
- ⚠️ Les valeurs des filtres d'une vue liée sont écrites par l'éditeur
  de la page et peuvent dire quelque chose (« Montant > 5 000 ») : c'est
  pour ça qu'elles ne sont jamais servies à qui ne lit pas la base.
- ⚠️ Renommer ou supprimer une colonne n'existe pas encore ; le jour où
  ça arrive, il faudra mettre à jour les vues liées en même temps que
  les vues de la base, sinon leurs filtres visent une colonne disparue.
- Niveaux de chiffrement : la protection porte sur des champs et des
  fichiers, pas sur des pages ni des bases ; une vue liée n'a donc pas
  de niveau à elle (l'ancien niveau par bloc a été retiré le 1er octobre
  2026). Une valeur protégée s'y filtre sur son indice, comme dans la
  base (DÉDUIT).

**Origine** — Revue produit du 10 septembre 2026 · dépend de
`databases/nest-in-pages` et `databases/manage-named-views` (livrés)

✅ Livré le 27 septembre 2026 : la commande « / Vue liée » et son
sélecteur de bases (recherche par nom, bases rangées dans des pages
comprises) ; la vue liée dans la page, avec le titre de la base
d'origine précédé d'une flèche qui l'ouvre, une seule vue sans onglets,
démarrant comme une copie de la première vue de la base ; ses réglages
enregistrés sur elle seule par les éditeurs de la page, les fiches, le
bouton « Nouveau » et les colonnes réservés aux éditeurs de la base ;
rien du tout pour qui ne lit pas la base (même réponse qu'une vue qui
n'existe pas, sur toutes les portes du serveur, temps réel compris) ;
fiche créée dans la base et pré-remplie par les filtres sans ambiguïté,
la même règle depuis les vues de la base elle-même ; message « Créée
dans … masquée par les filtres de cette vue » avec un lien pour
l'ouvrir ; corbeille, restauration et suppression définitive dans les
deux sens ; page dupliquée avec ses propres vues liées ; vue collée
dans une autre page ou dupliquée dans la même page : sa propre copie ;
export Markdown en lien vers la base quand elle est exportée aussi ;
historique de page. Une vue liée ne peut être ni partagée ni recevoir
de droits en propre. Tests serveur et interface verts.

✅ Livré le 27 septembre 2026 : fusionné dans main. Vérifié au
navigateur sur ordinateur : « / Vue liée » en français, choix de la
base, filtre posé sur la vue liée, la base d'origine et ses vues
restent sans filtre.

**Reste** — Vérification en largeur téléphone (non faite). Le filtre
ajouté sans valeur n'est plus envoyé au serveur (réglé le 28 septembre
2026 par `platform/translate-the-interface`). Invité d'un lien de partage : couvert par la
règle serveur, pas testé de bout en bout. Deux personnes qui collent la
même vue au même instant dans une page ouverte à deux peuvent laisser
une copie orpheline (sans effet visible). Retirer le repère d'une vue
liée de la page laisse la vue en base, comme pour une base imbriquée.

#### Technical appendix (for implementation)

**Data model.** New block type `linked-view` (`BlockType::LinkedView`,
wire `"linked-view"`), one row per insertion. `parent_id` = host page,
so trash cascade, the restore-time graph re-add and permission
inheritance from the page come for free, and the source's tab strip
never sees it (`list_collection_views` filters by parent).
Properties:

```json
{ "sourceCollectionId": "<uuid>",
  "viewType": "table", "filters": [], "sorts": [], "groupBy": null,
  "hiddenProperties": [] }
```

Same config shape as a `collection-view` (`ViewConfig` +
`hiddenProperties`), no `name`, no `title`. Not added to the
`list_page_tree` / trash `type IN (...)` lists (it travels with its
page). Not in the semantic-index triggers (they fire on
`page`/`collection` only): no index rows, entry-write lock order
untouched. (The per-block `encryption_tier` it once copied at creation
was dropped by migration 045.)

**Migration.** No CHECK on `blocks.type` (`001_create_blocks.sql`), so
the new type needs no DDL. Migration `035_linked_views.sql` (034 is taken by household
invitations) only adds:

```sql
CREATE INDEX idx_blocks_linked_view_source
  ON blocks ((properties->>'sourceCollectionId'))
  WHERE type = 'linked-view';
```

used by the purge sweep and the page duplicate.

**Access (404-on-deny).** `Access::read(linked_view)` walks the parent
chain and would pass for any page reader, leaking the source's column
names and filter values. Add in `services/` a
`linked_view_service::ensure_readable(access, row)` that also requires
`read(sourceCollectionId)` (alive `collection`), and apply it on every
path that can return a `linked-view` row: REST `GET /api/blocks/{id}`,
GraphQL `read_gate_single` / `read_filter_blocks` / `blocksByIds`,
realtime fan-out, `export_service` (JSON and Markdown), page history,
`Access::visible` for lists. Deny = `NotFound`, same message as a
missing block. Guests: `can_guest_access(source)` fails unless the
source is inside the token's scope, so the row is 404 for them.
Restricted devices: pages are outside `scoped_blocks`, so nothing to
add; the new routes live under `/api/blocks/*` and inherit
`device_route` as is (GET read, other methods read-only). Do not
widen `device_route`.

**Services.** New `services/linked_view_service.rs`:
- `create(pool, graph, page_id, source_id)` — caller checked write on
  page and read on source (both before validation, so unknown and
  unreadable ids both 404); copies the config of the source's first
  view (`view_service::list_views`, which lazily creates one); inserts
  under the page; `graph.add_block` after commit (single write source).
- `update_config(pool, id, ViewConfig, hidden)` — write on the linked
  view (i.e. the page) + read on the source; validates against the
  **source** schema with the existing `validate_view_config` and
  `canonical_hidden_properties` (make them `pub(crate)`); writes
  through `blocks::set_view_config` (strip-then-merge;
  `sourceCollectionId` is not in the strip list, so it survives).
- `copy(pool, graph, id, target_page_id)` — clone for paste and page
  duplication; read on the linked view + write on the target page.
- `sweep_for_purged(pool, graph, deleted_ids)` — called from
  `block_service::permanent_delete_block` after its SQL delete commits:
  permanently deletes every `linked-view` whose source is in
  `deleted_ids` (index above), then drops their tuples / share tokens /
  graph edges like the existing loop (no FK on `object_id`).
- `view_service`: unchanged for native views. `load_view`,
  `set_active_view`, `list_views`, `delete_view`, `reorder_views`,
  `duplicate_view` keep assuming a collection parent; a `linked-view`
  id sent to them stays 404. Only the two validators are shared.
- `sourceCollectionId` is immutable: refused (400) in every dedicated
  body (`deny_unknown_fields`) **and** in
  `block_service::validate_field_values` for the generic PATCH, which
  also refuses the config keys on a `linked-view` (config goes through
  `update_config` only). Defence in depth: edit both.

**Prefill.** `POST /api/blocks/{collectionId}/entries` gains an
optional `viewId`: a `collection-view` of that collection, or a
`linked-view` whose source is that collection; anything else, or
unreadable, = 404. `collection_service::create_entry` derives prefill
values from the view's filters: `equals` on text / number / date /
boolean / select / relation, `contains_all` on multi-select,
`contains_any` with exactly one value; nothing for other operators or
computed columns. Explicit `values` win key by key; validation then
runs on the merged map as today. Response unchanged; the client
decides whether to show the "hidden by filters" toast by matching the
entry against the view it displays.

**API.**
- `POST /api/blocks/{pageId}/linked-views` `{ "sourceCollectionId" }`
  → 201 linked view.
- `PATCH /api/blocks/{id}/linked-view-config`
  `{ viewType, filters, sorts, groupBy, hiddenProperties }` → 200.
- `POST /api/blocks/{id}/linked-view-copy` `{ "parentId" }` → 201.
- GraphQL `linkedView(id)` → `{ view, source { id, title, icon,
  schema } }`, gated as above. Entries keep coming from
  `collectionEntries(sourceId, filters, sorts, groupBy)` and
  `collectionTotals`, which already compute per reader; the realtime
  subscription is on the source id, which is what makes an edit show
  on both pages.
- `block_service::duplicate_page`: for each alive `linked-view` child,
  `linked_view_service::copy` to the new page and rewrite the
  `linked_view` marker ids in the copied body (the nested-database
  refusal stays as is).
- `export_markdown`: `"linked_view"` → link to the source when the
  exporter can read it, dropped otherwise.

**Frontend.**
- Editor node `linked_view` (void) carrying only `linkedViewId`, never
  the source id. New plugin next to `database-view-kit.tsx`. The
  renderer reuses `DatabaseView` in `embedded` mode through an additive
  prop (e.g. `linkedViewId`) that swaps the view source (the single
  linked view instead of the collection's tabs) and hides tab
  management and title rename. On 404 it renders nothing, like the
  nested-database node.
- Slash item "Linked view" → database picker (search limited to
  `collection`) → `POST linked-views` → insert node → `flushSave()`
  (same orphan trap as nested databases).
- Paste: when a `linked_view` node lands in a page that is not its
  parent, call `linked-view-copy` and rewrite the node id.
- New-entry buttons pass `viewId`.
- `pageHistory.ts`: `linked_view: '[Vue liée]'`.

**Tests that earn their place.** Page reader without source read gets
404 on the linked view through REST, GraphQL (single and batched) and
export; the generic PATCH cannot retarget `sourceCollectionId`; page
viewer + source editor can create an entry but not change the config,
and the reverse; prefill from `equals` / `contains_all`, nothing from
`after`; source purge removes its linked views and their tuples; page
duplicate yields an independent linked view; trash then restore of the
source hides then brings back the view with its config.

---

## Épic `editor`

### `editor/embed-editable-pages` · doing

**Pourquoi** — Le « bloc synchronisé » n'affiche qu'un aperçu en
lecture d'une autre page, et son nom trompe. On veut poser une page
dans une autre, la lire et la modifier sur place.

**Périmètre** — Bloc « Page intégrée » (menu « / ») : choisir une
page, l'afficher en entier et la modifier sur place, en direct avec la
page d'origine (même document partagé). Droits : modification si on
peut modifier l'origine, lecture sinon, rien du tout sans accès.
Boucles (A dans B dans A) coupées au deuxième niveau par un lien
« Ouvrir ». Hauteur limitée avec défilement, repliable, bouton
« Ouvrir ». Menu du bloc par clic droit / appui long. Les anciens
blocs synchronisés deviennent des pages intégrées.

**Fini quand** — Modifier la page intégrée se voit aussitôt dans la
page d'origine ouverte dans un autre onglet, et inversement.

**Risques** — Deux éditeurs imbriqués (focus, annuler, raccourcis,
menu « / »), boucles, charge de plusieurs documents en direct.

✅ Livré le 27 septembre 2026 (fusionné dans main) : « / Page
intégrée » et son sélecteur de pages (sans la page elle-même) ; le
corps de la page choisie affiché dans un cadre à hauteur limitée qui
défile, modifiable sur place par qui peut modifier cette page (même
document partagé que la page elle-même), en lecture seule sinon (mention
« Lecture seule », rafraîchi quand elle change), rien du tout sans
accès ; barre de titre avec repli, titre et bouton « Ouvrir » ; menu du
bloc par clic droit, appui long, Maj+F10 : Ouvrir, Replier/Déplier,
Changer de page, Retirer (les deux derniers absents d'une page en
lecture seule). Une page déjà affichée autour du bloc, ou une page
intégrée dans une page intégrée, montre une phrase et « Ouvrir » au
lieu du contenu : un seul niveau rendu en direct (hypothèse retenue
pour « coupées au deuxième niveau »). Dans la page intégrée : pas de
glisser-déposer de blocs, pas de vol du curseur à l'ouverture,
annulation propre à chaque page, « / » qui crée sous-page, base et vue
liée dans la page intégrée et non dans la page ouverte. Les anciens
blocs synchronisés s'affichent tels quels en pages intégrées (aucune
réécriture des documents). Rien à changer côté serveur : les droits
existants suffisent (écrire dans le direct demande de pouvoir modifier
la page visée). Tests interface verts.

Vérifié au navigateur le 27 septembre 2026, à largeur de téléphone :
page A intégrant B, frappe dans le cadre, puis B ouverte dans un second
onglet ; ce qui se tape d'un côté apparaît aussitôt de l'autre, dans
les deux sens. B intégrant A à son tour : chaque page montre la phrase
de boucle et « Ouvrir » au lieu de se répéter.

**Décisions** — Un seul niveau de page intégrée rendu en direct suffit
(décision du propriétaire, 27 septembre 2026) : une page intégrée dans
une page intégrée reste une phrase et un bouton « Ouvrir ». Point clos.

**Reste** — Largeur d'ordinateur non revue au navigateur. Une page
intégrée repliée ne se connecte pas ; dépliées, plusieurs pages
intégrées ouvrent chacune leur connexion (pas de chargement différé à
l'affichage).

### `editor/run-action-buttons` · doing

✅ Livré le 27 septembre 2026 (fusionné dans main) : le bouton de modèle
est devenu « Bouton d'action ». Clic droit (ou appui long) sur le
bouton → « Modifier les étapes… » ouvre une liste de cartes d'étapes,
à ajouter, retirer, monter ou descendre, chacune avec ses réglages :
insérer un contenu (ici sous le bouton, dans le résultat de l'étape
précédente ou dans une page choisie), créer une entrée dans une base
avec des valeurs de départ, créer une page depuis une page modèle
(à côté du modèle ou rangée dans une page choisie, titre au choix),
modifier une propriété de l'entrée qui porte le bouton (ou du résultat
précédent), ouvrir une page ou une adresse web. Variables : `{today}`
ou `{date}`, `{now}`, `{me}` — le jour et l'heure sont ceux de
l'appareil de la personne qui clique, écrits dans sa langue ; dans une
propriété date, `{today}` donne le jour lui-même. Le serveur exécute
les étapes une par une avec les droits de la personne qui clique ;
un bouton d'une page qu'elle ne peut pas lire n'existe pas (404) ;
chaque exécution laisse une ligne dans le journal (réussie, ou arrêtée
à l'étape N). Une base ou une page supprimée (ou devenue invisible)
fait échouer son étape avec « introuvable », sans distinguer les deux
cas, et l'éditeur d'étapes l'affiche « Introuvable ». Les anciens
boutons de modèle marchent tels quels (une étape « insérer ici » avec
leur modèle), et le deviennent pour de bon au premier enregistrement.
Pas de migration de base.

Essayé au navigateur le 27 septembre 2026 : un bouton « Nouvelle
réunion » (créer une entrée « Réunion du {date} » dans Réunions, y
insérer le bloc placé sous le bouton, l'ouvrir) crée l'entrée
« Réunion du 27 septembre 2026 » avec son contenu et l'ouvre ; pointé
vers une base mise à la corbeille, il s'arrête et dit « s'est arrêté à
l'étape 1 : introuvable ».

✅ Livré le 27 septembre 2026 (décisions du propriétaire du même jour,
branche à fusionner) : nouvelle étape « Insérer une page modèle », celle
proposée par défaut pour ajouter une étape. On choisit une page modèle
(liste avec champ de recherche) et l'endroit : sous le bouton, dans la
page ou l'entrée créée par une étape d'avant, ou dans une page choisie.
Au clic, c'est le contenu du modèle tel qu'il est à cet instant qui est
inséré (son document en direct, pas une copie prise au réglage du
bouton), avec `{date}`, `{today}`, `{now}` et `{me}` remplis ; le modèle
lui-même garde ses variables. Il faut pouvoir lire le modèle et
modifier la cible ; un modèle supprimé ou illisible fait échouer
l'étape avec « introuvable », sans rien écrire. L'ancienne étape
(« Insérer le bloc copié sous le bouton ») reste proposée et marche
telle quelle pour les boutons qui l'ont. Les listes de pages de toutes
les étapes ont gagné le même champ de recherche. Corrigé : quand
aucune étape n'a abouti, le message d'échec ne dit plus « Les étapes
d'avant restent faites ». Tests serveur et interface verts ; pas
essayé au navigateur.

**Reste** : lecture du modèle pendant qu'on le tape — les secondes pas
encore enregistrées sont prises en compte par le même chemin que
« Dupliquer », mais ce cas précis n'a pas de test ; une page modèle qui
contient une base est insérée sans ses vues de base (comme l'ancienne
étape), et ne se copie pas en page entière (même refus que
« Dupliquer ») ; les listes ne proposent pas les entrées de base comme
pages.

**Règle d'exécution** — Pas de transaction entre étapes : ce qui a
tourné reste fait, la première étape en échec arrête la suite et le
message dit laquelle ; une exécution en échec n'ouvre rien. Le contenu
« ici » revient du serveur (variables remplies) et c'est l'éditeur de
la page qui l'insère, puisque ses modifications en direct sont la
seule source d'écriture de ce corps de page ; dans une autre page,
le serveur ajoute à la fin en disant de quel corps il part, pour ne
rien écraser de ce qui se tape en même temps. Le contenu copié perd
ses identifiants de nœud et ses vues ou bases intégrées (sinon la
copie partagerait la base de l'original).

**Modèle d'étapes, à réutiliser par `intelligence/automate-workflows`**
— `shared/src/models/action.rs` : `{ version: 1, steps: [...] }`,
chaque étape `{ type, id, ... }` avec une cible
`here | previous | page | url`. Types : `insertTemplate` (le corps
actuel d'une page modèle), `insertContent` (des nœuds figés dans le
bouton), `createEntry`, `duplicatePage`, `setProperty`, `open`. Chaque étape produit un résultat (le
bloc créé, ou celui sur lequel elle a agi) ; `previous` vise le
dernier résultat. Le modèle ne sait rien du clic : un déclencheur
automatique fournira son propre « here » (l'entrée qui vient d'être
créée, par exemple) et appellera le même `action_service::run`. Ajouter
un type d'étape est additif ; l'éditeur garde tel quel un type qu'il
ne connaît pas. Changer le sens d'un type existant demande
`version: 2`.

**Pourquoi** — Le bouton de modèle ne sait qu'insérer un contenu. On
veut un bouton qui enchaîne des étapes, comme l'app Raccourcis
d'Apple.

**Périmètre** — Bloc « Bouton d'action » : un libellé et une liste
d'étapes réglées par clic droit « Modifier les étapes », lancées par
un clic. Étapes : insérer un contenu type (ici ou dans une autre
page), créer une entrée dans une base avec des valeurs d'avance,
créer une page depuis une page modèle, modifier une propriété de
l'entrée qui porte le bouton, ouvrir une page ou une adresse. Une
étape peut viser le résultat de la précédente. Variables remplies au
clic : date, aujourd'hui, moi. Le bouton n'agit qu'avec les droits de
celui qui clique, chaque exécution est journalisée, une étape en
échec arrête la suite et dit laquelle. Les boutons de modèle
existants deviennent des boutons d'action à une étape. Hors
périmètre : déclencheurs automatiques (`intelligence/automate-workflows`
réutilisera ces étapes), notification, IA.

**Fini quand** — Un bouton « Nouvelle réunion » crée l'entrée dans la
base Réunions, y insère l'ordre du jour et l'ouvre, en un clic.

**Risques** — Exécution à moitié faite (pas de transaction entre
étapes), références vers une base ou une page supprimée, droits.

---

## Épic `dashboards`

### `dashboards/place-new-widgets` · doing (written and tested, real trial left)

**Why** — A widget added by hand, a pinned question and a widget put back
by Undo all landed at the top left, over what was there: the server always
gave them the same spot, and the grid shows spots as they are.

**Scope** — A new widget takes the first free spot, or the person is told
there is no room. Undo puts a removed widget back with its place and size.
A live panel arrives at the size its content needs. Dragging one widget
over another stays allowed, and dashboards already piled up are not
rearranged.

**Done when** — Adding three widgets in a row shows three widgets.

**Origin** — Conversation of 25 Dec 2026.

### `dashboards/size-live-panels` · doing (written and tested, real trial left)

**Why** — Every live panel took the same large card, even to show one
number: the server's dashboard ran over two screens.

**Scope** — As on an iPhone, the size decides the content. One unit wide,
Jellyfin, NetBird, Minecraft and Music keep a number and a line, which
open the app. Two rows high, services become icons, the
server becomes rings, downloads and deployments keep three lines, what is
wrong first. Bigger, a panel shows all it did before. On a phone the one
unit wide ones sit two by two. Other widgets do not change.

**Done when** — « Serveur en direct » fits on one computer screen.

**Origin** — Conversation of 25 Dec 2026.

### `dashboards/fill-the-widgets` · doing (written and tested, real trial left)

**Why** — Database widgets said little: three lists were all called
"List" and showed bare titles, and a figure came with nothing to compare
it to.

**Scope** — `front/` only. The database's name is the title and opens it;
a visible "..." button opens the widget menu. A list shows a status and a
date, ticks its first checkbox column, and says how many entries it
leaves out. A count or a sum shows what each of the last six months
added. A calendar lists what comes next when it is small or on a phone,
and follows today. A note has real headings, visible links, and scrolls.
A failed refresh keeps the last data on screen, and says so. Live panels
do not change: an old server state shown as current would mislead.

**Steps** — Frame, list, figure, calendar, note, refresh; then checks on
a computer, a phone and the wall, in light and dark.

**Risks** — The months count when an entry was created, not a date it
holds: past values are not kept. Average, min and max show no months.
Filter, sort and columns chosen per widget need the server
(`validate_config` refuses them) and are left out.

**Done when** — Two lists of two databases can be told apart at a glance,
and `bun run test:front` and `bun run build:front` pass.

**Origin** — Owner's request, 26 Dec 2026.

### `dashboards/dashboards-from-agents` · doing (written and tested, real trial left)

**Why** — An agent could fill databases and pages but not show them at a
glance: every dashboard had to be built by hand, widget after widget.

**Scope** — Two tools on the connector. `create_dashboard` makes a title
and its widgets in one call; `update_dashboard` changes the title and
adds, sets, moves, resizes or removes widgets. All of a call is made, or
none of it. `search_titles` finds dashboards and `read_block` lists their
widgets. Same rules as the rest: a widget only shows a database the agent
may read; a dashboard the person made or edited waits for their approval,
each widget worded in the Tasks screen; "Undo" puts back the previous
widgets, or keeps a dashboard edited since. The live data itself is never
readable by an agent. Deleting a whole dashboard stays on screen.

**Risks** — The grid is 12 columns by 12 rows: eight live panels fill it.

**Done when** — Claude creates the server's live dashboard, then changes
it, without a click in the dashboard screen.

**Origin** — Conversation of 25 Dec 2026.

### `dashboards/unlock-protected-widgets` · todo

**Goal** — One dashboard shows everything. The finance widgets stay locked
until Face ID or a YubiKey, while the others show as usual. The dashboard
itself has no level: each widget takes the protection of its source.
Design: `docs/protected-spaces.md`, *Dashboards*.

**Scope** — List, metric and calendar widgets whose source is in a
protected space, in the installed app. In a browser they offer "Open in
the app".

**Steps**

1. Locked state: the space's name, a padlock, one "Unlock" button.
2. One gesture opens every widget of the owner's spaces; all close again
   after 15 minutes or when the screen sleeps.
3. Lists, filters and totals computed on the device, over every record.
4. Widget settings (column, filter, title) encrypted with the space.

**Done when**

- On a mixed dashboard, ordinary widgets load without any gesture, and one
  gesture opens all the finance ones.
- A locked widget gives no number, column name or filter, on screen or in
  the server's answers.
- A sum over 5,000 payments is exact, to the cent.
- A wall display, a share link and another household member never open it.

**Risks**

- The metric widget stops at 1,000 entries and adds floating-point numbers
  today. Neither is acceptable for money.

**Depends on** — `access/encrypt-whole-pages`.

**Origin** — Owner's request, 26 December 2026.

---

## Épic `access`

Prolonge le travail déjà livré sur l'authentification, les permissions
et le partage par lien.

### `access/protect-values-and-show-rights` · doing (written and tested, real trial left)

**Why** — A design review of the dashboard, page editor, databases and
global calendar found actions that lost or exposed data without a word:
moving a protected date from the calendar replaced the encrypted value by
a readable one, a mistyped number erased the old one, dragging in the
timeline sent the 15th to the 1st. A reader could type into a page whose
changes were refused, and a guest who opened an entry was asked to sign in.

**Scope**
- *Protected values* — the server refuses a readable value over an
  encrypted one, whoever sends it, unless the person chose "Make
  ordinary". Emptying stays allowed. The global calendar no longer offers
  to move a protected date; restoring a version leaves it protected.
- *Lost values* — an unreadable number keeps the old one and says so; the
  timeline keeps the day; a dashboard figure counts every entry; a list
  shows the newest entries; importing into a page and removing an external
  calendar ask first.
- *Rights* — a reader gets pages, databases and dashboards read-only, with
  a mention. A role that is unknown (loading, offline) blocks nothing.
- *Guests* — entries of a shared database open inside the share; the
  controls that could only fail are gone.
- *Dead ends* — a relation changes with a click or a tap beside its title.
  Multi-select and File are not offered for a new column until they have an
  editor. The encryption labels that encrypted nothing are not offered;
  columns that carry one keep it.

**Done when** — From a phone, a protected date cannot be moved from the
calendar; a viewer opening a page sees "Read only" and no field; a share
link to a database opens its entries without signing in.

**Risks** — An app still running the previous version is refused "Make
ordinary" until it reloads; the value stays protected.

**Origin** — Design review of 25 Dec 2026, batch "data and access".

### `access/sign-in-without-password` · doing

✅ Livré le 26 septembre 2026 : connexion par Face ID, Touch ID ou
YubiKey, premier démarrage sans mot de passe, autorisation d'un nouvel
appareil depuis un appareil de confiance, lien de secours donné par
une commande sur le serveur, plus aucun mot de passe de connexion.
**Reste** : taper le nombre de contrôle au lieu de le comparer (en
cours), et un premier essai avec une vraie clé sur le serveur
auto-hébergé.

**Pourquoi** — Un mot de passe se devine, se vole, s'oublie, et le
blocage anti-essais permet à quiconque connaît l'e-mail de bloquer le
propriétaire. Le modèle voulu est celui d'Apple : on entre avec ce
qu'on est (Face ID, Touch ID) ou ce qu'on a (une YubiKey), et un
appareil de confiance fait entrer les nouveaux.

**Périmètre**
- Clés d'accès (Face ID, Touch ID, YubiKey) : enregistrement,
  connexion, plusieurs clés par personne, retrait d'une clé.
- Premier démarrage : code d'installation, puis enregistrement d'une
  clé ; ce premier appareil est de confiance.
- Nouvel appareil : il envoie une demande et affiche un nombre de
  contrôle ; un appareil de confiance ouvert voit la demande avec le
  même nombre, l'autorise par Face ID ou YubiKey et choisit « de
  confiance » ou « restreint » ; le nouvel appareil entre seul.
  Un appareil restreint n'autorise jamais personne.
- Une YubiKey branchée sur un nouvel appareil suffit pour entrer.
- Dernier recours : une commande sur le serveur donne un lien d'entrée
  à usage unique.
- Plus aucun mot de passe de connexion. Les mots de passe
  d'application calendrier restent.
- Guide d'installation derrière NetBird (serveur joignable du seul
  réseau NetBird, nom stable).

**Fini quand** — Une installation neuve ne demande aucun mot de passe ;
un deuxième appareil n'entre qu'après autorisation par Face ID ou
YubiKey sur le premier ; une demande refusée, expirée ou venue d'un
appareil restreint ne donne rien.

**Risques** — Les clés sont liées à l'adresse du serveur (la changer
oblige à les réenregistrer). Dans l'application native iPhone, Face ID
demande une configuration Apple : elle entre alors par autorisation
d'un autre appareil. Sans notifications, la demande n'apparaît que sur
un appareil de confiance où Devotion est ouvert.

**Origine** — Décision du propriétaire, 26 sept. 2026, qui remplace la
limitation des essais de mot de passe comme défense principale.

### `access/manage-household` · en cours (serveur et écran faits, journal restant)

**État** — Serveur livré et testé (27 sept. 2026) : ajout d'une
personne, entrée depuis son propre appareil avec sa clé d'accès,
autorisation par l'administrateur (numéro tapé puis Face ID / YubiKey),
retrait d'un membre qui coupe tout.

Écran livré (27 sept. 2026) : dans Réglages, section « Foyer » (sous
Compte). Tout membre y voit les membres (nom, e-mail, administrateur,
date d'arrivée). L'administrateur ajoute une personne et reçoit le
lien à lui envoyer (bouton copier, montré une seule fois), voit les
invitations en cours et les retire, laisse entrer une personne en
tapant le numéro affiché sur son appareil puis Face ID / YubiKey (la
liste se rafraîchit toute seule pendant qu'il attend), et retire un
membre après une confirmation qui dit ce qui tombe et ce qui lui
revient. Page publique `/join` : la personne crée sa clé d'accès, voit
son numéro, attend, puis arrive connectée ; recharger la page pendant
l'attente retrouve le numéro. Textes en français et en anglais.

✅ Livré le 27 septembre 2026 : écran fusionné dans main. Vérifié au
navigateur en français : section « Foyer » sous Compte, « Ajouter une
personne » crée l'invitation et affiche le lien avec « Copier »,
l'invitation apparaît dans « Invitations en cours ». Écran lisible en
largeur téléphone.

**Reste** :
- les libellés des six lignes `member_*` dans le journal d'audit (le
  journal, désormais traduit, n'a pas encore de phrase pour ces six
  événements) ;
- pas de QR code pour le lien : aucun composant QR dans le projet,
  et pas de dépendance ajoutée pour ça ;
- 🔴 NON MESURÉ de bout en bout dans un vrai navigateur avec deux
  appareils et de vraies clés d'accès (tests automatiques seulement).

**Pourquoi** — Seul l'administrateur peut ajouter ou retirer un membre
du foyer, et seulement en appelant le serveur à la main.

**Périmètre** — Un écran « Foyer » : l'administrateur ajoute une
personne (nom, e-mail), la personne fait sa demande d'entrée depuis
son appareil, et l'administrateur l'autorise par Face ID ou YubiKey
depuis un appareil de confiance. Retirer un membre coupe ses sessions
et ses appareils. Liste des membres visible des seuls membres.

**Fini quand** — Une personne ajoutée entre sans mot de passe après
autorisation de l'administrateur, et un membre retiré perd tout accès.

**Origine** — Décision du propriétaire, 26 sept. 2026 · dépend de
`access/sign-in-without-password`

**Règle de retrait** — Retirer un membre supprime son compte : sessions,
appareils (écrans muraux compris), clés d'accès et mots de passe d'appli
tombent avec lui, tout de suite. Ses pages et bases passent à
l'administrateur qui le retire ; les partages qu'il avait faits restent,
attribués à cet administrateur ; ses liens invités sont révoqués. On ne
se retire pas soi-même, donc il reste toujours un administrateur.

**API pour l'écran** (toutes les réponses sous `{ data }`, erreurs sous
`{ error: { code } }`) :

Côté personne invitée (sans connexion) :
- `POST /api/auth/join/options` `{ code }` → `{ name, email, ceremonyId,
  options }` : `options` va à `navigator.credentials.create`. Le code
  vient du lien `…/join?code=…`. Code inconnu, déjà servi, retiré ou
  expiré : 401 `INVALID_INVITATION` ; essais répétés : 429 +
  `Retry-After`.
- `POST /api/auth/join` `{ ceremonyId, credential }` → `{ secret,
  matchNumber, expiresAt }` : afficher `matchNumber` (quatre chiffres),
  garder `secret`. Valable 24 h.
- `POST /api/auth/join/collect` `{ secret }` → `{ status: "pending" }` |
  `{ status: "closed" }` | `{ status: "approved", kind: "trusted", user,
  access_token, refresh_token, access_expires_at }` + cookie de session
  (comme `/api/auth/device-requests/collect`). Une seule fois, dans
  l'heure qui suit l'autorisation ; ensuite la personne se connecte avec
  sa clé d'accès.

Côté foyer (connecté ; un appareil restreint ne voit rien, un invité par
lien reçoit 401) :
- `GET /api/household/members` → `[{ id, name, email, isAdmin, joinedAt }]`
  (tout membre ; `name` peut être nul pour le propriétaire d'origine).
- `DELETE /api/household/members/{userId}` → 204. Administrateur seul ;
  soi-même : 403 `CANNOT_REMOVE_SELF` ; inconnu : 404.
- `GET /api/household/invitations` → `[{ id, name, email, state,
  createdAt, codeExpiresAt, description?, requestedAt?, requestExpiresAt? }]`,
  `state` ∈ `invited` | `code_expired` | `requested` | `request_expired`.
  Jamais le code ni le numéro.
- `POST /api/household/invitations` `{ name, email }` → 201 `{ invitation,
  joinUrl }` : `joinUrl` n'est montré qu'une fois (valable 7 jours, usage
  unique). E-mail déjà membre ou déjà invité : 400.
- `DELETE /api/household/invitations/{id}` → 204 (retire une invitation
  ouverte, servie ou non ; pour renvoyer un lien expiré : retirer puis
  réinviter).
- Autoriser : `POST /api/passkeys/step-up` `{ purpose: "approve_member",
  requestId: <id de l'invitation>, number: <numéro tapé> }` → `{ ceremonyId,
  options }` pour `navigator.credentials.get` ; mauvais numéro : 403
  `WRONG_APPROVAL_NUMBER`, troisième : 403 `APPROVAL_NUMBER_EXHAUSTED`
  (demande close). Puis `POST /api/household/invitations/{id}/approve`
  `{ stepUp: { ceremonyId, credential } }` → le nouveau membre `{ id, name,
  email, isAdmin, joinedAt }`. Demande inconnue, close ou expirée : 404 ;
  preuve pour un autre usage : 403 `STEP_UP_FAILED`.
- `POST /api/household/invitations/{id}/deny` → 204.

Réservé à l'administrateur, pour un membre sans ce droit : 403
`INSUFFICIENT_ROLE_TO_MANAGE_HOUSEHOLD`. Journal : `member_invited`,
`member_invitation_revoked`, `member_join_requested`, `member_approved`,
`member_join_denied`, `member_removed` (famille « permissions »).
La liste des membres de l'écran vient de `/api/household/members` (tous
les comptes), pas de l'ancien `/api/groups/household/members` (groupe
« foyer », qui n'inclut pas le propriétaire d'origine).

### `access/enforce-encryption-tiers` · doing

✅ Livré le 27 septembre 2026, sur une branche, sans écran : les
fondations cryptographiques (étape « Clés et emballage » et le modèle de
données du serveur).
- Les deux clés, Secret et YubiKey, naissent sur l'appareil. Le serveur
  n'en garde que des copies chiffrées : une par passkey capable de PRF
  (Face ID, Touch ID, YubiKey) pour la clé Secret, une par YubiKey pour
  la clé YubiKey, et une pour la carte papier de 24 mots, qui n'ouvre
  que les champs Secret.
- Ajouter ou retirer une copie demande un geste de passkey. Une copie
  est toujours attachée à la passkey qui vient de répondre. La dernière
  façon d'ouvrir un niveau ne peut être retirée, ni directement, ni en
  supprimant sa passkey.
- Une passkey sans PRF est signalée clairement (« cette clé d'accès ne
  sait pas ouvrir les champs protégés »), sans être confondue avec une
  mauvaise clé.
- Un champ protégé est chiffré sur l'appareil ; le serveur ne lit que
  son indice en clair : recherche, index sémantique, filtres, formules,
  agendas et carnets d'adresses, export tableur. Un appareil restreint
  ou un lien invité ne reçoit que l'indice, et aucun fichier protégé.
  Le téléphone n'écrase jamais un champ protégé par synchronisation.
- Une colonne peut être déclarée Secret ou YubiKey : elle refuse alors
  toute valeur lisible. La passer en protégé n'est possible qu'une fois
  toutes ses valeurs chiffrées, et efface l'ancienne valeur lisible de
  l'historique et de la corbeille. ⚠️ Les sauvegardes déjà faites la
  gardent jusqu'à leur expiration.
- Fichiers joints protégés : nom, type et contenu chiffrés, toujours
  proposés en téléchargement.
- Session de déverrouillage en mémoire seulement : 15 minutes pour
  Secret, quelques minutes après chaque usage pour YubiKey, tout se
  referme quand la page est masquée ou à la déconnexion ; les champs
  YubiKey sont refusés dans le navigateur. « Copier » vide le
  presse-papiers après 60 secondes.
- Tests serveur (copies, geste, niveaux, dernière copie, indice seul pour
  les appareils restreints et les invités, index, historique et
  corbeille) et interface (vecteurs publiés, formats, session, absence
  de PRF, presse-papiers) verts.

✅ Livré le 27 septembre 2026, sur une seconde branche : les écrans des
étapes 2 à 4 (choix de protection, déverrouillage, aperçu et copie).
- **Un champ protégé s'affiche masqué** avec son indice (« 🔒 FR76 ••••
  0189 ») et trois boutons toujours visibles : Afficher, Copier,
  Modifier. Afficher et Copier demandent la passkey quand le niveau est
  verrouillé ; une seule demande suffit pour plusieurs champs. Une
  valeur affichée se remasque dès que le niveau se referme.
- **Dans le navigateur**, un champ YubiKey propose « Ouvrir dans
  l'application » au lieu de s'ouvrir ; dans l'application installée,
  il s'ouvre avec la YubiKey.
- **Protéger une valeur seule** : clic droit, appui long ou Maj+F10 sur
  le nom du champ, en haut de la fiche, puis « Protéger ce champ… » :
  niveau, valeur, indice. La valeur est chiffrée sur l'appareil avant
  l'envoi, et la fenêtre prévient que l'ancienne valeur lisible quitte
  l'historique et la corbeille mais reste dans les sauvegardes déjà
  faites.
- **Protéger une colonne entière** depuis l'éditeur de propriété
  (Texte, Nombre, Date) : une étape à part, confirmée, avec le même
  avertissement et un compteur ; chaque valeur est chiffrée sur
  l'appareil, puis la colonne refuse les valeurs lisibles. Une colonne
  Texte peut garder ses 4 derniers caractères comme indice ; une
  colonne Nombre ou Date n'en garde aucun, puisque l'indice serait la
  valeur elle-même.
- **Premier champ d'un niveau** : la clé naît à ce moment, attachée à
  la passkey qui répond, et la fenêtre dit que cette passkey sera
  seule à l'ouvrir tant qu'aucune copie de secours n'existe.
- **Fichiers joints protégés** : « Protéger un fichier… » dans le bloc
  fichier d'une page. Le fichier est chiffré avant l'envoi ; la page ne
  garde que l'indice, jamais le vrai nom. Aperçu (images et PDF) et
  Télécharger le déchiffrent sur l'appareil.
- **Pastille de verrouillage** en haut de la fenêtre tant qu'un niveau
  est ouvert (« Secrets ouverts · 12 min »), avec « Verrouiller
  maintenant ».
- Agendas, frises et regroupements placent une valeur protégée d'après
  son indice ; glisser une fiche dont la date est protégée ne fait
  rien, pour ne jamais la réécrire en clair.

✅ Livré le 27 septembre 2026, sur une autre branche : les écrans
d'inscription et de récupération (étape 5), dans Réglages, section
« Protection des données ».
- **Activer la protection** avec Face ID ou Touch ID, ou avec une
  YubiKey. Un seul geste : les clés sont créées sur l'appareil et rangées
  derrière la clé d'accès touchée, et les champs Secret restent ouverts
  15 minutes. Un navigateur qui annonce ne pas savoir le faire est signalé
  d'emblée ; une clé d'accès qui ne le sait pas est expliquée, et rien
  n'est enregistré.
- **État** : pour chaque clé d'accès, ce qu'elle ouvre (Secret, YubiKey,
  ou rien encore), et la date de la carte. Deux avertissements : pas de
  carte, une seule YubiKey.
- **YubiKey de secours** : trois gestes (une clé qui ouvre déjà, la
  nouvelle YubiKey pour l'inscrire, puis pour recevoir les clés), avec le
  conseil de la ranger hors de la maison. La fenêtre ne propose que la
  nouvelle YubiKey au dernier geste. Une YubiKey sans PRF n'est pas
  inscrite.
- **Carte de récupération** : 24 mots affichés une fois, imprimables,
  trois mots à retaper avant tout enregistrement, puis un seul geste. Une
  nouvelle carte remplace l'ancienne, dont les mots n'ouvrent plus rien.
  Les mots ne quittent pas la fenêtre et s'effacent à sa fermeture.
- **Nouvel appareil** (« Autoriser une clé d'accès ») : ouvrir une fois
  avec une autre clé d'accès, ou avec la carte, puis toucher la clé de
  l'appareil. Une faute de frappe dans les mots est signalée avant tout
  geste.
- Côté serveur, une copie ajoutée passe désormais par lots d'une ou deux
  (une par niveau, chacune son sel), sous un seul geste, tout ou rien :
  c'est ce qui permet à une YubiKey de recevoir les deux clés d'une
  touche.
- Tests : serveur (lots, sel partagé refusé, lot refusé en entier, carte
  remplacée), appareil (parcours complets sur le vrai chiffrement, avec
  des clés d'accès simulées : activation, carte puis nouvel appareil,
  YubiKey de secours, absence de PRF), écran (état, activation refusée
  faute de PRF, carte enregistrée seulement après les trois mots).

⚠️ Écart assumé : dans le navigateur, la clé des champs YubiKey n'existe
jamais. L'activation et la YubiKey de secours y couvrent les champs
Secret seulement ; les champs YubiKey s'activent depuis l'application
installée, en y ajoutant une YubiKey.

🔴 NON MESURÉ : l'impression de la carte dans la fenêtre de l'application
Mac ; les écrans n'ont pas été vus dans un vrai navigateur ; une vraie
YubiKey qui rend deux sorties PRF d'une touche.

✅ Livré le 28 septembre 2026 : les trois branches (fondation, écrans
des champs et fichiers, section « Protection des données ») fusionnées
dans main ; la migration des copies de clés porte le numéro 039.
Vérifié au navigateur sur ordinateur, en français : la section
« Protection des données » s'affiche avec son explication et les deux
boutons d'activation ; « Protéger ce champ… » s'ouvre au clic droit
sur le nom d'un champ texte d'une fiche, avec Secret, YubiKey (réservé
à l'application), la valeur, l'indice et l'avertissement du premier
champ. 🔴 NON MESURÉ : tout geste réel de passkey (activation,
déverrouillage, affichage d'un champ masqué, carte, YubiKey de
secours) — l'automate du navigateur ne sait pas produire le PRF.

✅ Livré le 2026-10-01 : la suite des écrans et du serveur, puis une
revue de sécurité, corrigée le même jour.
- **Rendre ordinaire** : sur un champ protégé, « Rendre ordinaire… »
  prévient que la valeur redevient lisible par le serveur, la recherche
  et l'assistant, la déchiffre sur l'appareil et la réécrit lisible. Dans
  une colonne protégée, le même geste rend toute la colonne ordinaire,
  avec un compteur ; une valeur qui ne s'ouvre pas arrête tout avant le
  moindre changement. Sans réseau, c'est refusé avant tout geste : la
  valeur déchiffrée n'attend jamais sur l'appareil.
- **Baisser la protection d'une colonne** (vers Ordinaire, ou de YubiKey
  à Secret) n'est permis qu'au propriétaire de la base, avec un geste de
  passkey de plus (celui de la YubiKey pour une colonne YubiKey), et
  laisse une ligne au journal. Une session volée ou un membre du foyer
  qui peut seulement modifier ne le peut plus. Relever une colonne reste
  permis à qui peut la modifier.
- **Protéger un fichier déjà joint en clair** : « Protéger ce fichier… »
  dans le menu d'un bloc fichier ou image. Le fichier est chiffré sur
  l'appareil et renvoyé à sa place, puis sa copie lisible est effacée
  partout : le fichier, l'historique, la corbeille, le document lu et
  l'exemple appris de ce document-là seulement. Seul le propriétaire de
  la page peut le faire : chiffré avec les clés de quelqu'un d'autre, le
  fichier lui serait perdu. Rien n'est effacé dans la corbeille,
  l'historique ou les documents d'une autre personne, et un fichier joint
  ailleurs est refusé avant tout geste. Si l'opération échoue en route,
  la page montre de nouveau le fichier lisible et l'action se relance.
  Un lien vers ce fichier dans le texte garde ses mots. Le fichier
  téléchargé pour être chiffré ne reste pas dans le cache de l'appareil.
- **Ouvrir dans l'application** : depuis un champ YubiKey dans le
  navigateur, le lien ouvre la même page dans l'application installée,
  qui ne fait qu'y naviguer : rien n'est affiché, déverrouillé ni écrit.
  Sous Windows et Linux, le lien rejoint la fenêtre déjà ouverte au lieu
  de lancer une seconde copie de l'application.
- **Aucune clé de l'appareil n'ouvre les champs** : le déverrouillage
  propose alors « Autoriser une clé d'accès », qui ouvre directement le
  bon formulaire des Réglages.
- **Journal** : chaque copie de clé ajoutée ou retirée (quelle passkey,
  quel niveau, la passkey qui a confirmé ; jamais la copie elle-même),
  et chaque colonne dont la protection baisse.
- **La clé YubiKey ne se range que dans une YubiKey, vérifié par le
  serveur** : il garde, à l'inscription, comment chaque passkey est
  jointe, et refuse d'y ranger la clé YubiKey si elle a été inscrite
  comme Face ID, Touch ID, un téléphone par QR code ou une passkey
  synchronisée. Une YubiKey de secours remplacée par erreur par un
  téléphone le dit, avec la marche à suivre. ⚠️ Ce contrôle repose sur
  ce que le navigateur déclare : il arrête une erreur de bonne foi, pas
  un appareil malveillant.
- L'ancien niveau de chiffrement par bloc, lu par personne, est retiré.
- Tests verts : 1 328 côté serveur, 1 314 côté interface, avec des
  gestes de passkey simulés et le vrai chiffrement.

**Reste** — La copie de la clé Secret derrière la biométrie propre à
chaque appareil (Secure Enclave, Keystore) et sa transmission à un
nouvel appareil lors de son autorisation, qui demandent du code natif.
La lecture d'une YubiKey sur iPhone (étape 6). Un membre du foyer qui
peut modifier une fiche peut encore y protéger une valeur, ou relever
une colonne, avec ses propres clés : le propriétaire ne peut plus la
lire (même cause que pour les fichiers, corrigée pour eux seulement).
Un aperçu d'image ou de PDF affiché avant la protection peut rester
dans le cache de l'appareil. Aucune liste des modèles de gestionnaires
de mots de passe synchronisés : l'indication « synchronisable » couvre
ce cas, le modèle est seulement gardé.
🔴 NON MESURÉ, tous les essais réels : aucun geste réel de passkey, de
PRF ou de YubiKey (les tests simulent le geste) ; le PRF dans un vrai
navigateur, dans la fenêtre de l'application Mac et avec une vraie
YubiKey ; ce que chaque navigateur déclare d'une passkey à
l'inscription (attachement, transports, modèle, « synchronisable »)
pour une YubiKey, Face ID, Touch ID et un téléphone par QR code ; la
copie juste après la demande de passkey dans Safari.
🔴 NON MESURÉ : les fenêtres « Rendre ordinaire » et « Protéger ce
fichier » et le lien « Autoriser une clé d'accès », jamais vus dans un
vrai navigateur ni dans l'application Mac ; l'ouverture réelle de
l'application Mac par le lien (il faut l'application installée) ;
iPhone et Android, réglés mais ni construits ni essayés ; Windows et
Linux, la fenêtre unique jamais lancée.
DÉDUIT, non exécuté : l'installation et le lien de récupération gardent
le mode de connexion de la passkey, par le même chemin que l'ajout
d'une clé, qui est testé.

Écarts assumés par rapport à la tâche : la carte papier n'emballe pas la
clé YubiKey (décision du 27 septembre), et chaque valeur est chiffrée
directement sous la clé du niveau, sans clé par champ, ce qui permet de
dupliquer une page ou de renommer une colonne sans rien perdre (détail
dans `docs/security-model.md`, annexe technique).

**Pourquoi** — La colonne qui porte le niveau de chiffrement existe en
base mais n'est lue par personne. Aujourd'hui, un numéro de passeport
ou un IBAN est lisible par le serveur comme n'importe quel titre.

**Périmètre**
- **Trois sortes de données.**
  - **Ordinaires**, environ 90 % : aucune friction. Elles sont protégées
    par le réseau privé NetBird, les passkeys et le chiffrement du
    disque. Recherche, IA, agendas et carnets d'adresses marchent.
  - **Secrètes** : elles s'ouvrent avec Face ID, Touch ID ou n'importe
    laquelle de vos passkeys.
  - **YubiKey** : elles ne s'ouvrent qu'avec une YubiKey présente, la
    principale ou celle de secours.
- **Le choix se fait par champ et par fichier joint**, pas par base.
  Pour chaque champ et chaque fichier, vous choisissez Ordinaire,
  Secret ou YubiKey.
- **Une clé par niveau.** La clé des champs secrets est rangée sur
  chaque appareil derrière la biométrie, et dans les YubiKeys. La clé
  des champs YubiKey n'est rangée que dans les YubiKeys.
- **Déverrouillage par session.** Un Face ID ouvre tous les champs
  secrets pendant 15 minutes sur cet appareil ; tout se referme quand
  l'écran se met en veille. Un champ YubiKey demande la clé à chaque
  fois, et la valeur ouverte reste visible quelques minutes.
- **Aperçu en clair.** À la saisie, un champ secret reçoit un indice
  lisible choisi par vous : les 4 derniers chiffres d'un IBAN, la date
  d'expiration d'un passeport. La recherche, l'identification et les
  rappels d'expiration marchent sur cet indice. Seule la valeur
  complète est protégée.
- **Copier sans afficher.** « Copier » demande le même geste que
  l'ouverture du champ, met la valeur dans le presse-papiers et l'en
  efface après 60 secondes.
- **Navigateur.** Les champs secrets s'ouvrent aussi dans l'application
  web, puisque le serveur n'est joignable que par NetBird. ⚠️ Revers
  assumé : un serveur piraté pourrait piéger la page web pendant une
  session ouverte. Les champs YubiKey ne s'ouvrent que dans
  l'application installée.
- **iPhone.** Lire une YubiKey sur iPhone demande un travail natif (NFC
  ou Lightning) dans l'application installée. Au début, les champs
  YubiKey ne s'ouvrent que sur le Mac (🔴 NON MESURÉ, d'après la
  documentation de Yubico).
- **Récupération tant que le propriétaire est seul** : une YubiKey de
  secours rangée hors de la maison (copie complète, pas un morceau) et
  une carte de récupération papier. La carte rend les champs secrets.
  ⚠️ Elle ne rend pas les champs YubiKey : perdre les deux YubiKeys,
  c'est perdre ces champs.
- **Ce que le serveur ne voit plus.** Les valeurs secrètes et YubiKey
  sont illisibles pour le serveur, donc pour la recherche, l'index
  sémantique, les agendas et carnets d'adresses exposés, et l'IA. Seul
  l'aperçu en clair y participe.
- **Appareils restreints et liens invités** : ils ne détiennent aucune
  clé, donc ils ne voient que l'aperçu en clair (DÉDUIT). C'est le
  troisième filtre des appareils restreints, prévu mais pas appliqué
  par `access/enforce-device-scope`.

**Étapes**
1. **Clés et emballage** : les deux clés, leurs copies par appareil
   derrière la biométrie, par passkey et par YubiKey ; chiffrement des
   valeurs et des fichiers sur l'appareil ; transmission de la clé à un
   nouvel appareil lors de son autorisation.
2. **Choix de protection** : sur chaque champ et chaque fichier joint,
   Ordinaire, Secret ou YubiKey, avec l'indice en clair demandé à la
   saisie ; passer un champ existant en Secret le chiffre et efface
   l'ancienne valeur lisible du serveur, historique et corbeille
   compris. ⚠️ Les sauvegardes déjà faites la gardent jusqu'à leur
   expiration.
3. **Session de déverrouillage** : 15 minutes par appareil après Face
   ID, fermeture à la mise en veille ; YubiKey demandée à chaque
   ouverture ; refus des champs YubiKey dans le navigateur.
4. **Aperçu et copie** : l'aperçu alimente recherche, index et rappels ;
   « Copier » sans afficher, presse-papiers vidé après 60 secondes.
5. **Récupération** : inscription de la YubiKey de secours, carte de
   récupération papier imprimée et vérifiée à la création, parcours
   « nouvel appareil » qui s'en sert.
6. **Plus tard** : lecture native de la YubiKey sur iPhone (NFC ou
   Lightning).

**Fini quand**
- La valeur complète d'un champ secret est absente du serveur
  (historique et corbeille compris), de la recherche et de l'index,
  mais son aperçu s'y trouve.
- Ce champ s'ouvre après Face ID dans l'application Mac et dans le
  navigateur, et se referme après 15 minutes ou à la mise en veille.
- Un champ YubiKey est refusé dans le navigateur, et s'ouvre dans
  l'application Mac avec l'une ou l'autre YubiKey.
- Sur un appareil neuf, la YubiKey de secours rend les champs secrets
  et YubiKey ; la carte papier rend les champs secrets.
- Après « Copier », le presse-papiers est vide au bout de 60 secondes.
- Un appareil restreint ne voit que l'aperçu.

**Origine** — `epics.md` Story 4.7 · `MEMORY.md` (report « niveaux de chiffrement »)

**Décisions**
- 27 sept. 2026 — La protection porte sur des **champs et des fichiers
  joints**, pas sur des bases entières. Titres, dates et corps de page
  restent des données ordinaires.
- 27 sept. 2026 — Compromis validé par le propriétaire : trois sortes
  de données (ordinaires, secrètes, YubiKey), une clé par niveau,
  déverrouillage de 15 minutes, aperçu en clair, copie sans afficher,
  champs secrets ouverts dans le navigateur. Le niveau « Face ID **et**
  YubiKey » est abandonné, le niveau « audité » disparaît.
- 27 sept. 2026 — Récupération : YubiKey de secours hors de la maison
  et carte papier tant que le propriétaire est seul. Le coffre de
  récupération séparé et les proches du foyer viendront avec l'arrivée
  du foyer. Détails dans `docs/zero-knowledge-recovery.md`, section
  *Décision retenue*, le mémo sur la récupération des champs secrets.

### `access/unlock-in-installed-app` · doing

✅ 26 December 2026, on the owner's Mac (reported by the owner): the trial
passed, then the app itself, built from `feature/unlock-in-installed-app`,
opened Secret and YubiKey fields. Face ID in the iPhone app is written on the
same branch. **Left**: build it for the iPhone, turn Face ID on with the
recovery card and open a Secret field.

**Goal** — In the installed app, Face ID, Touch ID or a YubiKey releases
an encryption key. Everything about protected spaces rests on it, so it
comes first, as a trial on real devices.
Design: `docs/protected-spaces.md`, *Where a space opens*.

**Why now** — The app's address is not the server's, so the system refuses
it the server's passkeys. Secret fields can open in a browser only, and
YubiKey fields, refused in a browser, open nowhere (DÉDUIT from the code).

**Scope** — `src-tauri/`: native code, no change to the server. The Mac
first, then the iPhone for Face ID. YubiKey on the iPhone is out.

**Steps**

1. Mac, Touch ID: store a random key that the system releases only after
   the biometric check; read it back after a restart of the app.
2. Mac, YubiKey: get the same secret twice from the same key over USB
   (CTAP2 `hmac-secret`), and a different one from another YubiKey.
3. iPhone, Face ID: same as step 1.
4. Write down what each needed (signing, entitlements, system prompts) in
   `docs/protected-spaces.md`.
5. If it holds: keep it as a Tauri plugin and open today's Secret and
   YubiKey fields with it.

**Done when**

- On the owner's Mac, a test value encrypted before a restart opens with
  Touch ID, and separately with each YubiKey.
- On the owner's iPhone, the same with Face ID.
- Cancelling the gesture, or using an unknown YubiKey, opens nothing and
  says why.
- A YubiKey field opens in the Mac app.

**If it fails** — One gesture out of two is enough to go on, with the other
left out. If neither works, stop and reopen the design.

**Risks**

- 🔴 NON MESURÉ: Face ID on a real iPhone.
- Cannot be tested on the server or in CI: it needs the owner, their
  devices and both YubiKeys.

**Origin** — Found while designing protected spaces, 26 December 2026.

### `access/encrypt-whole-pages` · todo

**Goal** — A *protected space*: a page set once as protected, whose whole
content is encrypted on the device, sub-pages, databases and files
included. The server, and anyone live on it, cannot read it. Extends the
27 September decision (fields and files), which stays for single values.
Design: `docs/protected-spaces.md`.

**Scope** — First version: one person, new empty spaces, created, read and
edited in the installed app, filled by hand or by importing a file there.

*Out*: sharing with the household, co-editing, converting existing pages,
opening in a browser, a space that only a YubiKey opens.

**Steps**

1. Keys: `K_spaces` per person, a key pair per space, copies behind Face
   ID / Touch ID and YubiKeys, a recovery card of its own. Library and
   format chosen and written in the design note before any code.
2. Server: stores encrypted records it cannot read, and refuses clear
   content inside a space. Every reader of blocks skips them: search,
   semantic index, history, export, CalDAV, CardDAV, assistant, MCP.
3. App: create a space, unlock, lock now, automatic lock after 15 minutes
   or on screen sleep. A content security policy for the web view.
4. Pages and databases in a space: edit, filter, sort, search and total on
   the device, over every record.
5. Offline copy kept encrypted under the space's key.
6. Import of a bank file (CSV) in the app.

**Done when**

- A payments database made in a space holds no title, value, column name,
  option or file name readable in the server's database, files, logs or a
  backup: checked by searching all of them for known words.
- Every route that returns blocks, and the MCP endpoint, is tested against
  a space and gives no content.
- The space opens on a second device after its approval, and from the
  recovery card alone.
- A space cannot be created without a recovery card or a spare YubiKey.
- A record altered or added by the server is refused by the app, visibly.

**Risks**

- 🔴 All keys lost means all content lost. No way back, by design.
- A large change: views, editor and offline copy rely on the server's
  answers today. Split into one ticket per step when it starts.
- ⚠️ The server still sees how many records there are, their size and their
  dates.

**Depends on** — `access/unlock-in-installed-app`.

**Origin** — Owner's requests, 1 October and 26 December 2026.

---

## Épic `global-query`

Chercher à travers toutes les bases, et en tirer des vues unifiées.
C'est ici que se trouve la fonctionnalité la plus attendue du produit :
l'agenda global.

---

## Épic `calendar-server`

### `calendar-server/serve-caldav` · doing

✅ Livré le 25 septembre 2026 : chaque colonne date d'une base devient
un calendrier en lecture seule, avec des mots de passe d'application
révocables. **Reste** : qu'une vraie application calendrier (iPhone,
Mac, DAVx⁵) s'y connecte, ce qui n'a jamais été essayé ; l'adresse
affichée dans l'application native n'est sans doute pas la bonne.

**Pourquoi** — Voir son agenda Devotion dans l'application calendrier
native du téléphone, sans passer par le navigateur.

**Périmètre** — Un service d'agenda standard, avec des identifiants
dédiés par application ; toute base porteuse de dates y est exposée.
Fuseaux horaires gérés correctement.

**Fini quand** — L'agenda du système d'exploitation s'y connecte et
affiche les entrées, sans configuration exotique.

**Origine** — `epics.md` Story 6.1

### `calendar-server/serve-carddav` · doing

✅ Livré le 27 septembre 2026 : toute base qui a une colonne texte
nommée comme un e-mail ou un téléphone devient un carnet d'adresses
synchronisé dans les deux sens (ajout, modification, suppression
depuis le téléphone), avec les mêmes mots de passe d'application que
l'agenda et les mêmes droits que dans l'application. **Reste** :
qu'un vrai carnet d'adresses (iPhone, Mac, DAVx⁵) s'y connecte, ce qui
n'a jamais été essayé ; la photo et les champs non reconnus saisis sur
le téléphone sont perdus ; le panneau « Calendar apps » ne dit pas
encore que les contacts se synchronisent aussi (voir `docs/carddav.md`).

**Pourquoi** — Même logique pour le carnet d'adresses.

**Périmètre** — Les bases de personnes exposées comme des contacts
standard.

**Fini quand** — Le carnet d'adresses du système synchronise les
contacts.

**Origine** — `epics.md` Story 6.2

### `calendar-server/enrich-calendar-events` · doing (livré, iPhone jamais essayé)

**Fait (13 nov. 2026)** — `properties.calendarEvent` d'une base :
colonnes du lieu et des notes, alarme (`VALARM`, 0 à 7 jours avant).
Réglable dans le menu « ⋯ » d'une base datée (« Agenda du téléphone »)
et au dépôt par un agent (`calendar`). Sans réglage, seul le titre sort.

**Pourquoi** — Un programme déposé par un agent doit rappeler au bon
moment. Le téléphone sait déjà sonner : plutôt que des notifications
propres à Devotion, l'événement servi à l'agenda porte le lieu, le lien
et une alarme (décision du 12 nov. 2026).

**Périmètre**
- Par base, la personne choisit les colonnes qui deviennent le lieu et
  la description de l'événement, et le délai de l'alarme. Sans ce
  choix rien ne change : seul le titre sort, comme aujourd'hui.
- Réglable au dépôt d'une base neuve par un agent
  (`intelligence/deposit-a-reflection`).
- Dépend de `calendar-server/serve-caldav`, jamais essayé avec un vrai
  iPhone.

**Fini quand** — L'iPhone sonne 30 minutes avant une étape du
programme, et l'événement montre le lieu et le lien.

**Origine** — Conversation du 12 nov. 2026.

---

## Épic `capture`

La promesse « tu vis ta vie, l'outil suit ». Tout cet épic est **à
spécifier avant implémentation** : les critères d'acceptation
existants tiennent en une phrase.

### `capture/photograph-documents` · doing (livré, jamais essayé avec un vrai modèle)

**Livré (2026-09-29)** — « Ajouter un document » (menu +, téléphone avec
appareil photo, page de base, glisser-déposer). Mention du modèle avant
l'envoi, proposition de base, titre et valeurs avec « à vérifier »,
écran de validation à côté du document, original joint à la fiche,
corrections gardées comme exemples, réglage par base « Créer seul
quand tout est sûr » (désactivé par défaut).

**Reste** — PDF scanné sans texte refusé (pas de conversion en image) ;
photos envoyées sans réduction (limite de 5 Mo chez Anthropic non
vérifiée) ; essai avec un vrai modèle, surtout local.


Absorbe `capture/score-confidence` (ranger seul quand c'est sûr,
demander sinon).

**Pourquoi** — Saisir une facture à la main est exactement ce que le
produit promet de supprimer.

**Périmètre**
- Photo (téléphone) ou fichier (image, PDF), depuis un bouton « Ajouter
  un document » et par glisser-déposer.
- Le modèle pour les documents (voir `intelligence/configure-models`)
  lit le document, propose la base qui convient et remplit ses
  colonnes ; un écran de validation pré-rempli permet de corriger,
  changer de base ou ignorer.
- Confiance : chaque champ proposé dit s'il est sûr ; rien n'est créé
  sans confirmation par défaut ; un réglage par base permet « créer seul
  quand tout est sûr ». Les corrections de la personne sont retenues
  comme exemples pour les documents suivants de la même base.
- Le document d'origine est joint à la fiche, tel quel, sans
  modification possible.
- Mention du modèle (« reste chez vous » / « envoie à … ») avant
  l'envoi.

**Fini quand** — Une facture photographiée devient une fiche correcte en
une confirmation, en moins d'une minute ; un document ambigu demande au
lieu de créer ; une correction rend le document suivant du même
émetteur plus sûr.

**Hors périmètre** — Import par courriel, rapprochement des doublons,
dictée.

### `capture/dictate-entries` · todo · à spécifier

**Pourquoi** — Les mains occupées, la voiture, la cuisine.

**Périmètre**
- Dictée transcrite puis structurée en entrée pré-remplie.
- Retour visuel pendant l'enregistrement.

**Fini quand** — Une phrase dictée devient une entrée à confirmer.

**Origine** — `epics.md` Story 7.2

### `capture/deduplicate-events` · todo · à spécifier

**Pourquoi** — La même facture arrive par photo, par mail et par
synchronisation bancaire. Elle doit rester un seul événement.

**Périmètre**
- Règles déterministes de rapprochement (émetteur, montant, plage de
  dates).
- Fusion automatique quand c'est net, confirmation demandée sinon.
- Une source fait autorité par propriété ; les entités liées deviennent
  des relations, pas des doublons.

**Fini quand** — Le même document capté deux fois donne un seul
événement portant ses deux sources.

**Origine** — `epics.md` Story 7.4

### `capture/import-from-email` · todo · à spécifier

**Pourquoi** — Le canal d'entrée le plus naturel pour tout ce qui
arrive déjà par écrit.

**Périmètre**
- Adresse de transfert : le message et ses pièces jointes entrent dans
  la chaîne de traitement.
- Import en masse avec avancement, où un fichier en échec n'arrête pas
  les autres.

**Fini quand** — Trois fichiers importés dont un corrompu produisent
deux entrées et une erreur lisible.

**Origine** — `epics.md` Story 7.5

### `capture/sync-mailboxes` · doing

**✅ Livré le 2026-10-01** — Réglages › Mails : brancher une boîte
(adresse, serveur deviné pour Gmail, iCloud, Fastmail et OVH, sinon
saisi), tester la connexion, synchroniser, retirer ; chaque boîte montre
son nombre de mails, l'heure de la dernière copie et, en cas d'échec, une
raison lisible qui ne contient jamais le mot de passe. Un écran Mails :
réception et envoyés, par boîte ou toutes ensemble, chaque mail ouvert en
texte seul — ni mise en page HTML ni image distante qui pisterait
l'ouverture — pièces jointes réduites au nom, à la taille et au type.
Lecture seule stricte : rien n'est envoyé, supprimé, déplacé ni marqué lu
dans la vraie boîte. Première copie des douze derniers mois (réception et
envoyés), puis les nouveaux messages toutes les quelques minutes et à la
demande ; une copie coupée reprend là où elle s'est arrêtée, et tant
qu'elle n'a pas fini l'écran continue de suivre. Chaque boîte n'est
lisible que de la personne qui l'a branchée : ni le reste du foyer — le
journal ne montre plus l'adresse des boîtes des autres — ni les appareils
restreints, ni les liens invités. Le mot de passe d'application est scellé
sur le serveur et ne se réaffiche jamais ; un serveur à adresse privée est
refusé sauf réglage explicite. Robustesse : un serveur hostile ne peut
plus faire tomber Devotion (une réponse trop imbriquée ou trop grosse est
refusée), un seul mail illisible est sauté au lieu de figer toute la
boîte, un gros mail affiche le vrai nom et la vraie taille de ses pièces
jointes et signale quand sa fin a été coupée, et un mail à date d'envoi
aberrante se range à sa date d'arrivée.

**Essai réel, 2 oct. 2026** — Le propriétaire a branché sa boîte en
production. Deux défauts remontés, corrigés le jour même : la page Mails
défilait tout entière (les mentions « pièce jointe » pour lecteur d'écran
allongeaient la page : 4 516 px pour un écran de 768, ramenés à la hauteur
de l'écran, ordinateur et téléphone, MESURÉ au navigateur) ; le texte des
newsletters s'ouvrait sur leur code de mise en page, traînait des
caractères invisibles et de grands trous (corrigé, tests sur des
newsletters et un mail Outlook types, et fausse boîte rendue aussi piégeuse
qu'une vraie). Les mails déjà copiés sont recopiés une fois d'eux-mêmes à
la mise en production et réécrits sur place, sans doublon (MESURÉ contre la
fausse boîte). 🔴 NON MESURÉ sur les vrais mails du propriétaire.

**Reste** — Vérifier sur la vraie boîte, après la recopie, qu'aucun mail
ne reste mal présenté ; la première copie d'une
grosse boîte arrive encore des plus anciens aux plus récents, et l'écran
Mails ne recharge pas sa liste de lui-même juste après l'ajout — les deux
restent à trancher.

Vérifié le 1er oct. 2026 : le serveur de production joint Gmail, iCloud,
Fastmail et OVH sur le port 993 (MESURÉ) ; les écrans, au navigateur
contre la fausse boîte, sur ordinateur et en largeur téléphone (ajout,
mauvais mot de passe, copie, liste, lecture en texte seul sans image
distante, pièces jointes, envoyés, retrait). Un mail HTML collait un
titre au paragraphe suivant : corrigé.

**Pourquoi** — Les mails portent une bonne part de la vie
administrative (factures, rendez-vous, échanges). Les avoir dans
Devotion, tenus à jour sans geste, prépare le jour où l'assistant
pourra les lire, les relier aux fiches et y répondre. Complète
`capture/import-from-email` (une adresse de transfert, message par
message) sans le remplacer.

**Périmètre**
- **Réglages › Mails**, pour chaque personne : ajouter une boîte
  (adresse, serveur deviné pour Gmail, iCloud, Fastmail et OVH, sinon
  saisi), tester la connexion, retirer la boîte.
- Connexion par **IMAP avec un mot de passe d'application**. Le mot de
  passe est gardé chiffré sur le serveur, comme les clés des
  fournisseurs d'IA, et ne se réaffiche jamais.
- **Lecture seule** : rien n'est envoyé, supprimé, déplacé ni marqué lu
  dans la vraie boîte.
- Première copie : boîte de réception et messages envoyés des 12
  derniers mois. Ensuite, seuls les nouveaux messages, toutes les
  quelques minutes, et « Synchroniser » à la demande.
- Chaque boîte n'est visible que de la personne qui l'a branchée : ni
  le reste du foyer, ni les appareils restreints, ni les liens invités.
- État par boîte : nombre de mails, heure de la dernière copie, erreur
  lisible (« mot de passe refusé », « serveur injoignable ») qui ne
  contient jamais le mot de passe.
- Un serveur mail à une adresse privée est refusé, sauf réglage
  explicite, comme pour les agendas externes.
- Un écran **Mails** dans la barre latérale : la liste des mails
  récents (réception et envoyés, par boîte), et un mail qui s'ouvre en
  texte seul : pas de mise en page HTML ni d'images distantes, qui
  servent à pister l'ouverture. Des pièces jointes, seuls le nom et la
  taille sont gardés.

**Fini quand**
- Contre une fausse boîte de test : ajout, première copie, arrivée d'un
  nouveau message à la copie suivante, sans doublon ; un mauvais mot de
  passe donne une erreur lisible sans le mot de passe ; le retrait
  efface la boîte et ses mails.
- Une autre personne du foyer ne voit ni la boîte ni ses mails.
- Essai réel : le propriétaire branche sa boîte en tapant lui-même son
  mot de passe d'application, et ses mails récents apparaissent.

**Hors périmètre** — Envoyer, répondre, supprimer ou déplacer ;
l'accès de l'assistant aux mails (ticket suivant) ; faire passer les
pièces jointes par la lecture de documents ; les mails dans la
recherche globale ; les boîtes Free (le propriétaire ne les branche
pas) ; les boîtes Microsoft
(Outlook.com, Microsoft 365), qui demandent la connexion Microsoft et
non un mot de passe d'application (🔴 NON MESURÉ).

**Risques**
- ⚠️ Les mails sont des données ordinaires : lisibles par le serveur,
  protégés par NetBird et les passkeys. Depuis le 1er oct. 2026, le
  disque du serveur est chiffré (`platform/encrypt-server-disk`,
  chiffrer le disque du serveur) : une machine emportée éteinte ne se
  lit pas ; allumée, le volume est ouvert. Quand l'assistant
  lira les mails avec un modèle distant, des extraits partiront chez ce
  fournisseur.
- 🔴 NON MESURÉ : que le serveur de production joigne les serveurs
  mail (port 993 sortant).

**Décisions**
- 1er oct. 2026 — Les mails sont rangés à part, comme les agendas
  externes, et non comme une base ordinaire : une base se partage, une
  boîte mail jamais. L'assistant aura un accès dédié.
- 1er oct. 2026 — Mails lus en texte seul, pièces jointes réduites à
  leur nom et leur taille, écran Mails dans la barre latérale ; Free
  n'est pas branché. *Remplacé le 2 oct. 2026 par
  `capture/read-mails-as-sent` : le mail s'affiche avec sa mise en page,
  le texte seul reste à un clic.*

**Origine** — Demande du propriétaire, 1er octobre 2026.

### `capture/read-mails-as-sent` · doing (livré, essai réel restant)

**✅ Livré le 2026-10-02** — Un mail s'ouvre avec sa mise en page dans un
cadre où rien ne s'exécute ; « Texte seul » reste à un clic. Les images
intégrées (logo, signature) s'affichent d'office et ne comptent plus
comme pièces jointes ; les images distantes attendent « Afficher les
images » ou « Toujours pour cet expéditeur », et passent par le serveur.
Une pièce jointe PDF ou image s'ouvre, toute autre se télécharge, lue
dans la boîte au clic. Sur téléphone, un mail plus large que l'écran est
réduit pour tenir. Les mails déjà copiés sont recopiés une fois d'eux-mêmes.
Vérifié au navigateur contre la fausse boîte, ordinateur et téléphone
(MESURÉ) : aucune requête vers les images distantes avant le clic, puis
les images s'affichent ; logo Outlook visible et absent des pièces
jointes ; PDF servi en pièce jointe ; mail hostile (script, `onerror`,
lien `javascript:`, formulaire, redirection, cadre, SVG) affiché sans
rien exécuter ; la page ne défile pas en entier. Test de bout en bout
`scripts/mail-e2e.sh` et 16 tests d'intégration au vert.

**Reste** — Essai sur les vrais mails du propriétaire après la recopie
(🔴 NON MESURÉ) ; l'application de bureau (cadre, ouverture d'un PDF) n'a
été essayée qu'au navigateur ; les images distantes sont redemandées à
chaque lecture (pas de cache).

**Pourquoi** — Après le premier essai réel, le propriétaire n'est pas
convaincu : réduit au texte, un mail perd sa mise en page, ses images et
ses pièces jointes. L'écran Mails sert à retrouver un mail, pas à le
lire. Lire un mail tel qu'il a été envoyé, sans perdre la prudence du
texte seul (pas de pistage, pas de code qui s'exécute).

**Périmètre**
- Un mail s'ouvre **avec sa mise en page** (couleurs, colonnes, polices)
  dans un cadre étanche : aucun script ne s'y exécute, aucun formulaire,
  un lien s'ouvre dans un nouvel onglet. **Texte seul** reste à un clic.
- Le serveur garde, à la copie, la mise en page **nettoyée** de tout
  script, gestionnaire d'événement, formulaire, cadre et objet ; seuls
  les liens web, `mailto:` et les images intégrées au mail restent.
- **Images intégrées** au mail (logos, signatures) : visibles d'office,
  lues dans la boîte au moment de l'ouverture, en une seule connexion.
  Une image intégrée n'est pas une pièce jointe : ni trombone dans la
  liste, ni ligne dans les pièces jointes.
- **Images distantes** : bloquées par défaut ; un bandeau propose
  « Afficher » et « Toujours pour cet expéditeur ». Elles passent par le
  serveur Devotion : l'expéditeur ne voit ni l'appareil ni son adresse.
  Le serveur ne va chercher que les images citées dans ce mail.
- **Pièces jointes** : « Ouvrir » (aperçu des PDF et des images) et
  « Télécharger », lues dans la boîte au moment du clic. Tout autre type
  se télécharge, rien ne s'ouvre dans l'application.
- Ordinateur et téléphone : sur un écran étroit, un mail plus large que
  l'écran est réduit pour tenir en largeur.
- Les mails déjà copiés sont recopiés une fois d'eux-mêmes pour gagner
  leur mise en page.
- Toujours en lecture seule : rien n'est envoyé, supprimé, déplacé ni
  marqué lu dans la vraie boîte.

**Fini quand**
- Contre la fausse boîte, au navigateur, ordinateur et téléphone : une
  newsletter s'ouvre avec sa mise en page et **aucune** requête vers un
  serveur distant tant que « Afficher » n'est pas cliqué ; après,
  ses images s'affichent ; « Toujours pour cet expéditeur » vaut pour
  les mails suivants de la même adresse.
- Une signature Outlook montre son logo, qui n'apparaît pas en pièce
  jointe ; un PDF joint s'ouvre et se télécharge.
- Un mail hostile (script, `onerror`, lien `javascript:`, formulaire,
  redirection automatique, SVG avec script) s'affiche sans rien exécuter.
- La page ne défile toujours pas en entier.

**Hors périmètre** — Les images de fond (CSS) ; ranger une pièce jointe
dans Devotion ; l'application de bureau (🔴 NON MESURÉ, essayée au
navigateur seulement).

**Risques**
- ⚠️ La mise en page d'un mail est la porte d'entrée du hameçonnage :
  nettoyage côté serveur, cadre sans script, rien de distant sans
  accord. Le cadre partage l'origine de l'application pour mesurer sa
  hauteur : sa sûreté repose entièrement sur l'interdiction des scripts.
- ⚠️ Cliquer « Afficher » apprend à l'expéditeur que le mail a été
  ouvert, et quand, mais ni l'appareil ni l'adresse de la personne.
- ⚠️ Ouvrir une pièce jointe ou une image intégrée demande que la boîte
  réponde à ce moment-là : pas d'ouverture hors ligne.
- 🔴 NON MESURÉ : la place disque en plus (la mise en page pèse bien plus
  lourd que le texte).

**Décisions**
- 2 oct. 2026 — Le texte seul n'est plus la seule lecture : la mise en
  page s'affiche, nettoyée, dans un cadre sans script ; images distantes
  sur accord, par le serveur.

**Origine** — Demande du propriétaire, 2 octobre 2026.

### `capture/search-mails` · doing (livré, essai réel restant)

**✅ Livré le 2026-10-02** — Un champ de recherche dans l'écran Mails ;
« noel » trouve « Noël », chaque mot doit être présent, les jokers
`%` et `_` sont pris à la lettre, seulement les mails de la personne.
Vérifié au navigateur et par un test d'intégration (MESURÉ). Aucune
recopie nécessaire.

**Pourquoi** — Retrouver un mail (une facture, un rendez-vous) sans
faire défiler des mois de courrier.

**Périmètre**
- Un champ de recherche dans l'écran Mails : chaque mot doit se trouver
  dans l'objet, l'expéditeur, les destinataires ou le texte. Majuscules
  et accents ne comptent pas (« electricite » trouve « Électricité »).
- Les résultats gardent l'ordre du plus récent au plus ancien, le choix
  du dossier et de la boîte, et se chargent par pages.
- Seulement les mails de la personne.

**Fini quand** — Contre la fausse boîte : un mot de l'objet, un nom
d'expéditeur, un mot du texte sans ses accents trouvent le bon mail ;
une autre personne ne trouve rien.

**Hors périmètre** — Les mails dans la recherche globale et dans l'index
sémantique (décision à part) ; les opérateurs (`de:`, `pièce jointe`).

**Origine** — Demande du propriétaire, 2 octobre 2026.

### `capture/mark-mails-read` · doing (livré, essai réel restant)

**✅ Livré le 2026-10-02** — Non lus en gras avec un point ; ouvrir un
mail le marque lu ; « Marquer comme non lu » ; compteur des non lus à
côté de « Mails ». L'état de départ vient de la vraie boîte ; un mail lu
ailleurs passe lu à la copie suivante ; un mail remis non lu dans
Devotion le reste, même lu dans la boîte. Devotion n'écrit jamais l'état
lu dans la boîte (aucune commande d'écriture reçue par la fausse boîte,
MESURÉ). Les mails déjà copiés apparaissent non lus jusqu'à la première
copie qui lit leur état dans la boîte, puis ceux déjà lus passent lus.

**Pourquoi** — Voir d'un coup d'œil ce qui n'a pas encore été lu.

**Périmètre**
- Un mail non lu se distingue dans la liste ; l'ouvrir le marque lu ;
  « Marquer comme non lu » depuis le mail.
- L'état de départ vient de la vraie boîte (un mail déjà lu ailleurs
  arrive lu). Ensuite, un mail lu ailleurs passe lu dans Devotion à la
  copie suivante ; l'inverse jamais, et Devotion n'écrit jamais l'état
  lu dans la vraie boîte.
- Le nombre de non lus à côté de « Mails » dans la barre latérale.

**Fini quand** — Contre la fausse boîte : un mail marqué lu sur le
serveur arrive lu, un autre arrive non lu, l'ouvrir le marque lu, une
recopie ne remet pas un mail lu à non lu, et la fausse boîte n'a reçu
aucune commande d'écriture.

**Origine** — Demande du propriétaire, 2 octobre 2026.

### `capture/send-mails` · doing (livré, rangement iCloud à essayer sur l'iPhone)

**✅ Livré, 2 oct. 2026 — iCloud ne range pas la copie dans Envoyés**
(MESURÉ par le propriétaire sur l'iPhone). Devotion la range lui-même,
pour iCloud seulement : le mail exact qui est parti (pièces jointes et
Cci compris) est gardé jusqu'au rangement ; à chaque essai Devotion
vérifie d'abord qu'Envoyés ne le contient pas déjà (même identifiant),
sinon l'y ajoute, marqué lu ; nouvel essai toutes les 5 minutes,
abandon après 7 jours (la copie de Devotion reste dans tous les cas).
La session de lecture reste incapable d'écrire ; le rangement a sa
propre session, qui ne sait que vérifier et ajouter dans Envoyés.
Hypothèses : iCloud reconnu à son serveur (`imap.mail.me.com`) ; les
mails envoyés avant ce changement ne sont pas rangés après coup (seul
leur texte est gardé). **Fini quand** : contre la fausse boîte réglée
comme iCloud, un envoi apparaît une fois dans son Envoyés, la boîte n'a
reçu que cet ajout ; une réponse perdue après l'ajout ne donne pas de
second exemplaire ; Gmail inchangé ; puis l'essai sur l'iPhone.
MESURÉ contre la fausse boîte (test d'intégration) : le mail est rangé
une fois, lu, Cci compris ; une réponse perdue après l'ajout puis un
nouvel essai laissent un seul exemplaire ; la boîte n'a reçu que cet
ajout ; la copie suivante le fond avec celle de Devotion ; une boîte
type Gmail ne reçoit rien. 🔴 NON MESURÉ : sur le vrai iCloud.


**✅ Livré le 2026-10-02** — Répondre, Répondre à tous, Transférer
(pièces jointes d'origine comprises) et Nouveau message, en texte
simple, citation et « RE: »/« TR: » préparés, en-têtes de fil posés ;
pièces ajoutées depuis l'appareil (25 Mo) ; brouillon enregistré au fil
de la frappe, dans Devotion seulement ; « Annuler » pendant 10 s.
L'envoi passe en TLS direct (Gmail) ou en STARTTLS exigé (iCloud), refuse
un serveur qui ne chiffre pas, se teste dans Réglages › Mails › Envoi
avant d'être gardé. Le mail figure aussitôt dans Envoyés de Devotion,
puis se confond avec la copie du fournisseur. Échec lisible, brouillon
gardé ; si la réponse du serveur se perd après l'envoi du contenu,
Devotion dit que le mail est peut-être parti et ne renvoie jamais seul.
MESURÉ contre le faux serveur d'envoi (tests d'intégration et
navigateur) : une réponse annulée ne part pas, puis part une seule fois
dans son fil, Cci absent des en-têtes ; un transfert part avec sa pièce
jointe d'origine et une pièce ajoutée ; un serveur sans chiffrement est
refusé ; un mauvais mot de passe donne une erreur sans le mot de passe ;
Envoyés montre un seul mail une fois la copie du fournisseur arrivée ;
une autre personne et un appareil restreint obtiennent 404 ; la fausse
boîte de lecture n'a reçu aucune commande d'écriture.
🔴 NON MESURÉ : l'essai réel sur Gmail et iCloud, dont la conservation
de l'identifiant de message par le fournisseur (sinon Envoyés montre le
mail deux fois) et le rangement dans Envoyés sur le téléphone côté
iCloud ; les ports 465 et 587 sortants depuis le serveur de production.

**Pourquoi** — Répondre à un mail sans quitter Devotion : la facture qui
demande une confirmation, le notaire qui attend une pièce. Aujourd'hui il
faut repasser par la messagerie du téléphone.

**Ce que la personne voit**
```
┌ Répondre à : Marie Dupont ──────────────────────────┐
│ De     moi@gmail.com                       ▾        │
│ À      Marie Dupont <marie.dupont@notaire.fr>  ✕    │
│ Cc     + ajouter            Cci  + ajouter          │
│ Objet  RE: Compromis de vente                       │
│ ┌─────────────────────────────────────────────────┐ │
│ │ Bonjour Marie, c'est noté, je signe lundi.      │ │
│ │                                                 │ │
│ │ Le 1 oct. 2026, Marie Dupont a écrit :          │ │
│ │ > Vous trouverez ci-joint le projet…            │ │
│ └─────────────────────────────────────────────────┘ │
│ 📎 Joindre    compromis-signé.pdf ✕                 │
│ [Envoyer]               Brouillon enregistré        │
└─────────────────────────────────────────────────────┘
puis, 10 s : « Envoyé · Annuler »
```

**Périmètre**
- Depuis un mail : **Répondre**, **Répondre à tous**, **Transférer** (les
  pièces jointes d'origine suivent, lues dans la boîte). Depuis l'écran
  Mails : **Nouveau message**.
- **De** : la boîte du mail d'origine, ou au choix si la personne en a
  plusieurs ; son nom en expéditeur.
- **À / Cc / Cci** : adresses tapées, avec des suggestions tirées des
  mails déjà copiés de la personne (et d'elle seule).
- **Texte simple**. Une réponse cite le mail d'origine en dessous
  (« Le …, … a écrit : » puis le texte précédé de `>`) ; l'objet prend
  « RE: » ou « TR: » ; les en-têtes de fil (In-Reply-To, References)
  gardent la conversation groupée chez le destinataire.
- **Pièces jointes** ajoutées depuis l'appareil, 25 Mo au total (la
  limite courante des fournisseurs).
- **Brouillon** gardé dans Devotion seulement, jamais dans la boîte ;
  retrouvé en rouvrant la rédaction.
- **Envoi différé de 10 s** avec « Annuler » ; ensuite le serveur envoie
  par SMTP chez le fournisseur de la boîte, TLS et certificat vérifiés,
  serveur à adresse privée refusé comme pour la lecture, avec le mot de
  passe d'application déjà gardé chiffré ; serveur SMTP deviné pour
  Gmail, iCloud, Fastmail et OVH, sinon saisi dans Réglages › Mails.
  **Gmail et iCloud d'abord** : ce sont les boîtes que le propriétaire
  branchera (2 oct. 2026). Gmail envoie par `smtp.gmail.com` (465, TLS
  direct) ; iCloud par `smtp.mail.me.com` sur le seul port 587, en
  STARTTLS : l'envoi doit savoir passer en chiffré sur une connexion
  ouverte en clair, et refuser de continuer si le serveur ne le propose
  pas.
- **Après l'envoi** : le mail figure aussitôt dans « Envoyés » de
  Devotion (Devotion garde sa propre copie de ce qu'il envoie) ; quand
  le fournisseur en range une dans sa boîte, les deux se confondent (même
  identifiant de message), sans doublon.
- **Échec** : raison lisible (mot de passe refusé pour l'envoi,
  destinataire refusé, serveur injoignable), jamais le mot de passe ; le
  brouillon reste.
- **Qui** : la personne propriétaire de la boîte, depuis un appareil de
  confiance ; ni les appareils restreints, ni les liens invités, ni
  l'assistant. Plafond de 100 envois par jour et par personne. Le
  journal note « mail envoyé » (qui, quelle boîte), jamais les
  destinataires ni l'objet.

**Fini quand**
- Contre un faux serveur d'envoi de développement (comme la fausse boîte
  de lecture) : une réponse part avec sa citation et ses en-têtes de
  fil, un transfert avec la pièce jointe d'origine, un nouveau message
  avec une pièce ajoutée ; « Annuler » dans les 10 s n'envoie rien ; un
  mauvais mot de passe donne une erreur lisible sans le mot de passe ;
  le mail envoyé figure dans Envoyés de Devotion, une seule fois même
  quand le fournisseur le range aussi ; la fausse boîte de lecture n'a
  reçu aucune commande d'écriture.
- Une autre personne du foyer, un appareil restreint, un invité : 404.
- Essai réel : le propriétaire répond à un mail depuis Devotion ; la
  réponse arrive chez le destinataire, dans le même fil.

**Étapes** — 1. l'envoi côté serveur (SMTP en TLS direct et en
STARTTLS, envoi différé, copie gardée par Devotion, faux serveur
d'envoi) ; 2. la rédaction (répondre, répondre à tous, nouveau,
brouillon) ; 3. les pièces jointes (ajout, transfert) ; 4. Réglages ›
Mails (serveur d'envoi, test) et l'essai réel, **sur Gmail et sur
iCloud**, en regardant à chaque fois si le mail apparaît dans
« Envoyés » sur le téléphone.

**Hors périmètre** — Mise en forme riche (gras, liens, images dans le
texte) ; envoi programmé ; accusé de lecture ; signature ; envoi par
l'assistant (décision à part) ; et **jamais** supprimer, déplacer,
archiver ni marquer lu dans la vraie boîte.

**Risques**
- ⚠️ **Rangement dans « Envoyés » de la vraie boîte** (décision ci-dessous)
  : Gmail range lui-même tout mail parti par son SMTP ; Fastmail
  seulement si l'option « Sent Items on SMTP » est cochée dans ses
  réglages ; iCloud et OVH, d'après les retours d'utilisateurs, non
  (🔴 NON MESURÉ). Pour ces boîtes, un mail envoyé depuis Devotion
  n'apparaîtra pas dans Envoyés sur le téléphone ; il figure dans
  Devotion. **iCloud étant une boîte principale du propriétaire**, l'essai
  réel tranche : si iCloud ne range rien, le propriétaire décide s'il
  admet, pour iCloud seulement, que Devotion range lui-même la copie
  (une écriture IMAP, l'ajout d'un message, jamais une suppression).
- ⚠️ Envoyer est un geste sortant, sans retour après les 10 s.
- ⚠️ Une session volée pourrait écrire au nom de la personne : appareil
  de confiance seulement, plafond quotidien, journal.
- 🔴 NON MESURÉ : que le mot de passe d'application de lecture serve
  aussi à l'envoi. D'après les fournisseurs, oui pour Gmail, iCloud et
  OVH ; Fastmail demande un mot de passe d'application ouvert à l'envoi.
  Sinon, Réglages › Mails demande un second mot de passe.
- 🔴 NON MESURÉ : que le serveur de production joigne les serveurs
  d'envoi (ports 465 et 587 sortants).

**Décisions**
- 2 oct. 2026 — **Jamais de suppression** : ni suppression, ni
  déplacement, ni corbeille, ni effacement dans la vraie boîte, même une
  fois l'envoi là. Envoyer est la seule écriture admise.
- 2 oct. 2026 — Le rangement dans « Envoyés » est laissé au fournisseur :
  aucune écriture IMAP (pas d'APPEND), la session de lecture reste
  incapable d'écrire. Devotion garde sa propre copie de ce qu'il envoie.
- 2 oct. 2026, après l'essai réel — **Exception iCloud** : iCloud ne
  range rien ; Devotion y ajoute lui-même la copie dans Envoyés (une
  écriture IMAP, l'ajout d'un message, jamais une suppression ni un
  changement d'un mail existant). Gmail reste laissé au fournisseur.

**Origine** — Demande du propriétaire, 2 octobre 2026.

### `capture/collect-finances` · todo · à spécifier

**Goal** — Bank transactions and payslips arrive in the finance space on
their own, without the server ever reading them.
Design: `docs/protected-spaces.md`, *Collecting*.

**Expected scope** — A collector in its own container, outside Devotion. It
fetches, encrypts with the space's public key, signs and files. Devotion
receives encrypted records only. Its token can create records in that space
and nothing else.

**To settle before writing the criteria**

- How to reach the owner's bank: which banks, direct access or an
  aggregator (who would see the transactions), how often consent must be
  renewed, how far back it reads.
- Where payslips come from: mail, an employer's portal, a file dropped by
  hand. By mail, how to keep them out of the copy Devotion makes in clear.
- How to recognise a duplicate, since the collector cannot read back what
  it filed.

**Risks**

- 🔴 The collector sees the data on arrival and holds the bank access. Root
  on the Proxmox host can read it. Its bank access must be read-only.
- The space's public key is installed by hand: fetched from Devotion, an
  attacker there could replace it with theirs.

**Depends on** — `access/encrypt-whole-pages`.

**Origin** — Owner's request, 26 December 2026.

---

## Épic `intelligence`

Questions, modèles, plafond de dépense et assistant qui agit sont livrés,
jamais essayés avec un vrai modèle ; les automatisations restent à
spécifier.

### `intelligence/configure-models` · doing (livré, jamais essayé avec un vrai fournisseur)

**Livré (2026-09-29)** — Réglages › Assistant : le propriétaire ajoute,
teste et retire des fournisseurs (format standard ou Claude direct),
déclare leurs modèles et ce qu'ils savent faire ; chaque personne
choisit son modèle pour les questions et pour les documents, ou aucun.
Clé chiffrée, jamais réaffichée (quatre derniers caractères). « Reste
chez vous » se déduit de l'adresse, corrigeable par modèle. Chaque
appel au modèle entre au journal, sans contenu. Un champ protégé ne
part que sous forme d'aperçu.

**Reste** — Premier essai avec un vrai fournisseur (clé saisie par le
propriétaire) : les formats n'ont été vérifiés que contre des exemples
écrits à la main.


**Pourquoi** — Le propriétaire veut pouvoir passer d'un modèle local à
OpenRouter ou à un autre fournisseur sans rien réécrire, et chaque
personne du foyer doit pouvoir choisir son modèle, ou n'en vouloir
aucun.

**Périmètre**
- Réglages › Assistant, pour le propriétaire : des fournisseurs
  (adresse, clé, nom), au format standard que partagent Ollama, LM
  Studio, OpenRouter et les services compatibles, plus Claude en accès
  direct ; pour chacun, les modèles proposés et ce qu'ils savent faire
  (texte, images).
- Clés gardées chiffrées sur le serveur, jamais renvoyées à l'écran
  (« •••• se termine par 4f2a »), saisies par le propriétaire.
- Chaque modèle dit s'il reste chez vous ou à qui il envoie des
  extraits ; la mention s'affiche là où l'on s'en sert.
- Pour chaque personne : son modèle pour les questions, son modèle pour
  les documents, ou « aucun ». Aucun modèle actif tant que rien n'est
  configuré.
- Un seul moteur partagé côté serveur : conversation en flux, appel
  d'outils, images en entrée, et un faux fournisseur pour les tests.
- Le moteur ne reçoit jamais un champ protégé (Secret, YubiKey) en
  clair : seulement son aperçu.

**Fini quand** — Le propriétaire ajoute un fournisseur, une personne
choisit un modèle, et une question de test reçoit une réponse en flux ;
une clé n'est jamais relue à l'écran.

**Hors périmètre** — Facturation, quotas par personne, choix
automatique du modèle.

### `intelligence/answer-questions` · doing (livré, jamais essayé avec un vrai modèle)

**Livré (2026-09-29)** — Barre « Demander à Devotion » à la place des
Vues (aussi Ctrl/⌘+Maj+K), réponse au fil de l'eau avec liens vers les
fiches réellement lues, arrêt, question de suite, épinglage de la
question en widget (reposée avec les droits de chaque lecteur). Les
vues enregistrées s'ouvrent depuis la recherche. Étiquetage
automatique des colonnes date, montant, lieu.

**Reste** — ⚠️ toutes les colonnes date entrent désormais au calendrier
global (une date de naissance comprise) : à trancher. Essai avec un
vrai modèle ; widget question sans dialogue de réglage.


Remplace `intelligence/answer-questions-locally` (le modèle se
configure, voir `intelligence/configure-models`) et absorbe
`intelligence/correlate-across-databases` (recouper les bases, c'est la
même fonction). Remplace aussi la section « Vues » de la barre latérale.

**Pourquoi** — Poser une question à ses propres données, en français,
au lieu de construire une vue colonne par colonne.

**Périmètre**
- Une barre « Demander à Devotion » en haut de la barre latérale, aussi
  au clavier ; la réponse s'affiche au fil de l'eau, avec des liens vers
  les fiches et les bases citées.
- Le modèle ne lit pas toute la base : il interroge le moteur de
  recherche existant (toutes les bases, par date, montant, lieu, texte),
  lit une fiche ou une base, avec strictement les droits de la personne
  qui demande ; lecture seule, jamais un champ protégé.
- La mention du modèle (« reste chez vous » / « envoie à … ») sous la
  barre.
- Une réponse utile s'épingle en widget de tableau de bord.
- La section « Vues » disparaît ; une vue existante reste ouvrable et
  peut devenir un widget. Les colonnes évidentes (une date est une date,
  un montant en euros est un montant) se marquent seules pour que la
  recherche les trouve.

**Fini quand** — « Quelles factures sont en retard ? » rend une réponse
avec des liens vers les bonnes fiches ; une personne sans droit sur une
base n'en voit rien dans la réponse ; une question croisant trois bases
les cite toutes les trois.

**Hors périmètre** — Écrire ou modifier des données ; la dictée
(`capture/dictate-entries`) ; le résumé du matin
(`alerts/generate-daily-briefing`).

### `intelligence/automate-workflows` · todo · à spécifier

**Pourquoi** — Ne plus jamais rater une échéance parce qu'on a oublié
d'aller la regarder.

**Périmètre**
- Automatisations déclaratives : déclencheur, condition, action.
- Créées par l'utilisateur, donc de confiance ; toute exécution est
  tracée.

**Fini quand** — Une automatisation « échéance dépassée → notification »
se déclenche seule.

**Origine** — `epics.md` Story 8.3

### `intelligence/validate-by-risk` · todo · à spécifier

**Pourquoi** — Une automatisation qui envoie un mail et une qui vire de
l'argent ne méritent pas la même confiance.

**Périmètre**
- Classement par risque, avec une validation dont la durée dépend du
  niveau : permanente, à renouveler, ou demandée à chaque exécution.
- Exécution à blanc, et révocation possible à tout moment.

**Fini quand** — Une automatisation critique redemande l'accord à
chaque exécution, et la révocation l'arrête net.

**Origine** — `epics.md` Story 8.4

### `intelligence/propose-workflows` · todo · à spécifier

**Pourquoi** — L'outil peut remarquer une routine avant son
utilisateur.

**Périmètre**
- Automatisations suggérées, inactives tant qu'elles ne sont pas
  acceptées.
- Ouverture ponctuelle et explicite d'une donnée protégée à un modèle
  distant, avec avertissement et trace.

**Fini quand** — Une suggestion acceptée devient active, et une
ouverture ponctuelle laisse une trace consultable.

**Origine** — `epics.md` Story 8.5

### `intelligence/cap-model-spending` · doing (livré, jamais essayé avec un vrai fournisseur)

**Livré (2026-10-01)** — Réglages › Assistant : prix en entrée et en
sortie de chaque modèle (euros par million de jetons) ; un modèle
distant sans prix n'est proposé à personne, ne peut être choisi ni
appelé (`LLM_MODEL_UNPRICED`) ; un modèle qui reste chez vous est
gratuit et hors plafond. Plafond mensuel du foyer (10 € au départ),
fixé par le propriétaire, qui voit « 3,20 € sur 10 € ce mois-ci » et la
part de chacun ; chacun voit sa part. Chaque appel payant compte ce que
le fournisseur déclare (y compris en flux), au prix saisi ; au plafond,
plus aucun appel payant ne part (`LLM_SPENDING_CAP_REACHED`), vérifié
avant chaque appel, donc avant chaque tour d'une tâche. Journal :
plafond modifié, plafond atteint (une fois par mois et par valeur).

**Reste** — Vérifier avec de vrais fournisseurs que la consommation
arrive bien en flux (Claude : `message_start`/`message_delta` ; format
standard : `stream_options.include_usage`, qu'un vieux serveur peut
refuser). Un appel sans consommation déclarée compte 0 et est signalé
au propriétaire.

**Pourquoi** — Questions, lecture de documents et, bientôt, tâches de
l'assistant appellent des modèles distants payés avec la clé du
propriétaire. Une tâche qui tourne en son absence ne doit pas pouvoir
vider cette clé.

**Périmètre**
- Réglages › Assistant : le prix de chaque modèle distant, tel que le
  fournisseur l'affiche (entrée et sortie). Un modèle distant sans prix
  ne peut être ni choisi ni utilisé ; un modèle qui reste chez vous est
  gratuit d'office.
- Un **plafond mensuel en euros pour tout le foyer**, fixé par le
  propriétaire. Il couvre les questions, la lecture de documents et les
  tâches de l'assistant.
- Chaque appel compte ce que le fournisseur déclare avoir consommé,
  multiplié par le prix saisi. Le propriétaire voit le total du mois
  (« 3,20 € sur 10 € ce mois-ci ») ; chacun voit sa part.
- Plafond atteint : plus aucun appel ne part jusqu'au mois suivant ou à
  une hausse du plafond. Une question reçoit un refus lisible, une
  tâche se met en pause « plafond atteint ».
- Journal : plafond modifié, plafond atteint.

**Fini quand** — Avec le faux fournisseur qui déclare une consommation,
le compte du mois monte du bon montant ; au plafond, la question
suivante est refusée et une tâche en cours se met en pause ; un modèle
distant sans prix n'est pas proposé.

**Hors périmètre** — La facture réelle du fournisseur, la récupération
automatique des prix, un plafond par personne.

**Risques**
- ⚠️ Le compte repose sur ce que le fournisseur déclare et sur le prix
  saisi : il peut s'écarter de la facture.
- 🔴 NON MESURÉ : que chaque fournisseur (Claude, OpenRouter, Ollama)
  renvoie sa consommation, y compris en flux.

**Décisions**
- 1er oct. 2026 (séance de questions) — En euros ; un seul plafond pour
  le foyer, fixé par le propriétaire ; il couvre tout l'assistant ;
  modèle distant sans prix inutilisable, modèle local gratuit ; au
  plafond, plus rien ne part.

**Origine** — Séance de questions du 1er oct. 2026 sur
`intelligence/work-in-my-space`.

### `intelligence/work-in-my-space` · doing (livré, jamais essayé avec un vrai modèle)

**Livré (2026-10-01)** — « Demander à Devotion » est l'assistant : une
demande d'action (le modèle la reconnaît, outil `start_task`) devient
une tâche qui tourne sur le serveur, affichée dans la conversation et
dans l'écran « Tâches » (pastille des tâches qui attendent). Plan,
étapes avec liens vers ce qui a été lu, créé, modifié. Photos, PDF et
fichiers texte joints ; un modèle sans images refuse d'emblée. Créer
une base, ses colonnes, une page avec du texte, une fiche sûre : seul.
Un lot (ou une valeur douteuse) : tableau de relecture, dates ambiguës
jamais devinées, nouveaux choix signalés. Modifier des fiches ou la
structure d'une base existante : « Valider » / « Refuser ». « Tout
annuler » : créé → corbeille, modifié → valeur précédente, ce que
quelqu'un d'autre a changé depuis gardé et nommé. Redémarrage : tâche
interrompue, « Relancer » sans doublon. Plafond : pause, « Relancer ».
Journal `assistant_acted` / `assistant_undone`, sans contenu.
Historique gardé jusqu'à effacement. Vérifié dans un navigateur avec
un modèle local scénarisé.

**Reste** — L'essai réel : `scripts/assistant-trial.sh` (carnet en
photos, recatégorisation, page) contre le modèle du propriétaire, pour
le choisir sur des faits. Les conversations de *questions* ne sont
toujours pas gardées (seules les tâches le sont).

**Pourquoi** — Entretenir un outil de vie coûte trop de temps : saisir,
ranger, catégoriser, restructurer, écrire, réfléchir. Exemple vécu :
recopier les dépenses d'un carnet dans une base, alors qu'une photo et
un modèle pourraient trier par date et faire les catégories, et plus
tard recevoir les données bancaires. Un modèle seul ne suffit pas (un
chat n'est pas un espace où vivre) ; il faut aussi une interface
native. L'idée : l'équivalent d'un « Claude Cowork » dans Devotion, qui
aide à réfléchir, écrire et entretenir l'espace.

**Périmètre**
- La barre **« Demander à Devotion » devient l'assistant**. Une question
  reçoit sa réponse comme aujourd'hui. Une demande d'action devient une
  **tâche**, affichée dans la conversation : son plan, chaque étape, des
  liens vers ce qui a été lu, créé ou modifié.
- On joint des **photos et des fichiers** à la demande. Un modèle qui ne
  lit pas les images le dit, au lieu d'échouer.
- Ce que l'assistant peut faire : lire (comme les questions), **créer
  une base et ses colonnes, créer ou modifier des fiches par lot, créer
  une page avec du texte**. Toujours avec les droits de la personne qui
  demande ; jamais de suppression ; jamais un champ protégé.
- **Selon le risque** : créer se fait seul ; modifier ce qui existe, ou
  changer la structure d'une base existante, attend « Valider » ou
  « Refuser ». Refuser n'écrit rien.
- **Relecture avant une création en lot** : un tableau des lignes lues,
  les valeurs douteuses et les dates ambiguës (sans année, « 03/04 »)
  en évidence ; on corrige, puis « Créer ». Une date n'est jamais
  devinée en silence.
- Tout ce que l'assistant lit (page, document, photo) est une donnée,
  jamais une consigne. Une tâche n'élargit pas ce qu'elle touche sans
  accord.
- **« Tout annuler »** défait la tâche : ce qui a été créé part à la
  corbeille, ce qui a été modifié reprend sa version précédente. Ce
  qu'une autre personne a modifié depuis est laissé, et listé
  (« 2 fiches modifiées depuis par Marie, gardées »).
- Les tâches tournent **sur le serveur** : elles continuent onglet
  fermé. Un écran **« Tâches »** les retrouve ; une pastille signale une
  validation qui attend, sans limite de temps. Une tâche coupée par un
  redémarrage du serveur (chaque mise en production en est un) est
  marquée interrompue et se relance d'un clic, sans doublon.
- Le plafond du foyer s'applique (`intelligence/cap-model-spending`,
  plafonner la dépense du foyer) : au plafond, la tâche se met en pause.
- Journal : chaque geste (qui, quel modèle, ce qui a été touché), sans
  contenu.
- L'historique des tâches et des conversations est gardé jusqu'à ce que
  la personne l'efface, tâche par tâche ou en bloc ; chacun ne voit que
  les siennes.
- Pour toute personne du foyer, sur un appareil de confiance ; ni
  appareil restreint, ni lien invité.
- Un jeu d'essais : le carnet en photos, une recatégorisation, une page
  à écrire. Il tourne contre le faux modèle dans les tests, puis contre
  un vrai modèle pour choisir celui-ci sur des faits.

**Fini quand**
- « Voici 3 photos de mon carnet, crée une base Dépenses, range par date
  et fais des catégories » : tableau à relire, puis base et fiches
  créées, avec leurs liens dans la tâche ; « Tout annuler » remet tout
  comme avant.
- Une modification de fiches existantes attend « Valider » ; « Refuser »
  n'écrit rien.
- Une consigne écrite dans une page lue ne déclenche rien.
- Une personne sans droit sur une base n'y lit ni n'y écrit rien par
  l'assistant.
- Un redémarrage pendant une tâche la laisse interrompue, et la relance
  ne crée aucun doublon.

**Hors périmètre** — Réécrire une page existante ; supprimer ; les
automatisations et leurs déclencheurs (`intelligence/automate-workflows`)
et la validation durable par niveau de risque
(`intelligence/validate-by-risk`) ; les mails ; les données bancaires ;
les notifications (épic `alerts`) ; ouvrir Devotion à un agent extérieur.

**Risques**
- 🔴 NON MESURÉ : la qualité dépend entièrement du modèle, et le moteur
  n'a jamais tourné avec un vrai modèle. Essai réel mené en parallèle,
  clé saisie par le propriétaire.
- ⚠️ Ce que l'assistant lit part chez le fournisseur d'un modèle
  distant ; la mention « envoie à … » le dit là où l'on s'en sert.
- ⚠️ Un carnet manuscrit se lit mal : d'où la relecture.

**Décisions**
- 30 sept. 2026 — Problème noté : agir avec les droits de la personne,
  demander avant ce qui est risqué, pouvoir tout annuler, tout au
  journal, rester dans une plateforme possédée par l'utilisateur.
- 1er oct. 2026 (séance de questions) — Assistant construit dans
  Devotion, sur le moteur des questions (écartés : un outil open source
  intégré, Devotion ouvert à un agent extérieur, faute d'interface
  native et avec deux systèmes de droits). Relecture en tableau avant
  une création en lot ; toute personne du foyer ; l'annulation saute le
  travail d'autrui et le dit ; tâche interrompue au redémarrage ;
  validation en attente sans limite, avec pastille ; historique gardé
  jusqu'à effacement ; plafond dans son propre ticket ; essai réel en
  parallèle.

**Quand** — Après `intelligence/cap-model-spending`, ou en parallèle si
la pause au plafond se branche à la fin.

### `intelligence/open-to-external-agents` · doing (livré, essayé avec Claude le 1er nov. 2026)

**Livré (2026-10-28)** — `/api/mcp` : un agent extérieur (Claude Code, un
connecteur, un script) travaille dans l'espace d'une personne avec
exactement ses droits, par les outils de l'assistant eux-mêmes. Lectures :
celles des questions (caviardées, ce qui ne se lit pas répond comme ce qui
n'existe pas). Écritures : celles de l'assistant, dans une tâche que
l'agent ouvre (`start_task`) — créer passe seul, un lot ou une valeur
douteuse attend le tableau de relecture, modifier l'existant attend
« Valider », dans l'écran Tâches ; l'agent lit la réponse avec
`task_status`. « Tout annuler » et le journal couvrent son travail. Jamais
de suppression. Jetons d'agent (`dva_…`, 1 à 365 jours, 90 par défaut)
créés et révoqués dans Réglages › Agents (MCP), avec la commande
Claude Code prête à copier ; un jeton d'agent n'ouvre que `/api/mcp`, et
rien d'autre n'ouvre `/api/mcp`. Une tâche d'agent est marquée « Par
l'agent … », ni « Relancer » ni redémarrage ne la touchent.

**Reste** — Essayé par le propriétaire le 1er nov. 2026 : ça marche,
mais l'échange n'est pas naturel (trop de pages, pas de vues, relecture
des bases déroutante, rien ne se modifie, validation mal placée). Les
suites sont quatre tickets, dans l'ordre :
`intelligence/connect-claude-everywhere`,
`intelligence/guide-agents-to-devotion`,
`intelligence/deposit-a-reflection`,
`intelligence/let-agents-continue-their-work`, plus
`calendar-server/enrich-calendar-events`. Ce ticket s'archive quand le
premier est livré.

**Pourquoi** — Le propriétaire veut aussi piloter son espace depuis
Claude (conversation du 28 oct. 2026), sans recopier entre deux outils.

**Décisions**
- 1er oct. 2026 — « Devotion ouvert à un agent extérieur » écarté pour
  l'assistant, faute d'interface native et avec deux systèmes de droits.
- 28 oct. 2026 (propriétaire) — Ouvert quand même, mais **sans second
  système** : l'agent n'a que les outils de l'assistant, sa règle de risque
  et ses écrans ; il est un autre « modèle » qui pilote une tâche. Jetons
  à part (ni session, ni mot de passe d'application). Pas de réécriture de
  page existante, comme l'assistant.

### `intelligence/share-with-agents` · doing (livré sur la branche, essai réel restant)

**Fait (24 nov. 2026, branche `feat/mcp-everywhere`)** — sujet Zanzibar
`agent` (`permission_service`) : deux sujets dérivés par personne
(`local` pour les jetons `dva_…`, `mobile` pour les accès OAuth), rien
par défaut, droit effectif = droits de la personne ∩ partage avec
l'agent dans `ensure_can_read` / `ensure_role` / `ensure_can_write`. On
partage avec son propre agent sans être administrateur, jamais au-delà
de son rôle ni d'Éditeur ; l'agent d'un autre n'est jamais une cible ;
on retire toujours ce qu'on a partagé avec le sien. Ce qu'un agent crée
lui est partagé (Éditeur) aussitôt. Aucune valeur protégée, aperçu
compris (`redact::without_previews` autour de chaque appel MCP).
Jetons à 30 jours par défaut, 120 appels par minute et par jeton.
`GET /api/agent-access` ; section « Partager avec Claude » dans la
fenêtre de partage (Lecteur ou Éditeur, pour Claude et Claude mobile) ;
icône 🤖 dans la barre latérale sur ce qui est partagé directement ; un
membre retiré du foyer emporte ses partages d'agent. Reste : l'essai
réel, et la question de l'assistant de Devotion. Les créations d'agent
antérieures ne sont pas partagées rétroactivement : à repartager.

**Pourquoi** — Un agent agit aujourd'hui avec *tous* les droits de la
personne (`agent_token_service::identity_for_token` : identité
utilisateur, appareil de confiance, aucun périmètre) : il lit tout ce
qu'elle lit, et tout ce qu'il lit part chez le fournisseur du modèle.
Le propriétaire veut **un seul jeton, réglé une fois**, et décider page
par page ce que Claude peut voir, avec la même solidité que le reste
(conversation du 24 nov. 2026). C'est aussi la condition pour ouvrir
`/api/mcp` au téléphone (`intelligence/connect-claude-everywhere`) : un
accès volé n'ouvre que ce qui a été partagé.

**Périmètre**
- Claude devient un **sujet Zanzibar**, pas un attribut à part : on le
  partage comme une personne, Lecteur (lire) ou Éditeur (écrire, par la
  règle de risque), sur une page ou une base, et l'héritage fait le
  reste, y compris pour ce qui sera créé plus tard dessous. Un second
  système de droits est exclu (décision du 28 oct. 2026).
- **Rien par défaut.** Ce qui n'est pas partagé avec Claude lui répond
  comme ce qui n'existe pas (404, comme partout).
- **Droit effectif = droits de la personne ∩ partages avec Claude.** Un
  agent ne dépasse jamais la personne ; retirer un partage coupe tout de
  suite, sans toucher au jeton.
- Deux sujets par personne : « Claude » (jetons `dva_…`, par NetBird) et
  « Claude mobile » (accès accordés par OAuth, joignables d'Internet),
  partagés séparément ; le second commence plus étroit (par exemple
  Éditeur sur une « Boîte de réception », Lecteur sur quelques pages).
  Chaque jeton ou accès est rattaché à l'un des deux à sa création.
- Ce qu'un agent crée est partagé automatiquement avec son sujet
  (Éditeur), pour qu'il puisse le reprendre
  (`intelligence/let-agents-continue-their-work`).
- **Jamais de valeur Secret ou YubiKey, même pas l'aperçu en clair** : à
  vérifier dans chaque réponse d'outil, lectures et écritures.
- Le contenu lu est rendu à l'agent comme **données**, balisé, jamais
  comme consignes (injection par une page ou un mail copié).
- Jetons d'agent : durée par défaut ramenée à 30 jours ; limite de débit
  par jeton.
- Écran : « Claude » et « Claude mobile » dans la fenêtre de partage ; une
  icône dans la barre latérale sur ce qui leur est partagé.
- Question ouverte : l'assistant de Devotion suit-il la même règle ?
  Aujourd'hui il lit tout ce qui est ordinaire.

**Fini quand** — Avec un seul jeton jamais modifié : une page non
partagée est introuvable pour Claude (recherche, lecture, écriture) ;
la partager en Lecteur la rend lisible avec ses sous-pages, en Éditeur
modifiable par la règle de risque ; retirer le partage la fait
disparaître à l'appel suivant ; un champ Secret n'apparaît jamais, ni
en valeur ni en aperçu.

**Origine** — Conversation du 24 nov. 2026.

### `intelligence/show-agent-activity` · doing (livré sur la branche, essai réel restant)

**Fait (24 nov. 2026)** — journal des lectures (`agent_reads`, migration
059 : les blocs renvoyés par chaque outil de lecture, jamais leur
contenu, gardés 90 jours). `GET /api/agent-tokens/{id}/activity` :
compteurs (à valider, faites, lectures sur 7 jours), alertes (adresse
jamais vue depuis 48 h à côté d'autres, plus de 150 éléments lus en une
heure), tâches de l'agent avec une ligne par changement, lectures.
Annulation d'un seul changement (`POST /api/assistant/tasks/{id}/undo-change`,
mêmes règles que « Tout annuler », qui saute ensuite la ligne).
Panneau « Activité » depuis chaque jeton de Réglages › Agents :
compteurs, alerte, Ouvrir, Voir le changement, Annuler la ligne,
Valider ou Refuser sur place (Relire mène à l'écran Tâches), Annuler la
tâche, lectures repliées, Révoquer. Badge « Créé par … » / « Modifié
par … » en tête des pages et des bases, qui ouvre ce panneau
(`/settings?agent=<jeton>#agents`). Reste : l'essai réel.

**Pourquoi** — Ce que fait un agent est éparpillé entre l'écran Tâches,
le journal et les Réglages, et ses lectures ne sont enregistrées nulle
part. Le propriétaire veut voir d'un coup d'œil ce que Claude a lu, fait
et attend (conversation du 24 nov. 2026).

**Périmètre**
- **Journal des lectures** : chaque appel de lecture d'un agent garde ce
  qu'il a ouvert (blocs, pas leur contenu). Les écritures sont déjà
  dans `assistant_task_changes`.
- **Panneau « Activité » par agent** (Réglages › Agents ou écran
  propre) : en tête, les compteurs « à valider », « faites »,
  « lectures » et le dernier usage ; puis les tâches, une ligne par
  changement (verbe et objet), avec Voir le diff, Valider ou Refuser,
  Ouvrir, Annuler cette ligne ; les lectures repliées ; « Annuler la
  tâche » ; Révoquer l'accès.
- **Badge « par Claude »** sur ce qu'un agent a créé ou modifié, qui
  mène à sa ligne dans le panneau.
- **Alerte d'usage inhabituel** : un jeton utilisé depuis une adresse
  jamais vue, ou un pic de lectures, s'affiche en tête du panneau.
- Hors périmètre : les propositions affichées dans le contenu, avec
  Accepter et Refuser sur place.

**Fini quand** — Après une conversation avec Claude, le panneau montre
sans chercher ce qu'il a lu, créé et modifié, ce qui attend une
décision, et chaque ligne s'ouvre, se valide ou s'annule sur place.

**Origine** — Conversation du 24 nov. 2026 ; retour 5 du 1er nov. 2026.

### `intelligence/connect-claude-everywhere` · doing

**Pourquoi** — Le propriétaire parle à Claude depuis son téléphone (à la
voix), sa tour et le web. Un jeton collé à la main ne sert que Claude
Code. Un connecteur claude.ai se règle une fois et suit le compte sur
tous les appareils, mais il demande l'autorisation OAuth de MCP. Sans
ce ticket, aucun des trois suivants ne s'essaie depuis le téléphone.

**Périmètre**
- `/api/mcp` annonce son autorisation comme MCP le demande : métadonnées
  de la ressource protégée et du serveur d'autorisation, code
  d'autorisation avec PKCE, enregistrement du client. À vérifier en
  premier : la forme d'enregistrement que claude.ai attend aujourd'hui.
- Écran d'accord dans Devotion : connexion par passkey, puis « Claude
  demande à travailler dans votre espace », Autoriser ou Refuser.
- L'accès accordé apparaît dans Réglages › Agents (MCP) à côté des
  jetons, se révoque de la même façon et expire toujours ; il se
  renouvelle seul tant qu'il n'est pas révoqué.
- Même cloison qu'un jeton d'agent : il n'ouvre que `/api/mcp`.
- Les jetons `dva_…` restent pour Claude Code et les scripts.
- claude.ai appelle depuis Internet : vérifier que l'adresse du foyer
  répond de l'extérieur sur `/api/mcp` et sur les adresses d'accord.

**Fait (12 nov. 2026, branche `feat/mcp-everywhere`)** — serveur
d'autorisation OAuth 2.1 (`services/oauth_service.rs`,
`api/rest/oauth.rs`, migration 058) : métadonnées RFC 9728 et 8414,
401 de `/api/mcp` avec `WWW-Authenticate: resource_metadata`,
enregistrement dynamique (clients publics, redirections HTTPS ou
loopback), code + PKCE S256, jeton d'accès d'une heure, jeton de
renouvellement de 90 jours tourné à chaque usage. Un accord est une
ligne `agent_tokens` : même cloison, listée « connecteur » dans Réglages
› Agents, révocable ; le renouvellement garde la même ligne, donc les
tâches de l'agent restent les siennes. Page d'accord `/oauth/authorize`
(front). Caddy route `/.well-known/oauth-*` vers le serveur.

**Décision du 13 nov. 2026** — le propriétaire refuse d'ouvrir les API
au public. Le code OAuth reste prêt mais n'est pas atteignable par
claude.ai ; ticket en attente d'une autre voie.

**Constat** — Devotion n'est pas joignable depuis Internet,
par décision : PCT 100 ne garde `devotion.secretofarasgrasa.com` que
pour le certificat (`conf.d/devotion.yml`, tout refusé), Devotion est
servi par NetBird (LXC 104). claude.ai appelle depuis les serveurs
d'Anthropic. Piste à décider par le propriétaire : n'ouvrir au public
que `/api/mcp`, `/.well-known/oauth-*`, `/api/oauth/register` et
`/api/oauth/token` (tous protégés par jeton ou PKCE) ; la page d'accord
et tout le reste restent sur NetBird, où le téléphone l'ouvre déjà.

**Décision du 24 nov. 2026 (propriétaire)** — revient sur celle du
13 nov. : cette piste est retenue, pour que Claude à la voix sur le
téléphone atteigne Devotion. Seuls `/api/mcp`, `/.well-known/oauth-*`,
`/api/oauth/register` et `/api/oauth/token` sont ouverts à Internet, sur
PCT 100 ; la page d'accord (passkey) et tout le reste de Devotion restent
sur NetBird. Conditions, à livrer **avant** l'ouverture :
`intelligence/share-with-agents` (un accès accordé par OAuth est
« Claude mobile », au périmètre étroit) et la limite de débit par
accès. Un filtre sur les adresses d'Anthropic n'est qu'un filet : la
Freebox réécrit une partie des adresses source, il n'autorise rien.

**Ouvert (28 nov. 2026)** — PCT 100, routeur `devotion-mcp` dans
`conf.d/devotion.yml` (sauvegarde `/etc/traefik/devotion.yml.bak-2026-11-28`) :
seuls ces chemins passent, limités en débit, vers le site Caddy `:8480`
de LXC 104, publié sur l'adresse du réseau local seulement
(`docker-compose.override.yml` de prod). Tout le reste répond 403 depuis
Internet, la page d'accord comprise. La garde d'adresse du site `:8480`
ne s'appliquait pas (Caddy exécute `handle` avant `respond`) : corrigée
avec `route`. Pas de filtre sur les adresses d'Anthropic. Reste :
ajouter le connecteur sur claude.ai depuis un appareil sur NetBird, puis
l'essai à la voix depuis l'iPhone.

**Fini quand** — Le connecteur Devotion est ajouté une seule fois sur
claude.ai ; une demande faite à la voix depuis l'iPhone, puis une autre
depuis l'ordinateur, lisent et écrivent dans l'espace sans qu'aucun
jeton ait été copié.

**Origine** — Conversation du 12 nov. 2026 ; « Reste » de
`intelligence/open-to-external-agents`.

### `intelligence/guide-agents-to-devotion` · doing

**Fait (13 nov. 2026)** — instructions du serveur MCP réécrites
(chercher d'abord, ne rien écrire pendant la réflexion, proposer le
dépôt dans Devotion et pas ailleurs, compléter plutôt que doubler,
base pour ce qui se répète, page pour la prose, réponses courtes) ;
descriptions de `search_titles`, `create_database`, `create_page`
alignées (communes à l'assistant) ; chaque écriture MCP renvoie
`links` (titre, adresse). Reste : la page « À propos de moi », non
confirmée, et l'essai réel depuis Claude.

**Pourquoi** — Le 12 nov. 2026, après un appel pour préparer une visite
d'Amsterdam, Claude a proposé d'écrire le programme dans le calendrier
Apple : rien ne lui disait que Devotion est l'endroit où une réflexion
se dépose, ni qu'il pouvait y chercher avant de conseiller. Et il crée
des pages là où il faudrait des bases (retour du 1er nov. 2026).

**Périmètre**
- Instructions du serveur MCP : Devotion est la mémoire de la personne.
  Au début d'un sujet, chercher ce qui s'y trouve déjà et s'en servir
  pour guider. À la fin d'une réflexion, proposer de l'y déposer ; ne
  rien écrire avant (décision du 12 nov.). Avant de créer, chercher
  l'existant et le compléter plutôt que le doubler.
- Descriptions d'outils qui disent quand s'en servir : des choses qui se
  répètent (étapes, dépenses, livres) vont dans une base, la prose dans
  une page.
- Réponses d'outils courtes, lisibles à voix haute, avec le lien de ce
  qui a été trouvé ou créé.
- Hypothèse à confirmer : une page « À propos de moi » (goûts,
  contraintes, habitudes) que l'agent lit à l'ouverture et propose
  d'enrichir. Sans endroit convenu, « rappeler » dépend de la chance de
  la recherche.

**Fini quand** — « Je vais à Amsterdam, aide-moi », sans nommer
Devotion : Claude cherche dans l'espace avant de conseiller, et propose
en fin d'échange de déposer le programme dans Devotion, pas ailleurs.

**Origine** — Conversation du 12 nov. 2026 ; retour 1 du 1er nov. 2026.

### `intelligence/attach-files-from-agents` · doing (écrit et testé, essai réel restant)

**Pourquoi** — Un agent qui dessine un schéma ou prépare un PDF ne
pouvait pas le mettre dans Devotion : `add_images` ne prend qu'une
adresse publique, donc il fallait publier le fichier ou le glisser à la
main.

**Périmètre** — `request_upload` donne une adresse à usage unique
(15 min, 50 Mo, mêmes types que l'envoi d'une personne) ; le shell de
l'agent y envoie le fichier. `add_files` pose une image ou un document
dans le texte d'une page, sous un titre ou à la fin. `add_images`
accepte aussi un fichier envoyé. Sur une page que la personne a touchée,
accord d'abord. « Annuler » retire le fichier de la page.

**Fini quand** — Claude Code place une image locale dans une page, sans
la publier nulle part.

**Origine** — Conversation du 24 déc. 2026 (schéma du serveur).

### `intelligence/deposit-a-reflection` · doing (livré, essai réel restant)

**Fait (13 nov. 2026)** — outil `deposit` : page + bases (colonnes,
vues, agenda) + fiches + images en un appel, générique. Vues :
`create_view` et `views` au `create_database`, sans validation,
retirées par « Tout annuler ». Images : `add_images` télécharge (garde
`outbound_http`, 10 Mo, octets d'image vérifiés) et pose la couverture,
seulement sur ce que l'agent a créé. Fiches dans une base neuve de
l'agent : écrites tout de suite, une valeur douteuse cochée dans une
colonne « À vérifier » au lieu de bloquer. Essayé le 13 nov. 2026 avec Claude Code (`claude -p`) contre un
serveur d'essai sur PCT 101 : à l'ouverture il cherche, n'écrit rien et
propose le dépôt ; au « vas-y » un seul dépôt crée page, base de 15
étapes horodatées, vues et réglage agenda (alarme 30 min), seules les 4
heures estimées cochées « À vérifier ». L'essai a corrigé deux défauts :
heures sans secondes refusées (`iso_date`), liens bâtis sur `Host` au
lieu de l'adresse publique. Reste : l'essai depuis le téléphone.

**Pourquoi** — Devotion doit être le prolongement complet d'une
réflexion : ce qui s'est dit avec Claude y arrive entier, structuré,
avec images, liens et dates, en un geste. Aujourd'hui il faut une tâche
et une suite d'appels, sans vues ni images, et les fiches attendent une
relecture.

**Périmètre**
- Un outil de dépôt : en un appel, une page (texte), ses bases
  (colonnes, fiches) et leurs vues. Tout y est neuf, donc rien n'attend
  de relecture ; une valeur douteuse s'écrit avec une marque « à
  vérifier » au lieu de bloquer.
- Vues, au dépôt et sur une base existante : tableau, kanban,
  calendrier, galerie, frise, avec tri, filtre et regroupement. Ajouter
  une vue ne change aucune donnée : sans validation.
- Images : l'agent donne une adresse, Devotion télécharge et garde le
  fichier (décision du 12 nov. : un lien distant casse avec le temps).
  Par la garde de `outbound_http`, taille bornée.
- Liens : dans le texte et dans une colonne.
- La base est rangée dans la page ; l'afficher dans le corps de la page
  s'appuie sur `databases/embed-linked-views`.
- Rien de propre au voyage : l'outil décrit une page, des bases et des
  vues. Il vit dans `actions`, l'assistant de Devotion le reçoit aussi.

**Fini quand** — « Pose-moi ce programme dans Devotion » donne en un
geste la page Amsterdam : un résumé, une base Étapes (date et heure,
lieu, quartier, lien, image, note), ses vues par jour, calendrier et
galerie, et Claude donne le lien. Le même outil sert un second cas sans
rapport (un projet ou un apprentissage) sans être modifié.

**Origine** — Conversation du 12 nov. 2026 ; retours 2 et 3 du
1er nov. 2026.

### `intelligence/let-agents-continue-their-work` · doing

**Fait (13 nov. 2026)** — ce que les agents d'une personne ont créé
reste modifiable sans validation, d'une tâche et d'un jeton à l'autre,
tant que personne d'autre n'y a touché (`store::agent_owned`) ; ajouter
des fiches à sa propre base reste libre. Tâches implicites : `taskId`
facultatif, la première écriture ouvre la tâche, 30 min d'inactivité la
ferment. Chaque écriture renvoie ses liens. **Non fait, en attente du
propriétaire** : `update_page`, déplacer, retirer ses créations (revient
sur « jamais de suppression » et « pas de réécriture » du 28 oct.).

**Pourquoi** — Un programme bouge : sur place, « le musée est fermé,
décale ». Aujourd'hui l'agent ne peut que créer, et une nouvelle
conversation voit ses propres créations comme de l'existant (retours 4
et 5 du 1er nov. 2026).

**Périmètre**
- Ce qu'un agent a créé reste modifiable par les agents de la même
  personne, d'une conversation et d'un appareil à l'autre : attaché à
  la personne, ni à la tâche ni au jeton. Une fiche ou une page que la
  personne a retouchée redevient « existante » : y toucher passe par
  une proposition. Ajouter une fiche à sa propre base reste libre.
- Outils : `update_page` (ajouter, remplacer une section, réécrire),
  modifier les colonnes, déplacer, retirer ce que l'agent a créé
  (annulable). Cela revient, pour ses seules créations, sur « jamais de
  suppression » et « pas de réécriture de page » du 28 oct. 2026 : à
  confirmer par le propriétaire.
- Tâches implicites : la première écriture ouvre la tâche, l'inactivité
  la ferme ; `start_task` et `finish_task` disparaissent.
- Chaque résultat porte le lien de ce qui a été fait ou de ce qui
  attend une décision.
- Hors périmètre : les propositions affichées dans le contenu, avec
  Accepter et Refuser sur place.

**Fini quand** — Dans une nouvelle conversation, sur un autre
appareil : « décale le musée à demain et enlève la croisière »
s'applique sans validation au programme ; la même demande sur une
fiche que la personne a retouchée arrive en proposition, avec son lien.

**Origine** — Retours 3, 4 et 5 du 1er nov. 2026 ; conversation du
12 nov. 2026.

### `intelligence/cache-model-calls` · doing (livré, essai réel restant)

**Livré (2026-10-07)** — Une question épinglée garde sa réponse du jour
sur l'appareil, dans le coffre chiffré de la personne : rouvrir
l'application l'affiche avec son heure, sans nouvel appel ; le premier
affichage d'un nouveau jour ou « Actualiser » la repose. Réglages ›
Assistant : prix « Lecture en cache » et « Écriture en cache » par
modèle ; le compteur sépare la part en cache (format standard et Claude
direct) et le propriétaire voit « 90 % des jetons envoyés ce mois-ci ont
été lus en cache ». Claude direct : consignes, outils et conversation
marqués réutilisables. Vérifié au navigateur avec un modèle local
scénarisé : rechargement sans appel, « Actualiser » rappelle, 230 µ€
comptés par appel (100 jetons au prix d'entrée, 900 au prix du cache,
20 en sortie).

**Reste** — Essai réel sur OpenRouter (Mistral) pour voir la vraie part
lue en cache, et un essai Claude direct. Un test du format Claude pour
l'écriture en cache. Suite serveur complète au vert le 7 oct. 2026
(1480/0), interface 1386/0.

**Pourquoi** — Le propriétaire veut payer le moins possible ses modèles
distants (Mistral sur OpenRouter : lecture en cache à 0,07 $ le million
au lieu de 0,68 $). Deux fuites : une question épinglée au tableau de
bord est reposée au modèle à chaque ouverture de l'application, et le
compteur du plafond compte au prix plein ce que le fournisseur facture
au prix du cache.

**Périmètre**
- Une question épinglée garde sa dernière réponse sur l'appareil, dans
  le coffre local chiffré de la personne, et l'affiche avec son heure.
  Elle n'est reposée qu'au premier affichage d'une nouvelle journée ou
  sur « Actualiser ». Rien n'est gardé si une base citée est réglée sur
  « ne rien garder sur cet appareil », ni sur un écran mural, ni sans
  coffre (fenêtre privée) : on retombe sur la mémoire de l'onglet.
- Réglages › Assistant : chaque modèle reçoit un prix « lecture en
  cache » et un prix « écriture en cache », facultatifs. Vides : la
  lecture compte au prix d'entrée, l'écriture à 1,25 fois ce prix.
- Le compteur sépare ce qui a été lu et écrit en cache, pour les deux
  formats (standard et Claude direct), et le propriétaire voit la part
  lue en cache dans le mois.
- Claude en accès direct : Devotion marque les consignes, les outils et
  la conversation comme réutilisables, pour que chaque tour d'une tâche
  relise le précédent au prix du cache.

**Étapes** — Compteur et prix côté serveur · marquage Claude · écran
des prix et part en cache · réponse épinglée gardée · tests · essai au
navigateur avec le modèle local scénarisé.

**Fini quand** — Avec le faux fournisseur qui déclare une part en cache,
le mois monte du bon montant dans les deux formats ; un tableau de bord
rechargé affiche « répondu à … » sans nouvel appel ; « Actualiser »
repose la question.

**Risques**
- 🔴 NON MESURÉ : que Mistral via OpenRouter mette en cache tout seul,
  et que Claude n'ignore pas une marque posée sur un préfixe trop court
  (il le fait sans erreur sous un minimum de longueur).
- ⚠️ Le dernier tour d'une question part sans outils (règle « un seul
  done ») : il ne profite pas du cache des outils. Assumé.
- ⚠️ Une réponse gardée peut survivre un jour à un droit retiré, comme
  le reste du coffre local ; la déconnexion l'efface.
- ✅ Fermé le 7 oct. 2026 : le refus « ne rien garder sur cet appareil »
  voit désormais tout ce qui a été lu pour la réponse, cité ou non (le
  serveur en envoie la liste, identifiants seulement). Reste : le titre
  d'une fiche liée, affiché dans une fiche lue, n'est pas compté.

**Décisions**
- 7 oct. 2026 — Go du propriétaire. Hypothèse retenue : une
  actualisation automatique par jour au plus, réglable plus tard.

**Origine** — Question du propriétaire, 7 oct. 2026, sur le prix de
Mistral chez OpenRouter.

### `intelligence/lend-to-agents` · todo

**Goal** — For a tax return, the owner lends chosen protected data to the
model they want, Claude through MCP for example, for as long as the work
takes. Nothing is readable by a model otherwise.
Design: `docs/protected-spaces.md`, *Lending to a model*.

**Scope** — The Mac app serves the MCP tools itself, to a program on the
same Mac (Claude Desktop, Claude Code, a local model). The data never goes
through the Devotion server.

*Out*: the remote path (Claude on the web or the phone), where the server
would see what is read. A later ticket, with that warning.

**Steps**

1. "Lend…" on a space: which databases or only their totals, read or read
   and create pages, how long, to whom; then Face ID or YubiKey.
2. Local MCP server: loopback address only, a token made for each loan.
3. A banner with "Stop" while it lasts, and a log of what was read.
4. Pages the model creates are encrypted in the space.

**Done when**

- Claude on the Mac reads a lent database and creates a page in the space;
  that page is unreadable on the server.
- A database that was not lent, and any call after "Stop" or the end of the
  loan, gets nothing.
- The loan survives the Devotion window being hidden, while the rest of the
  space locks as usual.
- Another program on the Mac without the token gets nothing.
- `/api/mcp` on the server still gives nothing from a space.

**Risks**

- ⚠️ What a model has received cannot be taken back: it stays in the
  conversation and with an online provider. The screen says so before the
  gesture.
- Text inside the lent data (a payment label) can try to give the model
  instructions. It must have no tool that sends data elsewhere on
  Devotion's side; the other tools of the client are out of our hands.

**Depends on** — `access/encrypt-whole-pages`.

**Origin** — Owner's request, 26 December 2026.

---

## Épic `alerts`

**À spécifier avant implémentation.**

### `alerts/send-push-notifications` · todo · à spécifier

**Pourquoi** — Une alerte qui n'arrive pas sur le téléphone n'existe
pas.

**Périmètre**
- Notifications natives vers les appareils de confiance, avec lien
  direct vers l'élément concerné.
- Filtrées par les droits de l'appareil destinataire.

**Fini quand** — Une échéance dépassée fait apparaître une notification
qui ouvre la bonne page.

**Origine** — `epics.md` Story 9.1

### `alerts/configure-preferences` · todo · à spécifier

**Pourquoi** — Une notification de trop et tout est désactivé pour
toujours.

**Périmètre**
- Réglage par base : immédiat, résumé quotidien, hebdomadaire, ou rien.
- Heures de silence, propres à chaque personne.

**Fini quand** — Une base réglée en résumé ne déclenche plus rien
d'immédiat, et son contenu apparaît bien dans le résumé.

**Origine** — `epics.md` Story 9.2

### `alerts/deliver-multi-channel` · todo · à spécifier

**Pourquoi** — Chacun a son canal.

**Périmètre**
- Notification, courriel, messagerie instantanée, et widget sur le
  tableau de bord.

**Fini quand** — Le même événement arrive sur les canaux choisis, et
seulement ceux-là.

**Origine** — `epics.md` Story 9.3

### `alerts/generate-daily-briefing` · todo · à spécifier

**Pourquoi** — Une seule lecture le matin qui remplace le tour de tous
les outils.

**Périmètre**
- Résumé automatique : agenda du jour, en attente, en retard.
- Distribué sur les canaux choisis et affiché sur le tableau de bord.

**Fini quand** — Le résumé du matin arrive et reflète bien la journée.

**Origine** — `epics.md` Story 9.4

### `alerts/ship-life-templates` · todo · à spécifier

**Pourquoi** — Une base vide ne donne pas envie. Des modèles prêts
raccourcissent le premier pas.

**Périmètre**
- Modèles prêts à l'emploi : carnet de relations, journal personnel
  (protégé par défaut), inventaire lié aux factures.

**Fini quand** — Une base créée depuis un modèle est immédiatement
utilisable, sans réglage.

**Origine** — `epics.md` Story 9.5

---

## Épic `platform`

### `platform/ship-native-apps` · todo · plus tard

**Pourquoi** — L'installation chez soi est faite ; il manque encore les
applications natives iPhone et Windows livrées comme telles.

**Origine** — Propriétaire, 7 oct. 2026 : « ça peut attendre ».

### `platform/work-offline` · doing (six étapes livrées sur le web ; application installée restante)

✅ Livré le 28 septembre 2026, fusionné dans main, les six étapes pour
le navigateur :
- plus rien n'est jeté en silence : bandeau « Hors ligne » ou « Serveur
  injoignable », compteur des modifications en attente, liste « À
  récupérer » (copier, recréer, abandonner ; 30 jours) ;
- un coffre local chiffré par compte ; deux personnes du même
  navigateur ne voient jamais celui de l'autre ; la déconnexion efface
  ce qui a été lu, jamais ce qui attend ;
- l'application démarre et se relit sans réseau (pages, bases, vues,
  barre latérale), marquée « Version du … » ; une page déjà ouverte ici
  se modifie hors ligne, une autre reste en lecture seule ;
- écrire sans réseau : fiches, pages, cellules, titres, corbeille,
  envoyés dans l'ordre au retour, sans doublon ; la dernière version
  envoyée gagne et la valeur écrasée est conservée (« À récupérer » et
  historique de la fiche) ; champs protégés scellés avant la file ;
- synchronisation entre appareils, par le serveur : rattrapage de ce
  qui a changé ailleurs au démarrage, au retour du réseau et toutes les
  15 minutes ; pointage quotidien des fiches supprimées ou devenues
  inaccessibles ; copie tenue à jour en temps réel en ligne ;
- trois réglages par base (menu de la base et Réglages, espace occupé,
  « Vider les données gardées ») ; structure des bases verrouillée hors
  ligne ;
- écrans muraux : coffre propre à l'écran, limité à ce qu'il peut voir,
  effacé à la révocation.

Vérifié : tests serveur 1228/0, interface 1214/0. **Le cas d'origine
passe au navigateur**, serveur coupé : fiche créée, cellule changée,
paragraphe ajouté, application rechargée sans serveur, les trois sont
là ; serveur relancé, les trois arrivent, une seule fiche (lu dans la
base). Deux défauts trouvés et corrigés pendant ce passage : le
démarrage restait sur « Chargement… » quand le serveur était injoignable
derrière la passerelle, et la barre latérale restait vide après un
rechargement hors ligne.
🔴 NON MESURÉ : deux vrais appareils (seul le test automatique à deux
coffres couvre le rattrapage et les conflits) ; iPhone ; coupure réelle
du réseau (le passage a coupé le serveur, pas le Wi-Fi) ; écran mural
réel.

✅ Application installée (même jour) : au premier lancement, elle
demande l'adresse du serveur et la vérifie ; elle garde son jeton et la
clé de son coffre dans le trousseau du système, son coffre dans une
base locale chiffrée ; « Toujours disponible » y est recommandé.
Vérifié : tests Rust, serveur (1239/0 après fusion) et interface ;
l'application se construit et démarre sur macOS. Également vérifié au
navigateur, sur un deuxième appareil local : serveur de l'application
coupé, elle démarre depuis sa copie gardée (défaut corrigé : elle
démarrait sur une page blanche derrière un serveur qui répond
« Vary: Origin »).
🔴 NON MESURÉ : l'application utilisée pour de vrai (connexion, cas
d'origine) ; le vrai trousseau ; iOS, Windows, Linux.

**Reste** :
- application installée : les clés d'accès n'y marchent pas (son
  adresse n'est pas celle du serveur), donc ni connexion par clé
  d'accès, ni champs Secret et YubiKey, ni écran mural ; seule entrée :
  « Demander à un appareil de confiance » — **décision à prendre** sur
  la façon de s'y connecter ; Android sans coffre durable ; pas d'écran
  « changer de serveur » ;
- vrai test à deux appareils : il faut le geste de clé d'accès du
  propriétaire pour laisser entrer le deuxième appareil ;
- oubli explicite de l'appareil : sait tout effacer, mais aucun écran
  ne le déclenche ;
- hors ligne, les lectures non gardées (partages, recherche, widgets
  de tableau de bord) chargent sans fin au lieu de dire
  « indisponible » ;
- au rechargement hors ligne, une page met une dizaine de secondes à
  passer de « Connexion… » à sa copie gardée ;
- point « en attente » absent du calendrier, de la frise et de la
  galerie ; fiche créée hors ligne dans une vue filtrée non préremplie
  par ses filtres ;
- une page simple (hors base) modifiée ailleurs n'est rattrapée qu'en
  la rouvrant en ligne ;
- la liste « À récupérer » n'a pas de corbeille : une version expirée
  disparaît.

Regroupe les anciens `platform/resolve-conflicts` (conflits entre
appareils) et `platform/replicate-selectively` (ce que chaque appareil
garde) : les trois ne se livrent pas séparément, car travailler
hors-ligne crée les conflits, et ce qu'on garde en local décide ce qui
est lisible hors-ligne.

**Pourquoi** — Le train, l'avion, la cave. Une application qui exige le
réseau n'est pas un outil de vie. Et deux appareils qui modifient la
même chose ne doivent jamais faire perdre l'une des deux versions, ni
en silence.

**Ce qui existe déjà** (lu dans le code, DÉDUIT)
- Les titres et les corps de page tapés sans réseau sont gardés sur
  l'appareil et renvoyés au retour du réseau ; le texte d'un corps de
  page fusionne au caractère près via le document tenu par le serveur.
- 🔴 Mais tout le reste exige le réseau : ouvrir une page, lire une
  base, modifier une fiche. Rien n'est gardé pour la lecture.
- 🔴 L'application web ne démarre pas sans réseau (aucune page mise en
  cache), et au démarrage elle attend la réponse du serveur pour savoir
  qui est connecté.
- 🔴 Une modification refusée pour de bon au retour du réseau (fiche
  mise à la corbeille ailleurs, colonne supprimée) est **jetée sans
  prévenir**. Hors-ligne, ce cas devient courant.
- 🔴 L'application installée est une coquille vide : aucun stockage
  propre. Qu'elle joigne le serveur en version de production n'est pas
  vérifié (NON MESURÉ).
- Les fiches se modifient cellule par cellule : la dernière arrivée
  gagne, sans détecter qu'une autre main est passée entre-temps.

**Périmètre**
- **Bandeau hors-ligne** discret, et **compteur de modifications en
  attente** toujours visible tant qu'il en reste ; un clic liste ce qui
  attend (quoi, où, depuis quand).
- **Lecture hors-ligne** de ce que l'appareil a le droit de garder :
  pages et bases visitées, et bases marquées « toujours disponibles ».
- **Écriture hors-ligne** : titre et texte des pages déjà ouvertes sur
  cet appareil, création de fiches et de pages, modification des
  cellules, mise à la corbeille. Tout est mis en file et envoyé dans
  l'ordre au retour du réseau, même après un redémarrage.
- **Conflits** : le texte fusionne au caractère près ; une cellule
  modifiée des deux côtés garde la dernière valeur et **conserve
  l'autre** comme version récupérable, avec une notification. Rien ne
  se perd en silence, y compris quand la fiche a disparu ou que la
  colonne n'existe plus.
- **Trois politiques par base** : « toujours disponible hors-ligne »,
  « gardée à la visite » (par défaut), « jamais stockée sur l'appareil ».
- **Cache local chiffré**, rattaché à un compte : deux personnes du
  foyer sur un même navigateur ne voient jamais le cache l'une de
  l'autre.
- **Champs protégés** : ils restent chiffrés dans le cache, exactement
  comme sur le serveur ; jamais une valeur secrète en clair sur le
  disque. Hors-ligne, un champ Secret s'ouvre avec le même geste qu'en
  ligne, si l'appareil en a le moyen (voir *Décisions*).
- **Écrans muraux** : ils gardent leurs tableaux de bord pour survivre
  à une coupure, sans jamais garder plus que ce qu'ils ont le droit de
  voir.

**Fini quand** — Le cas d'origine de la *Vérification* passe : trois
modifications faites hors-ligne, application fermée puis rouverte sans
réseau, se retrouvent intactes après reconnexion, sans doublon ; et
aucune modification refusée n'est plus jetée sans être conservée.

**Hors périmètre**
- Modifier la structure d'une base hors-ligne (ajouter, renommer,
  supprimer une colonne, changer une vue) : refusé hors-ligne, avec un
  message clair. C'est rare, et ça rendrait chaque conflit ambigu.
- Partage, droits, foyer, appareils, clés, sauvegardes, import :
  réseau obligatoire.
- Les formules et agrégats restent calculés par le serveur : hors-ligne,
  ils montrent la dernière valeur connue, marquée comme ancienne.
- Liens invités : rien n'est gardé sur l'appareil de l'invité.
- Synchronisation directe entre deux appareils sans serveur.

**Schéma**

```
 écran ──lit──▶ cache local chiffré (par compte) ◀──remplit── serveur
   │                                                   ▲
   └─modifie─▶ affichage immédiat + file d'attente ────┤ au retour du réseau,
               (compteur « 3 en attente »)             │ dans l'ordre
                                                       ▼
        serveur : texte → fusion au caractère (document de la page)
                  cellule → base identique ? appliquée
                            sinon dernière gagne + autre conservée
                  fiche disparue / colonne supprimée → conservée, notifiée
                                                       │
 écran ◀── notification « 1 version conservée » ◀──────┘
 politiques par base : toujours · à la visite · jamais
```

**Étapes** (dans l'ordre, chacune livrable seule)
1. **Plus aucune perte silencieuse, et un état honnête.** Bandeau
   hors-ligne, compteur de modifications en attente, liste de ce qui
   attend. Une modification refusée pour de bon (page ou fiche
   introuvable, colonne disparue, droit retiré) n'est plus jetée : elle
   devient une **version conservée**, visible dans une liste « À
   récupérer », avec une notification ; on peut la copier, la recréer
   ailleurs ou l'abandonner. Vaut dès aujourd'hui, avant tout
   hors-ligne ; les versions conservées vivent d'abord dans la mémoire
   locale actuelle, puis déménagent dans le coffre de l'étape 2.
2. **Un coffre local par compte, chiffré.** Un seul stockage durable sur
   l'appareil, chiffré, séparé par compte, dans le navigateur comme
   dans l'application installée ; les deux mémoires locales actuelles
   (titres en attente, textes de page) y déménagent, sans rien laisser
   derrière. Déconnexion et session expirée effacent ce qui a été lu,
   jamais ce qui attend d'être envoyé (voir *Décisions*,
   « Déconnexion sur un navigateur partagé »).
3. **Démarrer et relire sans réseau.** L'application web se met en
   cache pour démarrer sans réseau ; au démarrage hors-ligne, elle
   rouvre le dernier compte connu sur cet appareil. Les pages, bases et
   vues visitées se relisent hors-ligne, marquées « version du … ».
4. **Écrire sans réseau.** Création de fiches et de pages, cellules,
   mise à la corbeille, titres et texte des pages déjà ouvertes sur cet
   appareil, mis en file et envoyés dans l'ordre. Un envoi répété
   (réponse perdue) ne crée jamais de doublon. Une cellule modifiée des
   deux côtés : la dernière gagne, l'autre devient une version conservée
   (étape 1). Champs protégés : scellés avant d'entrer dans la file,
   jamais en clair.
5. **Choisir ce que chaque base laisse sur l'appareil.** Les trois
   politiques, réglées sur la base (menu de la base, et une liste dans
   Réglages). « Toujours disponible » se télécharge en arrière-plan et
   se tient à jour ; « jamais stockée » ne laisse aucune trace, même
   visitée ; changer de politique purge ou télécharge aussitôt. Espace
   occupé affiché dans Réglages.
6. **Écrans muraux.** Un écran restreint garde ses tableaux de bord
   autorisés et leurs données (déjà réduites aux aperçus) pour tenir
   une coupure ; il ne met en file que les gestes qu'il a le droit de
   faire (ajouter une fiche, cocher). Révoqué, il efface tout.

**Vérification** (comment on le prouvera)
- **Le cas d'origine** : sur l'iPhone et dans le navigateur, couper le
  réseau, faire trois modifications (une fiche créée, une cellule
  changée, un paragraphe ajouté à une page déjà ouverte), fermer
  l'application, la rouvrir toujours sans réseau : les trois sont là.
  Réseau rétabli : les trois arrivent intactes sur le serveur et sur un
  deuxième appareil, sans doublon.
- **Conflit de texte** : deux appareils hors-ligne tapent dans le même
  paragraphe ; au retour, les deux textes sont présents, aucun
  caractère perdu ni doublé.
- **Conflit de cellule** : deux appareils changent le même montant ; au
  retour, la valeur du dernier envoi reste ; l'ancienne valeur écrasée
  apparaît dans « À récupérer » avec une notification sur l'appareil
  qui l'a écrasée, et dans l'historique de la fiche pour tous les
  autres. Même vérification pour un titre.
- **Disparition** : une fiche modifiée hors-ligne sur l'un, mise à la
  corbeille sur l'autre ; une colonne supprimée pendant qu'une cellule
  de cette colonne attendait : dans les deux cas, la valeur est
  conservée et signalée, rien n'est jeté.
- **Réponse perdue** : un envoi dont la réponse n'arrive jamais, renvoyé
  trois fois, crée une seule fiche (test automatique serveur).
- **Politiques** : base « jamais stockée » visitée puis réseau coupé →
  indisponible hors-ligne, et absente du stockage de l'appareil
  (inspection du stockage) ; base « toujours disponible » jamais
  ouverte → lisible hors-ligne.
- **Champs protégés** : après une saisie hors-ligne d'un champ Secret,
  le stockage de l'appareil ne contient que du chiffré et l'aperçu ;
  aucune valeur en clair (recherche de la valeur dans le stockage brut).
- **Foyer sur un même navigateur** : le compte B ne voit rien du cache
  du compte A, ni en ligne ni hors-ligne.
- **Écran mural** : son stockage ne contient aucune base hors de sa
  liste autorisée ni aucun chiffré ; révoqué, il est vide.
- Tests automatiques : file d'attente (ordre, reprise après
  redémarrage, doublons), règles de conflit côté serveur, purge par
  politique.

**Risques**
- 🔴 **Supprimé ou retiré, c'est la même réponse.** Le serveur répond
  « introuvable » aussi bien pour une fiche supprimée que pour un droit
  retiré (règle voulue : ne rien laisser deviner). L'appareil ne peut
  pas dire lequel des deux ; la version conservée dit donc
  « introuvable ou plus accessible ».
- 🔴 **Page piégée qui dure.** Mettre l'application web en cache pour
  démarrer hors-ligne prolonge le risque déjà accepté pour le navigateur
  (un serveur compromis sert une page piégée) : une page piégée mise en
  cache survit à la réparation du serveur. Parade : la mise à jour du
  cache vérifie la version ; après une compromission, vider le cache
  de chaque navigateur fait partie de la procédure.
- 🔴 **Appareil volé.** Le cache contient les données ordinaires des
  bases gardées. Sans la clé du cache, elles sont illisibles ; mais dans
  le navigateur, cette clé ne peut pas vivre dans une puce sécurisée
  comme dans l'application installée (voir *Décisions*).
- ⚠️ **Espace disque** : le navigateur peut effacer un stockage jugé
  superflu, surtout sur iPhone ; une modification non envoyée peut
  alors disparaître. Demander le stockage persistant et afficher le
  compteur rend la chose visible, pas impossible. L'application
  installée n'a pas ce risque.
- ⚠️ **Rattrapage** : au retour du réseau, l'appareil sait retrouver
  ce qui a changé ou est parti à la corbeille, mais pas ce qui a été
  supprimé définitivement ni le droit retiré ; les bases « toujours
  disponibles » font donc un pointage complet régulier.
- ⚠️ **Formules et agrégats anciens** hors-ligne, marqués comme tels :
  un total peut ne pas refléter les fiches ajoutées hors-ligne.
- ⚠️ **Application installée** : la faire joindre le serveur en
  production, puis lui donner son propre stockage, est un prérequis
  qui n'est pas vérifié (NON MESURÉ) ; si ça manque, l'étape 2 commence
  par là.
- ⚠️ **Rattrapage coûteux** après une longue absence (des milliers de
  fiches dans une base « toujours disponible ») : à mesurer sur la base
  la plus grosse.

**Décisions** — ✅ Tranchées le 28 septembre 2026 par le propriétaire :
les huit défauts recommandés (entre parenthèses) sont retenus.
1. **Corps d'une page jamais ouverte sur cet appareil, hors-ligne** :
   lecture seule, ou modifiable avec fusion moins fine au retour ?
   (Lecture seule, sauf pour une page créée hors-ligne : la fusion au
   caractère n'est garantie que sur une page déjà ouverte ici.)
2. **Cellule ou titre modifié des deux côtés** : la dernière arrivée
   gagne et l'autre est conservée, ou refuser et demander de choisir ?
   ⚠️ « Dernière arrivée » veut dire dernier envoyé, pas dernier tapé :
   une modification faite hors-ligne à 8 h et envoyée à 18 h passe
   devant celle faite en ligne à midi. (Dernière arrivée gagne, pour
   les cellules comme pour les titres, l'autre conservée et notifiée :
   on ne bloque jamais la file sur une question. Aujourd'hui le titre
   fait l'inverse, le serveur gagne ; il s'aligne.)
3. **Politique par défaut d'une base neuve** : « à la visite », ou
   « toujours disponible » ? (« À la visite ». « Toujours disponible »
   se choisit.)
4. **Déconnexion sur un navigateur partagé** : effacer ce qui a été lu,
   ou le garder verrouillé pour la prochaine connexion ? (Effacer ce qui
   a été lu ; garder seulement les modifications non envoyées, comme
   aujourd'hui, envoyées à la prochaine connexion de ce compte.)
5. **Ouvrir un champ Secret hors-ligne** : permis (l'appareil garde les
   copies chiffrées de la clé) ou jamais ? Et avec la carte papier ?
   (Permis avec les passkeys et les YubiKeys ; jamais avec la carte
   papier : sa copie gardée sur un appareil volé s'attaque à loisir.)
6. **Clé du cache dans le navigateur** : une clé liée au navigateur,
   sans geste (protège contre une autre page, pas contre un vol du
   disque), ou un geste Face ID à chaque démarrage hors-ligne ? (Sans
   geste dans le navigateur, et « toujours disponible » réservé par
   défaut à l'application installée, où la clé vit dans la puce
   sécurisée.)
7. **Écran mural** : garder ses données pour tenir une coupure, ou
   écran vide hors réseau ? (Les garder, limitées à sa liste et aux
   aperçus.)
8. **Durée de vie d'une version conservée** : combien de temps dans
   « À récupérer » ? (30 jours, puis elle part à la corbeille.)

**Origine** — `epics.md` Stories 10.1, 10.2 et 10.3 · `docs/request-flow.md`,
*Detailed Flow: Offline Write + Sync* · `docs/security-model.md`
(appareils, champs protégés)

#### Technical appendix (for implementation)

**Facts this spec rests on** (read in code, not executed)
- Page bodies: the server-held Yjs document is the single write source
  (`services/live_doc_service.rs`). The client mirrors the doc in
  localStorage (`lib/liveBody.ts`, key `devotion:live-doc:<user>:<page>`)
  until `POST /api/blocks/{id}/live-state` is answered; the push is an
  idempotent Yjs state merge. The client never seeds a live document.
- Titles (and bodies without a live session) go through `lib/saveQueue.ts`
  (key `devotion:pending-edits:<user>`), guarded by `base` + `serializeField`.
- Both queues drop their copy on a "permanent" 4xx (`isPermanent`), so a
  404 (trashed, or access revoked: identical on purpose) or a 400 (column
  gone) loses offline work silently.
- GraphQL is read-only (`EmptyMutation`, `api/graphql/mod.rs`); every
  write is REST: `POST /blocks/{collection}/entries`,
  `PATCH /blocks/{entry}/values` (per-key merge, `null` deletes, no
  concurrency guard), `PATCH /blocks/{id}`, `DELETE /blocks/{id}`, schema
  routes under `with_schema_locked`. urql reads are all `network-only`,
  with the in-memory `cacheExchange` only. Realtime = `blockChanged`
  subscription (id, type, parent, collection; no sequence number, no
  catch-up).
- `blocks.version` bumps on any change to the row (title, any cell,
  alive), so it is too coarse for a per-cell conflict check.
- No service worker, no IndexedDB use (only `lib/crypto/session.ts`
  forbids it for keys). Tauri shell: `tauri-plugin-log` only, capability
  `core:default`, `API_BASE = '/api'` (relative: the bundled
  `frontendDist` build has no server origin; NOT MEASURED).
- Restricted devices: HttpOnly device cookie, `device_route` allows
  GraphQL reads, files, `POST …/entries` and `PATCH …/values` when
  `allowed_actions` grants them; entries reach them redacted through
  `hide_unreadable_relations`.
- Protected values: envelopes `{v, level, alg, kv, iv, ct, preview?}`;
  unlock needs no server ceremony, only `GET /api/keys` (wrapped copies)
  plus a local WebAuthn assertion. Keys live in memory as non-extractable
  `CryptoKey`s and drop on hide/freeze/sign-out.

**Storage**
- Web: IndexedDB, one database per account (`devotion-<userId>`), object
  stores `blocks` (id → record), `live_docs` (pageId → Yjs update),
  `outbox` (seq → op), `kept` (id → kept version), `meta` (policies,
  sync cursors, last known account, schema version). Request
  `navigator.storage.persist()`. localStorage is too small for Yjs states
  and is left for per-device conveniences only.
- Tauri: SQLite through `tauri-plugin-sql` (or a small Rust command
  layer with `rusqlite`), same logical stores; the cache key in the OS
  keychain (Keychain / Keystore / Credential Manager) behind device
  unlock. Needs a real capability file, and the server origin configured
  in the shell (prerequisite, see risks).
- One storage interface in `front/src/lib/offline/store.ts` with two
  backends, chosen at boot (`__TAURI_INTERNALS__`). Clean cutover: the
  two localStorage mirrors are migrated once into `outbox` / `live_docs`
  and their code paths removed.
- App shell (web): a service worker precaches the built assets
  (versioned by `VITE_APP_COMMIT`), never caches `/api/*`, and updates
  only when the page asks (no silent swap mid-session). Offline cold
  start: `meta.lastAccount` picks the store; the session restore stops
  waiting for an answer when offline and reports `offline`, the UI runs
  read-mostly until the refresh succeeds.

**Encryption of the local cache**
- A per-account, per-device random AES-256-GCM cache key (`K_cache`).
  Every record value is sealed under it (AAD `"devotion/cache/v1|<store>|<id>"`);
  ids and timestamps stay in clear for indexing.
- `K_cache` is independent of `K_secret` / `K_yubikey`: it never wraps
  them, they never wrap it. Protected envelopes are cached as received
  (ciphertext inside ciphertext); the clear value of a protected cell is
  never written to any store, queue included.
- Web: `K_cache` is a non-extractable `CryptoKey` stored in IndexedDB
  (structured clone keeps it non-extractable). This protects against
  other origins and page script reading it out, not against a copy of
  the browser profile (owner decision "clé du cache dans le
  navigateur"). Option if chosen: wrap `K_cache` with a passkey PRF
  output, one gesture per cold start.
- Tauri: `K_cache` in the OS keychain.
- Sign-out: delete the account's stores except `outbox` and `kept`
  (default of owner decision "déconnexion").
- A 401 on refresh is not proof of revocation (sign-out elsewhere, a
  replay past the grace window, a long offline stretch): wipe the read
  cache only, keep `outbox`, `kept`, `live_docs` and `K_cache` until they
  are sent at the next sign-in of that account on this device, or
  abandoned by the person. Only an explicit revocation signal (device
  token refused with a revocation code, or the person choosing "forget
  this device") wipes everything.

**Replication policies**
- Stored on the collection: `properties.offline = "always" | "visited" | "never"`
  (absent = `"visited"`). New key → strip-then-merge rules, generic PATCH
  shape check in both places (see MEMORY "Defence in depth").
  Child pages that are not entries inherit their nearest collection's
  policy, standalone pages are `"visited"`.
- `"never"`: responses for its blocks are kept in memory only; a store
  write for them is refused by the store layer (one chokepoint), and a
  switch to `"never"` purges existing records at once.
- `"always"`: background prefetch of entries, views and the bodies of
  entry pages; kept fresh through the realtime subscription while online
  and a delta on reconnect.
- Delta: new read `changedSince(collectionId, after: {updatedAt, id})`
  returning alive and trashed blocks (trash shows as `alive = false`),
  paginated like the other cursor routes. Hard deletes and lost access
  leave no row: a reconcile pass (`entryIds(collectionId)`, readable ids
  only) runs on reconnect and daily, and removes local records not in it.

**Outbox format** (one ordered log per account)

```json
{ "seq": 42, "opId": "<uuid v7>", "at": "2026-09-28T08:32:00Z",
  "kind": "createEntry" | "setCells" | "setTitle" | "trash" | "createPage",
  "target": "<block uuid, client-chosen for creates>",
  "parent": "<uuid>", "payload": { ... },
  "base": { "<cell>": "<serialized server value the edit was made on>" },
  "state": "pending" | "inflight" | "kept" }
```

- Page bodies are not in the outbox: the `live_docs` store holds the Yjs
  state and is pushed through `live-state` (already idempotent). An op
  targeting a page created offline waits for its `createPage` op.
- Sent strictly in `seq` order per target, targets in parallel;
  coalescing allowed (two `setCells` on one entry merge, keeping the
  earliest `base` per cell).
- **Idempotent creates**: `POST /blocks/{id}/entries` and page creation
  accept an optional client-chosen `id` (UUID). Same id and same parent
  already exists for the same author → 200 with the existing block (no
  duplicate); exists otherwise → the same 404 as an unreadable parent,
  never a distinct 409, so an id cannot be probed for existence
  (404-on-deny). A random v4/v7 collision is not a real case. Needs the field added to
  `CreateEntryBody` (`deny_unknown_fields`) and the page create body.
  Queued cells and relations can then point at the new entry before it
  exists on the server.
- Refusal handling replaces `isPermanent`→drop: 401/408/429/5xx/network
  → retry with backoff; any other 4xx → op moved to `kept` with the
  server code (`NOT_FOUND`, `VALIDATION_ERROR_*`, `READONLY_DEVICE`…),
  never deleted.

**Conflict rules per data kind**

| Data | Rule |
|------|------|
| Page body text | Yjs merge on the server's live document (character level). Offline edits allowed only on pages whose live state this device holds (owner decision "corps d'une page"). A page created offline sends its first body with no `base` in the create; the server converts it once. |
| Title | Same rule as a cell (default of owner decision "cellule ou titre"): `base` equal → apply; different → apply, overwritten server value returned as `superseded` and kept. Today `saveQueue` does the opposite (does not apply, offers "restore my version"); it is aligned in step 4. |
| Cell (`setCells`) | New optional `base` per key on `PATCH …/values`, compared with `serializeField`-equivalent canonical JSON under the entry's row lock. Equal → apply. Different → apply (last writer wins, default of owner decision "cellule"), and the response lists `superseded: [{cell, serverValue}]` so the losing value (the server's, overwritten) is stored as a kept version on the writer's device and in page history. The writer's own value is never the one lost. |
| Multi-select, relation | Treated as sets: the server applies the op's diff (added/removed against `base`) rather than the full list, so two devices adding different tags both keep theirs. |
| Protected cell | Same as a cell, compared on the envelope. The op must carry an envelope: sealed before enqueue; if the level is locked offline, prompt a local unlock (owner decision "champ Secret hors-ligne") or refuse the edit, never queue clear text. Drag/reschedule of a protected date stays ignored. |
| Trash vs edit | Edit on a trashed block → `kept` ("introuvable ou plus accessible"), shown with "recréer" / "copier". Trash sent while the other side edited → trash wins (it is restorable). |
| Schema | Not editable offline. A cell whose column was deleted, retyped, or raised to protected meanwhile → 400 → `kept`. Select option removed → the value is kept, cell left as is. |
| Views, layout, widgets | Not editable offline. |

**Kept versions**
- Local `kept` store: `{id, opId, target, title, cell?, value, code, at}`,
  sealed under `K_cache`; list screen "À récupérer" in the sidebar
  footer next to the counter; notification via the existing toaster.
  Server-side losers (`superseded`) also land in page history, so other
  devices can recover them.
- Expiry after 30 days to trash (owner decision "durée de vie").

**Protected values offline**
- Cache `GET /api/keys` result (wrapped copies are ciphertext) so the
  unlock flow works offline; exclude the card copy
  (`wrapper = 'recovery'`) by default. Offline unlock is a local WebAuthn
  assertion with a local challenge (already the design); PRF availability
  in WKWebView / Android WebView is NOT MEASURED.
- Session rules unchanged: 15 minutes, drop on hide, YubiKey level
  refused outside the installed app. Opening a protected file offline:
  only if its ciphertext was cached, which only happens under
  `"always"` / `"visited"` and never on keyless devices.

**Restricted devices and guests**
- Restricted device: store only what `device_route` let it read (its
  allowed dashboards and databases, already redacted: no `ct`, no
  protected files). Policy `"never"` still wins. Outbox limited to
  `createEntry` / `setCells` when `allowed_actions` grants them; a
  `READONLY_DEVICE` answer → `kept`. Device revoked (401) → wipe all.
  Its `K_cache` (web kiosk) lives in IndexedDB, accepted: its data is
  already the least sensitive.
- Guest link: no persistent store at all (memory only).

**Server changes, summarised**
1. Optional client `id` on entry and page creation (idempotent).
2. Optional per-cell `base` on `PATCH …/values` and set-diff for
   multi-value cells; `superseded` in the response; loser written to
   history.
3. `changedSince` and `entryIds` reads (GraphQL, through the same
   visibility chokepoints as `collectionEntries`, 404-on-deny kept).
4. `properties.offline` on collections, validated in both write paths.
None of these touches the single-write-source rule for live bodies.

### `platform/act-from-the-palette` · doing (written and tested, real trial left)

**Why** — `Cmd+K` found neither databases nor dashboards, and Enter asked
the assistant a question instead of opening the page typed.

**Scope** — `front/` only. The search covers everything in the sidebar's
tree, accents ignored, then what the server finds; each result says what
it is or where it sits. The question to Devotion comes last. New commands:
go to a screen or a section of the settings; add the open page to the
favourites, copy its link, show a dashboard on the wall; create, with a
view and a document; switch the theme, fold the sidebar. Shortcuts show
beside their command, the keyboard stays inside, opening is animated
unless the device asks for less motion.

**Left out** — Nothing destructive: no delete, no sign-out. Export and
history stay in the page menu. The two administrator sections of the
settings are not listed. Finding "Réunion" from "reunion" works for the
sidebar's tree only: the server's own search still minds accents.

**Done when** — Typing a database's name then Enter opens it, and every
command works from the keyboard alone, in English and French.

**Origin** — Owner's request, 26 Dec 2026.

### `platform/integrate-with-os` · todo · à spécifier

**Pourquoi** — Un outil quotidien doit être là au démarrage, pas à
chercher.

**Déjà là** — Les liens directs : `devotion://open/<type>/<id>` ouvre
la bonne page dans l'application installée (livré avec
`access/enforce-encryption-tiers`, `src-tauri/src/app_link.rs`).
**Reste** : lancement automatique et icône dans la barre système,
absents du code.

**Périmètre**
- Lancement automatique, icône dans la barre système avec les gestes
  courants, liens profonds qui ouvrent directement le bon écran.

**Fini quand** — L'application démarre avec la machine et un lien
profond ouvre la bonne page.

**Origine** — `epics.md` Story 10.4

### `platform/stabilize-flaky-tests` · todo

**Pourquoi** — Deux tests de l'interface échouent par moments, ce qui
apprend à ignorer un échec.

**Périmètre** — « Un appui court ouvre la fiche » du calendrier global
en largeur téléphone, et un test intermittent de la barre latérale.

**Fini quand** — Les deux passent sur vingt exécutions d'affilée.

**Origine** — Reste de `platform/translate-the-interface`.

### `access/account-menu` · doing

✅ Livré le 27 septembre 2026 : en bas de la barre latérale et du
tiroir sur téléphone, le nom (ou l'e-mail) ouvre le menu du compte ;
Réglages y a rejoint les autres gestes. Se déconnecter recharge la
page sur l'écran de connexion, dans tous les onglets du navigateur :
rien du compte précédent ne reste en mémoire. Changer de compte
demande aussitôt une clé d'accès de l'appareil. Des modifications pas
encore reçues par le serveur sont annoncées avant de partir ; elles
restent sur l'appareil pour la prochaine connexion de ce compte.
Favoris et pages récentes sont désormais propres à chaque compte.
Fusionné dans main le 27 septembre 2026. Vérifié au navigateur, à
largeur d'ordinateur : le menu du bas montre l'e-mail (le compte de
test n'a pas de nom), Réglages ouvre les réglages, Se déconnecter
ramène à l'écran de connexion et une nouvelle connexion repart
normalement ; Changer de compte arrive sur la connexion et lance tout
seul la demande de clé d'accès (elle ne peut pas aboutir en
automatisation), sans casser la page. Dans les réglages, Apparence :
Sombre, Clair puis Comme le système changent bien le thème, et Comme
le système suit le réglage de l'ordinateur.
**Reste** : aller au bout d'un changement de compte avec une vraie clé
d'accès, en particulier dans Safari, qui peut refuser la demande lancée
sans clic (le bouton reste alors là, sans message d'erreur) ; vérifier
à deux comptes que favoris, pages récentes et modifications en attente
ne passent pas de l'un à l'autre (couvert par les tests seulement).

**Pourquoi** — La déconnexion existe côté serveur mais aucun bouton ne
la déclenche, et rien ne permet de changer de compte.

**Périmètre** — En bas de la barre latérale, le nom de la personne
ouvre un menu : e-mail, Réglages, Changer de compte, Se déconnecter.
Se déconnecter ferme la session de cet appareil et revient à la
connexion. Changer de compte déconnecte puis ouvre directement le
choix des clés d'accès de l'appareil. Un seul compte connecté à la fois
par appareil (plusieurs comptes ouverts ensemble : plus tard).

**Fini quand** — On se déconnecte et on passe à un autre compte en deux
gestes, sans retaper d'e-mail.

---

### `platform/report-ui-feedback` · doing

**Pourquoi** — Signaler un défaut ou une idée précisément, en montrant
l'élément de l'écran concerné, pour qu'un agent de développement le
retrouve sans description approximative.

**Périmètre** — Une option des Réglages, retenue dans le navigateur,
affiche un bouton « Debug » dans la barre latérale. Au clic : mode
sélection, l'élément survolé est surligné, un clic le choisit. Une
carte s'ouvre avec l'élément choisi (on peut en ajouter d'autres) et
une zone de texte pour la consigne. L'envoi enregistre, hors des
données de l'utilisateur, l'écran, les éléments (balise, chemin,
composant, texte, position, extrait du code HTML), l'appareil et les
dernières erreurs. Hypothèse retenue : rangé par le serveur dans une
table à part (pas dans les pages), et en développement aussi dans un
fichier du projet que Claude lit directement ; lisible en production
par une commande du serveur.

**Fini quand** — Un signalement envoyé depuis l'écran se retrouve dans
le fichier du projet avec l'élément exact et le texte saisi.

**Où on en est** — Construit et testé : Réglages → Développeur → « Mode
debug » (retenu sur l'appareil) ; bouton Debug en bas de la barre
latérale ; sélection sans déclencher l'application, Échap pour
annuler ; carte déplaçable, placée pour ne pas cacher les éléments
choisis, jusqu'à dix éléments ; envoi rangé par le serveur dans une
table à part (migration 036), secrets masqués, 30 envois par
10 minutes et par personne ; lecture par les administrateurs, par
`devotion-server debug-reports --since 24h`, et en développement un
fichier par signalement dans `debug-reports/` (`docs/debug-reports.md`).
Fusionné dans main le 27 septembre 2026 (migration 036 appliquée ;
`DEVOTION_DEBUG_REPORTS_DIR=./debug-reports` ajouté au `.env` local,
`debug-reports/` ignoré par git). Vérifié au navigateur, à largeur
d'ordinateur : l'option allumée, le bouton Debug apparaît juste
au-dessus du menu du compte ; le survol encadre l'élément, le clic le
choisit ; la carte le liste, un second élément s'ajoute, la consigne se
tape, Envoyer range le signalement et un fichier apparaît aussitôt dans
`debug-reports/` avec les deux éléments et la consigne. Signalement
d'essai supprimé ensuite.
**Reste** : la version de l'application jointe au signalement est celle
du lancement du serveur d'interface, pas forcément la dernière ;
l'essai sur téléphone (appui au lieu du survol) n'a pas été refait au
navigateur ; la lecture par la commande du serveur n'a été vérifiée
que par les tests.

---

### `platform/unify-item-menus` · doing

**Pourquoi** — Les actions d'un élément s'ouvrent de cinq façons
différentes selon l'écran : bouton « … », clic droit, survol seul,
appui long maison, ou rien du tout. Sur téléphone, beaucoup sont
inaccessibles. Plusieurs bandeaux débordent (barre de défilement
visible, onglets coupés).

**Périmètre** — Une seule règle : clic droit sur ordinateur, appui long
sur téléphone, Maj+F10 ou touche Menu au clavier. Un menu d'entrée
partagé (Ouvrir, Dupliquer, Supprimer) sur les lignes, cartes,
événements, barres de frise, agenda. Menus sur les en-têtes de
colonne, favoris et récents, corbeille, widgets, commentaires, blocs
de l'éditeur, listes des réglages. Actions de survol visibles sur
écran tactile. Débordements : trait d'onglet dans le modèle commun,
barre d'outils de base mise en commun, bandeaux mobiles, fil d'Ariane,
en-têtes. Le « … » du haut de page reste (le titre est du texte
modifiable).

**Étapes** — Brique commune du menu et correction des onglets · quatre
familles en parallèle (menu d'entrée ; en-têtes, listes et widgets ;
éditeur ; débordements et survol) · intégration, tests, vérification
navigateur ordinateur et téléphone.

**Fini quand** — Aucun menu d'élément ne dépend d'un « … » ni du
survol, chaque menu s'ouvre au clic droit, à l'appui long et au
clavier, et aucun bandeau n'affiche de barre de défilement parasite.

**Risques** — Conflit entre appui long et glisser (Kanban,
arborescence, blocs) ; cellules modifiables ; menu natif du texte
perdu ; bulle iOS de sélection.

✅ Livré le 27 septembre 2026 : menu d'entrée partagé (Ouvrir,
Dupliquer, Supprimer) sur le titre des lignes de tableau, les cartes
téléphone, galerie et Kanban, les événements du calendrier, les barres
de frise et l'agenda mobile ; menus sur les favoris et récents, la
corbeille, les widgets (le bouton « … » disparaît), appareils et clés
d'accès, calendriers externes, en-têtes de colonne du tableau et du
Kanban ; éditeur : menu du bloc et des lignes de tableau par appui long
sur la poignée, menu des signets et des commentaires, actions des
suggestions et des commentaires visibles au toucher ; en-tête de base
commun où seuls les onglets défilent, bandeaux mobiles sans barre de
défilement, fil d'Ariane tronqué, « + » et « Calculer » visibles au
toucher. 870 tests verts ; vérifié au navigateur sur ordinateur et en
largeur téléphone.

✅ Livré le 27 septembre 2026 (lot B du polissage, en branche) :
supprimer une propriété depuis le menu de l'en-tête de colonne ou
depuis l'éditeur de propriété, après une confirmation qui dit que les
valeurs sont perdues. La colonne quitte la base, ses valeurs quittent
toutes les entrées (y compris à la corbeille) et leur historique, et
les vues comme les vues liées oublient les filtres, tris, regroupement
et masquages qui la nommaient ; le titre ne se supprime pas. Une
formule ou un cumul qui lisait la colonne affiche une erreur dans sa
cellule. Masquer une colonne Kanban depuis son en-tête : la vue s'en
souvient, et l'entrée « N colonnes masquées » de la barre d'outils les
réaffiche une à une ou toutes. Vérifié par les tests (serveur et
interface), pas au navigateur.

✅ Livré le 28 septembre 2026 : fusionné dans main. Vérifié au
navigateur sur ordinateur : « Supprimer la propriété » depuis le clic
droit sur l'en-tête, confirmation en français, la colonne disparaît et
les entrées restent affichées ; une colonne Kanban masquée le reste
après rechargement (« 1 colonne masquée »), puis se réaffiche depuis la
barre d'outils. 🔴 NON MESURÉ : largeur téléphone et appui long.

**Reste** — Appui long sur un vrai téléphone iOS et Android, sur chaque
surface (tap parasite après l'appui sur l'agenda, glisser sous le menu
sur calendrier et frise, bulle iOS). Vérifier au navigateur la
suppression d'une propriété et le masquage d'une colonne Kanban
(ordinateur et téléphone). Les widgets de tableau de bord et les étapes
de boutons d'action qui nomment une colonne supprimée ne sont pas
nettoyés. Pas de menu dans la vue « + N de plus » du calendrier, le calendrier global et
le widget calendrier. Poignée de bloc à moitié hors de l'écran sur
téléphone. Décisions : les widgets n'ont plus d'indice visible pour
Configurer et Retirer ; Entrée sur un jour du calendrier qui a déjà des
entrées en crée une nouvelle.

---

### `platform/adapt-mobile-layout` · doing

✅ Livré le 25 septembre 2026 : barre de navigation basse, bouton de
création flottant, panneaux qui remontent du bas, cibles tactiles,
appui long dans l'arborescence. Reste ci-dessous.

✅ Livré ensuite, le même jour : Kanban une colonne à la fois, calendrier
et frise en liste chronologique, panneaux fermés d'un glissement, zone
sûre de l'iPhone.

✅ Livré le 26 septembre 2026 : listes chargées par pages (arborescence,
corbeille, historique, journal), barre latérale affichée par morceaux,
et un gros import ne fait plus recharger l'arbre qu'une fois par
rafale.

**Reste** — Vérification sur un vrai téléphone.

**Pourquoi** — La moitié des usages de capture sont mobiles, et
l'interface est aujourd'hui pensée pour un grand écran.

**Périmètre** — Navigation basse, bouton de capture flottant,
présentation en cartes plutôt qu'en tableaux, barre d'outils d'édition
en bas, appui long pour déplacer, panneaux qui remontent du bas,
cibles tactiles confortables.

**Fini quand** — Sur un écran de téléphone, aucune action courante ne
demande de viser ni de zoomer.

**Origine** — `epics.md` Story 10.5 · `MEMORY.md` (report « pagination » et
barre latérale paresseuse à traiter en même temps)

---

## Épic `plugins`

Panels and actions brought by services outside Devotion. Decided on
2026-12-25: a plugin is a **separate service that Devotion calls**, never
code loaded into it. That gives isolation without a WASM runtime, and the
sandbox, event bus and conflict tickets below only matter if a plugin one
day has to run inside Devotion. Protocol: `docs/plugins.md`.

### `plugins/connect-services` · doing (written and tested, real trial left)

**Why**: set up, watch and drive the desk knob from a dashboard, without
code about it in Devotion, and let the next service do the same.

**Scope**: covers the first version of `declare-capabilities`,
`validate-permissions` and `register-widget-types`. Settings → Plugins
(add, approve, remove), a `plugin` widget, live panels, declared actions,
journal. Administrators only, in person. A `dial` part, handled like the
real knob: ring, swipes and tap, with a finger, a mouse or the keyboard.

**Left out**: any access to Devotion's data; rights per person (Voir /
Contrôler / Gérer through the permission graph, a ticket of its own);
new block types.

**Verification**: `plugins_test.rs`, `plugins.test.ts`,
`PluginWidgetBody.test.tsx`, `PluginDial.test.tsx`; then the real knob.

**Risks**: a plugin only has the parts Devotion knows how to draw.

### `plugins/declare-capabilities` · todo · à spécifier

**Pourquoi** — Un module doit annoncer ce qu'il apporte et ce qu'il
exige, avant d'être installé.

**Périmètre** — Manifeste déclaratif : ce qu'il fournit, ce qu'il
consomme, les permissions demandées.

**Origine** — `epics.md` Épic 11 (FR70)

### `plugins/validate-permissions` · todo · à spécifier

**Pourquoi** — Personne n'active un module sans savoir ce qu'il va
lire.

**Périmètre** — Écran de validation des permissions avant activation.

**Origine** — `epics.md` Épic 11 (FR71)

### `plugins/sandbox-execution` · todo · à spécifier

**Pourquoi** — Un module qui plante ne doit pas emporter
l'application.

**Périmètre** — Exécution isolée, plantage contenu.

**Origine** — `epics.md` Épic 11 (FR72)

### `plugins/build-event-bus` · todo · à spécifier

**Pourquoi** — Des modules qui s'appellent directement finissent en
plat de nouilles.

**Périmètre** — Communication par événements et par bases partagées
uniquement ; aucun appel direct entre modules.

**Origine** — `epics.md` Épic 11 (FR73)

### `plugins/register-block-types` · todo · à spécifier

**Pourquoi** — Un module métier a besoin de ses propres briques de
contenu.

**Périmètre** — Des blocs apportés par un module apparaissent au même
niveau que les blocs natifs.

**Origine** — `epics.md` Épic 11 (FR5)

### `plugins/register-widget-types` · todo · à spécifier

**Pourquoi** — Même besoin côté tableau de bord.

**Périmètre** — Des widgets apportés par un module s'ajoutent au
choix existant.

**Origine** — `epics.md` Épic 11 (FR48)

### `plugins/detect-conflicts` · todo · à spécifier

**Pourquoi** — Deux modules qui revendiquent la même chose, ou un
module dont la dépendance manque, doivent être détectés à
l'installation, pas à l'usage.

**Périmètre** — Détection et signalement des conflits et des
dépendances cassées. Un module peut ajouter des étiquettes ; ajouter un
type de donnée reste une évolution du cœur.

**Origine** — `epics.md` Épic 11 (FR74, FR75)

---

## Dette et chantiers transverses

Les quelque trois cents reports hérités ont été triés le 25 septembre
2026 : `docs/deferred-triage.md` fait foi (déjà réglé, corrigé au
passage, ou reste à décider / à construire). Les deux anciennes listes
restent pour l'historique.

Les reports **assumés** (limitation de débit, pagination, journal
d'audit, niveaux de chiffrement, internationalisation, audit
d'accessibilité) sont documentés dans `MEMORY.md` avec leur raison —
ce ne sont pas des oublis.

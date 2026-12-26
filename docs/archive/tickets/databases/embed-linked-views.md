# `databases/embed-linked-views` · doing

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

## Technical appendix (for implementation)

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

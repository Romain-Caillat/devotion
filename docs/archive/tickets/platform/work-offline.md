# `platform/work-offline` · doing (six étapes livrées sur le web ; application installée restante)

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

## Technical appendix (for implementation)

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

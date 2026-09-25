# Tri des reports — 25 septembre 2026

Tri des deux listes de reports héritées de la méthode BMad :
`docs/deferred-work.md` (revue de la première épopée) et
`archive/bmad/implementation-artifacts/deferred-work.md` (revues de
chaque livraison, d'avril à juillet 2026). Les deux listes restent en
l'état, pour l'historique : **ce fichier-ci fait foi**.

Tri fait sur `main` au 25 septembre 2026, après
`access/enforce-write-authorization` (contrôle d'accès sur toutes les
routes). Les numéros de ligne cités par les listes d'origine sont
périmés : les ancres ci-dessous désignent un fichier et un symbole.

## Comment lire

Chaque ligne donne d'abord la conséquence pour l'utilisateur, puis le
verdict, puis l'ancre ou la source. Un report cité plusieurs fois dans
les listes d'origine n'apparaît qu'une fois.

| Verdict | Sens |
| --- | --- |
| **Obsolète** | Déjà corrigé ou devenu sans objet. Vérifié dans le code, ancre à l'appui. |
| **Corrigé ici** | Vrai défaut, petit et sûr, corrigé sur cette branche avec son test. |
| **Report assumé** | Décision déjà prise et motivée dans `MEMORY.md` (reports permanents ou pièges). Pas un oubli. |
| **Couvert** | Un ticket de `TICKETS.md` porte déjà ce travail. |
| **Vrai défaut** | Défaut réel, non corrigé ici (chevauche un ticket en cours, ou demande plus qu'une retouche). |
| **Finition** | Défaut de confort, petit, sans urgence. À regrouper dans une passe de finition. |
| **À décider** | Demande un arbitrage produit avant tout code. |
| **Chantier** | Travail de fond sans ticket à ce jour. |
| **Abandonné** | Ne vaut pas le coût, ou repose sur une hypothèse fausse. |

Vérification : **(vérifié)** = lu dans le code ; **(mesuré)** = exécuté ;
**(déduit)** = lu dans le code sans être reproduit. Une ligne sans aucune
de ces mentions est reprise telle quelle de la liste d'origine, **non
vérifiée**.

---

## Corrigé sur cette branche

- 🔴 Les requêtes de lecture d'un utilisateur connecté (contenu des bases, vues, widgets, résolution des relations) partaient sans son identité, et le serveur les refuse toutes depuis la mise en place du contrôle d'accès du 25 septembre : sur `main`, ces écrans ne se chargent plus → **Corrigé ici** (déduit du code serveur, prouvé par un test côté client ; pas rejoué contre un serveur lancé) · `front/src/lib/graphql.ts` `fetchOptions` · src : connexion (client GraphQL sans jeton)
- Au réveil d'une machine mise en veille, la première lecture partait avec un jeton expiré et échouait (le renouvellement toutes les dix minutes ne tourne pas pendant la veille) → **Corrigé ici** : renouvellement unique puis nouvel essai, comme pour le reste de l'application · `api.ts` `fetchWithRefreshOn401`
- Une base de plus de deux cents entrées liées à des fiches distinctes affichait toutes ses relations « non résolues » : la demande groupée dépassait la limite du serveur et échouait en bloc → **Corrigé ici** · `front/src/lib/api.ts` `getBlocksByIds` · src : premier tableau de bord (plafond de 200 identifiants)
- En passant vite d'un tableau de bord à un autre (ou d'un écran mural à un autre), le titre du premier pouvait rester affiché sous l'adresse du second → **Corrigé ici** · `DashboardView.tsx` chargement par identifiant · src : mode mural
- Commentaires « à sécuriser quand l'authentification arrivera » restés sur des chemins désormais protégés, qui laissent croire à une faille → **Corrigé ici** · `api/graphql/mod.rs` `search_collection_entries`, `blocks_by_ids` ; `collab.rs` en-tête
- Dépendance déclarée deux fois côté serveur, dont une inutilisée en production → **Corrigé ici** · `back/Cargo.toml` `tower`
- Fonction utilitaire jamais appelée dans la grille des tableaux de bord → **Corrigé ici** · `useGridGeometry.ts` `useStateRef`
- Hors listes, trouvé en route : deux tests de connexion échouaient au hasard, parce qu'ils révoquaient ou expiraient les sessions des autres tests lancés en parallèle → **Corrigé ici** · `back/tests/auth_test.rs`

---

## Droits d'accès et sécurité

- Tout le monde sur le réseau pouvait lire et écrire sans compte → **Obsolète** (vérifié) · `middleware/auth.rs` `is_public`, refus par défaut · src : première épopée, et une douzaine de rappels « Gap #4 » (pages, blocs, bases, fichiers, propriétés, widgets, tableaux de bord, disposition, options de propriété, réglages de vue)
- Aucun modèle de permissions → **Obsolète** (vérifié) · `services/permission_service.rs` `PermissionGraph`, `api/rest/access.rs` `Access` · src : première épopée
- Le flux temps réel envoyait chaque changement à tous les abonnés, y compris des pages qu'ils ne voient pas → **Obsolète** (vérifié) · `api/graphql/mod.rs` `block_changed`, filtré par `can_access` · src : première épopée, droits, partage, mode mural
- Contrôle d'accès en écriture non appliqué sur les routes de blocs et les lectures GraphQL → **Obsolète** (vérifié) · `access/enforce-write-authorization`, `read_gate_single`, `read_filter_blocks` · src : partage, liens invités, droits, connexion
- Pas de code d'erreur pour « non connecté » ni « interdit » → **Obsolète** (vérifié) · `error.rs` `Unauthorized`, `Forbidden` · src : première épopée
- Partage à une personne ou au foyer : dialogue, attribution, révocation en cascade → **Obsolète** (vérifié) · `api/rest/permissions.rs` · src : droits
- Pas de code « conflit » pour une modification concurrente → **À décider** (vient avec le jeton de version, voir *Modifications concurrentes*) · `error.rs` · src : première épopée
- Les écritures du navigateur ne sont pas protégées contre la falsification de requête inter-sites → **Obsolète** (vérifié) · le jeton d'accès voyage dans un en-tête, jamais dans un cookie ; le seul cookie (renouvellement) est `SameSite=Strict` · src : colonnes (kanban)
- Le niveau de chiffrement d'une donnée n'est lu par personne → **Couvert** · `access/enforce-encryption-tiers` · src : première épopée, droits, liens invités
- Appareils de confiance, restreints, invités → **Couvert** · `access/register-devices`, `access/enforce-device-scope` · src : première épopée, connexion, droits, mode mural
- Journal d'audit des connexions, des droits et des liens → **Couvert** · `access/build-audit-log` · src : connexion, droits, liens invités
- Aucune limite de débit sur la connexion, le partage et la création de liens → **Report assumé** · `MEMORY.md` reports permanents (limitation de débit)
- Un objet interdit peut encore trahir son existence (recherche, relations, compteurs, contenu des widgets) → **Couvert** · `access/hide-inaccessible-objects` · src : widgets (contrôle du contenu d'un widget), tableaux de bord
- Chemins internes qui acceptent encore l'absence d'utilisateur ou de graphe de droits → **Couvert** · `access/drop-optional-auth-plumbing` · src : partage (forme `Option<Extension<CallerIdentity>>`)
- Une image de couverture pointant vers une adresse `javascript:` exposerait à une injection → **Abandonné** · un navigateur n'exécute pas une telle adresse dans une balise image ; filtrer les schémas reste une hygiène à faire avec `access/sign-file-urls` · src : galerie, calendrier

## Connexion et sessions

- Inscription libre, mot de passe oublié → **À décider** (demande un envoi de mail, absent du produit) · src : connexion
- Double facteur, clé physique, biométrie → **Couvert** · `access/enforce-encryption-tiers` · src : connexion
- Sur l'application native, la session est perdue à chaque redémarrage (jeton gardé en mémoire seulement) → **Couvert** · `platform/integrate-with-os` · src : connexion
- Liste des sessions ouvertes et déconnexion d'un appareil précis → **Couvert** · `access/register-devices` · src : connexion
- Un jeton de renouvellement volé et utilisé avant le propriétaire déconnecte le vrai utilisateur sans alerte ; la lignée n'est pas révoquée → **Chantier** (sécurité, demande une colonne de filiation) · `services/auth.rs` `refresh` · src : revue connexion
- Deux onglets ouverts au même instant peuvent se renouveler en parallèle et déconnecter l'un d'eux → **Vrai défaut** (non reproduit ici) · `front/src/lib/auth.tsx` · src : revue connexion
- Double montage en développement qui renouvelait deux fois → **Obsolète** (vérifié) · garde par référence, commit `9d28ac8` · src : revue connexion
- Servi directement en HTTPS sans relais, le cookie de session perd son drapeau « sécurisé » → **À décider** (dépend du mode de déploiement retenu) · `api/rest/auth.rs` `is_https_request` · lié à `platform/deploy-self-hosted`
- Déplacer un jour les routes de connexion casserait silencieusement la portée du cookie → **Finition** (documenter la contrainte) · `api/rest/auth.rs` `REFRESH_COOKIE_PATH`
- Lecture du cookie fragile face à des cookies en double ou entre guillemets → **Finition** (aucun cas réel rencontré) · `parse_refresh_token_from_cookie`
- Adresse mail internationalisée refusée à l'amorçage mais acceptée à la connexion → **Report assumé** · `MEMORY.md` internationalisation · `services/auth.rs` validation à l'amorçage
- Date de dernière utilisation d'une session jamais mise à jour → **Couvert** (utile seulement avec la liste des appareils) · `access/register-devices`
- La table des sessions grossit sans fin (≈ 17 500 lignes révoquées par an et par utilisateur) → **Chantier** (tâche de nettoyage périodique) · table `sessions`
- Un premier visiteur sans cookie journalise une erreur « jeton invalide » au lieu de « jeton absent » → **Finition** · `api/rest/auth.rs` `refresh`
- Le formulaire de connexion affiche une longueur minimale que le serveur ne vérifie pas → **Finition** (sans objet tant qu'il n'y a pas d'inscription) · `LoginForm.tsx`
- Une redirection vers la connexion n'est écoutée que dans l'écran principal, pas dans l'écran mural → **Obsolète** (vérifié) · l'écran mural est désormais protégé par `RequireAuth`, qui redirige de lui-même · `App.tsx`
- Une nouvelle tentative après renouvellement renverrait un corps vide pour un envoi de fichier → **Finition** (aucun appel concerné aujourd'hui) · `api.ts` `request`
- Les codes d'erreur 401 ne sont pas bornés à une liste connue → **Finition** · `error.rs` `Unauthorized`
- Dépendance `tower` en double → voir *Corrigé sur cette branche*

## Liens invités

- Choisir des entrées précises à partager plutôt qu'une page entière → **À décider** · `ShareDialog` · src : liens invités
- Date d'expiration libre (seuls des préréglages de 1 h à 30 jours) → **Finition** · src : liens invités
- Liens en commentaire ou en écriture (aujourd'hui lecture seule) → **À décider** · colonne `share_tokens.relation` déjà prête
- Une image jointe à une page partagée ne s'affiche pas pour l'invité → **Couvert** · `access/sign-file-urls`
- Un invité dont le lien est révoqué garde son flux temps réel ouvert jusqu'à sa prochaine requête → **Vrai défaut** (fenêtre courte, la requête suivante le coupe) · `block_changed`
- Dans les vues autres que le tableau, les éditeurs de cellule restent affichés en lecture seule ; seule l'écriture est bloquée → **Finition** (le serveur refuse de toute façon) · vues kanban, calendrier, galerie, chronologie
- Un invité qui ouvre une entrée de base sort de l'écran invité et atterrit sur la connexion → **Vrai défaut** (pas de fuite, mauvais parcours) · `DatabaseView` navigation des entrées
- Chiffrement et liens invités → **Couvert** · `access/enforce-encryption-tiers`
- Consultation d'une page par lien, sans compte ; écran invité → **Obsolète** (vérifié) · `GuestView`, `caller_identity_for_share_token` · src : droits, connexion, partage

## Graphe de droits (fonctionnement interne)

- Une entrée, une copie ou une page restaurée n'était pas reportée dans le graphe avant redémarrage → **Obsolète** (vérifié) · `collection_service.rs` création d'entrée, `block_service.rs` `duplicate_page`, `restore_page`
- Pages créées avant l'arrivée des comptes sans propriétaire → **Obsolète** (vérifié) · `permission_service::backfill_orphan_owners` au démarrage
- Dialogue de partage, liste des accès, groupe « foyer » → **Obsolète** (vérifié) · `permissions_by_object`, `get_or_create_household_group`, `ShareDialog.tsx`
- Déplacer une page sous l'un de ses descendants → **Obsolète** (vérifié) · `block_service::move_page` refuse le cycle
- Si l'écriture du propriétaire échoue à la création, le bloc reste sans propriétaire jusqu'au prochain démarrage → **Report assumé** · rattrapé par `backfill_orphan_owners` (compte unique seulement)
- Supprimer un utilisateur ou un groupe laisserait des droits orphelins → **Chantier** (à faire avec la suppression de comptes, qui n'existe pas) · table `permissions`, `granted_by`
- Protection du dernier propriétaire limitée au niveau direct → **Report assumé** · `MEMORY.md` « Last-owner protection is direct-level only »
- Reconstruire le graphe sans redémarrer le serveur → **Chantier** · `PermissionGraph::build_from_db` · src : droits, partage
- Plusieurs instances du serveur synchronisant leur graphe → **Chantier** (sans objet tant qu'une seule instance tourne)
- Droits posés sur une vue plutôt que sur une base → **À décider** · colonne `object_type`
- Une suppression n'est pas notifiée en direct à ceux qui voyaient le bloc → **Vrai défaut** (la page se corrige au rechargement) · `block_changed`
- Changement de droits visible en direct dans le dialogue de partage (aujourd'hui sondage toutes les 5 s) → **Finition**
- Rôle effectif redemandé au serveur à chaque ouverture de vue → **Finition** · `useEffectiveRole`
- Filtrage des listes en mémoire plutôt qu'en SQL → **Report assumé** (rapide à la taille d'un foyer) · `read_filter_blocks`
- Déplacement entre deux branches aux droits différents → **À décider** · `move_page`
- Constante de profondeur maximale en dur → **Report assumé** · `MEMORY.md` « Depth and volume caps are safety belts »
- Avertissements de code mort masqués sur tout le module des droits → **Finition** · `permission_service.rs` `#![allow(dead_code)]`
- Journal de démarrage du graphe bavard dans les tests → **Finition** · `build_from_db`
- Structure de lecture des droits exposée hors du module → **Obsolète** (vérifié) · `db/permissions.rs` `pub(crate) struct TupleRow`
- Tests manquants : parallélisme sur la même attribution, cascade pathologique, création de bout en bout, ordre des extracteurs → **Finition** (tests) · src : droits, partage
- Les utilisateurs de test sont créés avec des paramètres de hachage différents de la production → **Finition** (tests) · `tests/auth_test.rs`

## Tableaux de bord et widgets

- Une disposition corrompue en base s'affiche vide ; le premier ajout de widget écrase alors l'ancienne disposition → **À décider** (récupération destructive assumée à l'époque ; un refus explicite serait plus sûr) · `widget_service::read_layout`
- Une modification de disposition peut contenir un nombre illimité d'éléments → **Obsolète** (vérifié) · corps de requête plafonné à 256 Ko, identifiants uniques et tous présents dans la disposition · `widget_service::patch_layout`
- Envoyer une disposition vide ouvre une transaction pour rien ; une modification de widget sans aucun champ part quand même au serveur → **Report assumé** (choix de la livraison : une requête vide est permise) · `patch_layout`, `patchWidget`
- La modification d'un widget valide sa source en ouvrant une seconde connexion à la base alors qu'elle tient déjà un verrou : dix modifications simultanées (la taille du réservoir de connexions) bloqueraient le serveur jusqu'à expiration → **Vrai défaut** (déduit, improbable pour un foyer) · `widget_service::patch_widget` appelle `validate_new_widget(pool, …)` après `lock_block_in_tx`
- Ajustement au redimensionnement faux pour un widget posé en colonne 10 ou 11 → **Abandonné** (seules d'anciennes dispositions, désormais refusées, sont concernées) · `useGridGeometry`
- Champs vides non nettoyés dans une modification de widget ; identifiants non vérifiés côté navigateur → **Abandonné** (le serveur valide) · `patchWidget`, `addWidget`
- Nom de colonne réduit à des espaces accepté pour un indicateur → **Finition** (le chemin dédié le refuse déjà, faute de colonne à ce nom ; seul le chemin générique l'accepte) · `block_service.rs` validation des indicateurs
- Messages de validation imprécis (doublon sans position), nombre de caractères compté deux fois, tests de taille limités à l'ASCII → **Finition** · `validate_layout_value`, `validate_config`
- Classement des erreurs de validation par morceaux de phrase, fragile à l'ordre → **Report assumé** · `MEMORY.md` conventions (codes d'erreur) · `error::classify_validation`
- Disposition lue côté navigateur sans vérifier les bornes de position → **Finition** · `parseDashboardLayout`
- Verrou pris deux fois à l'ajout d'un widget → **Finition** (sans effet) · `widget_service::add_widget`
- Règles de forme des widgets écrites en double (chemin dédié et chemin générique) → **Report assumé** · `MEMORY.md` « Defence in depth on the generic PATCH » (correction convenue : un vérificateur partagé)
- Plafond de position horizontale redondant, plafond en octets du texte impossible à atteindre, branche inatteignable dans la validation des indicateurs → **Finition** (nettoyage) · `validate_geometry_fields`, `MAX_TEXT_MARKDOWN_BYTES`, `block_service.rs`
- Champs inconnus d'un widget ignorés au lieu d'être refusés → **Finition** · `WidgetLayoutEntry`
- Largeur de cellule qui dérive quand la barre latérale s'ouvre ou se ferme (seul le redimensionnement de la fenêtre est suivi) → **Vrai défaut** · `useGridGeometry`
- Redimensionnement sans aperçu pendant le geste ; pas de fantôme de dépôt pendant le déplacement → **Finition**
- Redimensionner par les autres coins, sélection multiple, annuler pas à pas en mode édition → **Finition** · src : édition de la disposition
- Chevauchement des widgets autorisé → **Report assumé** · `MEMORY.md` « Collision detection on widget drag »
- Déplacement et redimensionnement sur mobile ; widgets empilés en blocs très hauts sur petit écran → **Couvert** · `platform/adapt-mobile-layout`
- Trois arrêts de tabulation par widget ; annonces vocales en chœur à chaque déplacement → **Finition** (accessibilité) · `WidgetFrame.tsx`
- Indicateur : « — » quand aucune entrée ne contribue, sans distinguer « pas d'entrée » de « pas de valeur » ; entiers affichés avec deux décimales → **Finition** · `MetricsWidgetBody.tsx`
- Indicateur : sommes en virgule flottante, calcul côté navigateur au-delà de mille entrées → **Couvert** · `databases/compute-columns` ; `MEMORY.md` « IEEE-754 sums in a finance product »
- Nombres formatés en français en dur → **Report assumé** · `MEMORY.md` internationalisation
- Widget texte : rendu Markdown maison (entités, blocs de code non fermés, liens avec crochets, imbrications) ; pas d'édition sur place ; rendu par l'éditeur plutôt que par un moteur maison → **Finition** · `TextWidgetBody`
- Widget texte : motif d'analyse théoriquement quadratique → **Report assumé** (texte plafonné à dix mille caractères)
- Rendu des corps de widget, abonnement temps réel par source, taille par défaut de chaque type → **Obsolète** (vérifié) · livrés avec `dashboards/ship-widget-types` ; `shared/src/models/widget.rs` `default_geometry`
- Réordonner des widgets dans une liste → **Abandonné** (aucune liste de widgets n'existe)
- Hauteurs de squelette différentes selon le type, balisage du choix de colonne de date, guillemets du texte vide → **Finition**
- Liste relue deux fois après un ajout rapide ; calendrier qui garde un ancien abonnement quand on change sa source ; dialogue qui relit une base déjà chargée ; recherche d'entrées sans annulation → **Finition** (performance) · `ListWidgetBody`, `CalendarWidgetBody`, `WidgetConfigDialog`, `searchCollectionEntries`
- Liste : pas de filtre ni de tri propres au widget → **Couvert** · `databases/manage-named-views` (pointer un widget sur une vue nommée)
- Calendrier : replanifier en glissant une date depuis le widget → **Finition**
- Calendrier : retombe sur le sélecteur si la colonne de date disparaît de la base ciblée → **Finition**
- Dialogue de configuration : pas d'indicateur d'envoi, erreur du sélecteur non effacée, fermeture sans avertir des changements perdus → **Finition**
- Réordonner les tableaux de bord dans la barre latérale → **Chantier** (même geste pour pages, bases et tableaux de bord) · `App.tsx` `handleMovePage`
- Dupliquer un tableau de bord → **Finition** (personne ne l'a demandé) · `duplicate_page` refuse les tableaux de bord
- Toasts d'un écran chargé à la demande perdus (bibliothèque dupliquée entre morceaux du paquet) → **Obsolète** (mesuré) · construction de production du 25 septembre : un seul morceau contient la bibliothèque de toasts ; le piège reste noté dans `MEMORY.md`
- Données d'un tableau de bord chargées en une seule requête serveur, agrégats en SQL → **Couvert** · `databases/compute-columns` pour les agrégats ; le regroupement des requêtes reste un **Chantier** de performance
- Un abonnement temps réel par widget plutôt qu'un par source → **Report assumé** (multiplexé sur une seule connexion, sans coût mesuré)
- Relecture complète du tableau de bord après chaque événement temps réel déjà appliqué ; bref clignotement des sources pendant un rechargement → **Finition** (performance) · `DashboardView.tsx`
- Le sélecteur de base ne suit pas les créations faites ailleurs pendant qu'il est ouvert ; code de liste dupliqué avec le sélecteur de relation → **Finition** · `CollectionListPicker`
- Recherche de bases côté serveur → **Report assumé** (moins de cinquante bases par foyer)
- Toast d'annulation qui s'affiche avant l'issue réelle de l'opération → **Finition** · `WidgetFrame.tsx`
- Une modification de titre identique à l'ancienne valeur serveur n'est pas envoyée → **Obsolète** (vérifié) · le titre passe désormais par la file d'envoi commune et se compare à la dernière valeur connue du serveur · `DashboardView.tsx` `queueSave`
- Plafond d'identifiants côté navigateur → voir *Corrigé sur cette branche*

## Mode mural

- Écran mural sans jeton d'appareil, accessible à qui a l'adresse → **Obsolète** en partie (vérifié) · il demande désormais une connexion ; le jeton d'appareil est **Couvert** par `access/register-devices`
- Ouvrir le détail d'une entrée depuis l'écran mural → **Couvert** · `access/enforce-device-scope`
- Interrupteurs domotiques sur l'écran mural → **Chantier** (aucun widget domotique n'existe)
- Garder l'écran allumé en continu sur une tablette → **Finition** (à faire quand un vrai écran mural le réclame)
- Taille minimale tactile de 44 px sur le champ d'ajout rapide et ailleurs → **Couvert** · `platform/adapt-mobile-layout`
- Pas d'accès clavier au menu contextuel de la barre latérale (dont « ouvrir en mode mural ») → **Vrai défaut** (accessibilité) · `SidebarSection.tsx`
- Sur l'écran mural, puces et lignes gardent l'apparence cliquable alors que le clic ne fait rien → **Finition** · `CalendarWidgetBody`, `ListWidgetBody`
- Perte de réseau au chargement : message figé, pas de nouvelle tentative → **Vrai défaut** (un écran mural doit se rétablir seul) · `WallView.tsx`
- Bascule rapide d'un tableau de bord à l'autre → voir *Corrigé sur cette branche*
- Test du rafraîchissement mural fragile dès qu'un widget s'ajoute au décor → **Finition** (tests) · `WallView.test.tsx`

## Bases : vues et saisie

- Pas de pagination sur les listes (arborescence, corbeille, commentaires, entrées) → **Report assumé** · `MEMORY.md` reports permanents (pagination) · src : première épopée
- Modifications concurrentes de réglages de vue ou de schéma depuis deux onglets : la dernière gagne sans prévenir ; un onglet peut réimposer sa présentation à un autre → **Couvert** · `databases/manage-named-views` pour les vues ; le jeton de version sur le schéma reste **À décider** (voir *Modifications concurrentes*)
- Vue par défaut supprimée puis recréée, ancien identifiant qui répond « introuvable » → **Couvert** · `databases/manage-named-views`
- Couleur des cartes du calendrier fixée par la première colonne de choix ; propriétés affichées choisies automatiquement → **Couvert** · `databases/manage-named-views` (réglages propres à chaque vue)
- Regroupement enregistré par nom de colonne, fragile au renommage → **À décider** (passer à des identifiants de colonne touche tout le stockage) · src : kanban, calendrier
- Une modification refusée par le serveur bloque définitivement les mises à jour en direct de la vue ouverte → **Vrai défaut** (transversal à toutes les vues) · indicateur `localDirty` · src : tableau, kanban, calendrier, galerie
- Pas d'affichage optimiste d'une cellule : la puce effacée reste visible jusqu'à la réponse → **Finition** · `TableView` `handleCellCommit`
- Chaque changement de n'importe quelle page recharge toutes les vues ouvertes (l'événement ne dit pas à quelle base il appartient) → **Chantier** (performance) · `BlockChangeEvent` sans parent · src : tableau, galerie, kanban
- Chaque caractère tapé dans un filtre relance une lecture → **Finition** (performance) · vues galerie, calendrier, kanban
- Éclair de contenu non filtré avant le chargement des réglages de la vue ; cartes de la base précédente visibles pendant le chargement de la suivante → **Finition** · src : galerie
- Lecture de la vue par défaut faite deux fois à l'ouverture → **Couvert** · `databases/manage-named-views` (refonte du flux de données des vues)
- Replanifier au glisser sans alternative au clavier → **Vrai défaut** (accessibilité) · `CalendarGrid.tsx`
- Glisser une puce hors de sa zone quand la capture du pointeur échoue → **Abandonné** (échec de capture quasi inexistant dans un vrai navigateur)
- Calendrier : deux rangées grisées les mois courts ; « aujourd'hui » calculé en temps universel ; dates tronquées mal rangées → **Finition** · `CalendarGrid.tsx`
- Chronologie : deuxième glisser de la même barre avant la fin du premier écrase l'état de retour arrière → **Finition** · `TimelineView.tsx` `handleBarDragStart`
- Chronologie : pas de retour arrière si le glisser commence sans son signal de départ → **Obsolète** (vérifié) · l'instantané est pris au départ du glisser, `handleBarDragStart`
- Chronologie : entrées au-delà de huit rangées empilées sans indicateur « +N » → **Finition** · `TimelineGrid.tsx`
- Chronologie : calcul de rangées fragile si le plafond de barres visibles était levé → **Abandonné** (inatteignable sous le plafond)
- Annonces vocales du calendrier et de la chronologie en anglais en dur → **Couvert** · `platform/translate-the-interface`
- Colonnes kanban orphelines de même libellé qui se confondent → **Abandonné** (sans effet, elles ne reçoivent pas de dépôt)
- Liste d'options envoyée sans plafond côté navigateur → **Abandonné** (le serveur plafonne)
- Minuterie de sauvegarde différée relancée à chaque rendu → **Finition** (à corriger quand un second usage apparaîtra) · `useDebouncedEffect`
- Changement de base affichée sans démontage : la vue peut garder les réglages de la précédente → **Finition** (aucun parcours ne le déclenche aujourd'hui) · `TableView`
- Création d'entrée perdue de vue si l'on change de présentation pendant l'envoi → **Finition**
- Présentation absente d'une requête traitée comme « tableau » → **Finition** (contrat à documenter ; le client l'envoie toujours)
- Calendrier sans colonne de date accepté par le serveur → **Report assumé** (choix délibéré, l'interface gère le cas vide)
- Aucune alternative quand une vue par défaut ne se charge pas : retombe sur le tableau sans prévenir → **Finition**
- Filtres invalides d'une vue enregistrée ignorés sans le dire → **Finition**
- Tri de texte selon la langue du serveur plutôt qu'un ordre fixe → **Finition**
- Regroupement éclaté en deux groupes quand la casse diffère entre schéma et valeurs écrites hors de l'application → **Report assumé** · `MEMORY.md` « Case folding is not Unicode-aware »
- Comparaisons de casse fausses pour le turc et l'allemand, normalisation Unicode, caractères de contrôle C1 dans les noms d'options → **Report assumé** · `MEMORY.md` « Case folding is not Unicode-aware »
- Grands entiers qui perdent leur précision dans les filtres numériques → **Report assumé** · `MEMORY.md` « IEEE-754 sums in a finance product »
- Renommer plusieurs options de choix fait une mise à jour par option → **Report assumé** (pas de contrainte de performance sur le kanban)
- Kanban : pas de gestion tactile fiable du glisser → **Couvert** · `platform/adapt-mobile-layout`
- Générateur d'identifiants absent des vieux navigateurs embarqués → **Abandonné** (l'application native embarque un navigateur récent)
- Mise en forme : largeur de grille de la galerie recopiée quatre fois ; élément `<details>` contrôlé fragile ; mise à jour de puces d'étiquettes en rafale → **Finition**
- Un autre onglet supprime ou renomme une propriété en cours d'édition : enregistrement qui échoue en boucle → **Finition**
- Accessibilité : en-têtes de colonne, légende de groupe d'étiquettes, indices invisibles au clavier sur les présentations désactivées, arbre ARIA de la barre d'outils → **Report assumé** · `MEMORY.md` reports permanents (audit d'accessibilité)
- Débordement de la liste d'étiquettes quand les modules en ajouteront → **Couvert** · épic `plugins`
- Tableau groupé non virtualisé au-delà de dix mille entrées → **Finition** (performance)
- Mémorisation des cartes et puces pour éviter les rendus inutiles → **Finition** (performance) · `KanbanCard`, `GalleryCard`
- Confinement du rendu sur les conteneurs de vue → **Obsolète** en partie (vérifié) · appliqué à l'éditeur et aux tableaux de bord ; `MEMORY.md` « Tailwind v4 has no `contain-*` utility »
- Toujours relire depuis le serveur plutôt que depuis le cache du client → **Report assumé** (choix délibéré, protégé par un test) · `api.test.ts` ; l'invalidation fine du cache reste un **Chantier** de performance
- Plafond de longueur des noms de colonne en caractères plutôt qu'en octets → **Couvert** · `platform/export-data`

## Relations entre bases

- Vérification de la base cible faite hors du verrou de schéma → **Report assumé** (décision de la livraison : verrouiller la cible sérialiserait toutes les créations)
- Changer la base cible d'une relation refusé → **Report assumé** · `MEMORY.md` « Destructive re-targeting is not supported »
- Création d'une entrée liée qui peut aboutir après fermeture du sélecteur → **Finition**
- Sélecteur de cible qui affiche « sélectionné » avant d'avoir chargé la liste → **Finition**
- Recherche d'entrées qui tronque en silence au-delà de cinquante → **Obsolète** en partie (vérifié) · le point d'entrée GraphQL refuse désormais une limite hors bornes
- Schéma corrompu côté navigateur non vérifié → **Abandonné** (le serveur fait autorité)
- Plafond d'identifiants résolus → voir *Corrigé sur cette branche*

## Barre latérale et navigation

- Adresse inconnue dans l'application : zone centrale vide, sans page « introuvable » → **Vrai défaut** · `App.tsx` routes internes sans repli ; laissé pour ne pas croiser `dashboards/set-home-screen`, qui réécrit ces routes
- « Copier le lien » ne dit rien si le presse-papiers refuse → **Finition** · `SidebarSection.tsx`, `PageTree.tsx`
- « Copier le lien » impossible à retirer d'une section → **Abandonné** (aucune section ne le demande)
- Libellé « New … » obtenu en retirant un « s » final → **Couvert** · `platform/translate-the-interface`
- Renommer une page supprimée entre-temps mène à une adresse de page, même pour un tableau de bord → **Finition** · `App.tsx` `handleRenamePage`
- Renommer une base ne place pas le curseur dans son titre → **Vrai défaut** · `DatabaseView` n'exploite pas la demande de focus ; laissé pour ne pas croiser `databases/manage-named-views`
- Dupliquer une base depuis un menu lancé par erreur : message d'erreur générique → **Finition** (l'entrée de menu est masquée)
- Une section repliée ne se déplie pas après y avoir créé un élément ; favoris et récents perdent leur état replié quand ils se vident → **Finition**
- Recherche des pages refaite à chaque rendu → **Finition** (performance)
- Fonction d'arborescence mal nommée (elle rend aussi les bases) → **Finition** · `db::list_page_tree`
- Tests de la barre latérale fragiles (presse-papiers non restauré, parcours du DOM) → **Finition** (tests)

## Éditeur

- Montée de version de l'éditeur (Plate 53) : raccourcis Markdown à réécrire, sérialisation qui change, nouveaux modules (notes de bas de page, diagrammes, tabulation dans les blocs) → **Chantier** · `MEMORY.md` « Plate is upstream, never forked »
- Charger les modules lourds de l'éditeur à la demande → **Report assumé** · `MEMORY.md` « Plugins cannot be lazy-loaded »
- Historique des versions d'une page → **Couvert** · `editor/restore-page-history`
- Statistiques de page (mots, vues, dernières modifications) → **Chantier**
- Pleine largeur par page → **Obsolète** (vérifié) · `editor/align-the-page-body-with-its-title`
- Note d'architecture sur l'éditeur (Plate utilisé tel quel, surface de personnalisation) → **Obsolète** · reprise dans `MEMORY.md` « Plate is upstream, never forked »
- Choix de police par page → **Finition**
- Mention d'une personne avec notification → **Couvert** · épic `alerts`
- Curseurs des autres personnes en édition simultanée → **Couvert** · `editor/anchor-live-editing-server-side`
- Verrouiller une page contre les modifications accidentelles → **Finition**

## Autres chantiers produit

- Extension de navigateur pour capturer une page web → **Couvert** · épic `capture`
- Interface mobile dédiée → **Couvert** · `platform/adapt-mobile-layout`
- Automatisations de base (déclencheur, action) → **Couvert** · `intelligence/automate-workflows`
- Connexions à des services tiers → **Couvert** · épic `plugins`

## Qualité des tests et outillage

- Aucun contrôle d'accessibilité automatique dans la suite → **Report assumé** · `MEMORY.md` reports permanents
- Tests annoncés et jamais écrits : clavier et annonces des widgets, mode édition, géométrie, rendu des relations, plafond d'aperçus du kanban, base mêlant date et choix, concurrence d'ajout de colonne, verrou de validation des relations → **Finition** (tests) · à écrire seulement s'ils attrapent un défaut plausible (`MEMORY.md` « Tests earn their place »)
- Test de configuration de widget qui ne peut pas échouer → **Finition** (à supprimer)
- Tests de performance hors intégration continue → **Report assumé** (choix explicite : garder la suite rapide)

## Modifications concurrentes

- Aucune version ni jeton d'état sur les réglages de vue, le schéma, le glisser en kanban → **À décider** · une seule décision pour tout le produit (dernier qui écrit gagne, ou refus avec conflit), à trancher avec `platform/resolve-conflicts`

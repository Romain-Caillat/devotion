---
type: adversarial-review-resolution
date: 2026-04-08
reviewer: cynical adversarial review
source_sessions:
  - brainstorming-session-2026-04-07-001.md
  - brainstorming-session-2026-04-07-002.md
findings_count: 12
findings_resolved: 12
status: complete
---

# Adversarial Review — Résolutions

**Date:** 2026-04-08
**Participant:** Rcaillat
**Objet:** Résolution des 12 findings de la revue critique des sessions de brainstorming 001 et 002

## Contexte

Après deux sessions de brainstorming (cadrage global + socle Notion-like), une revue critique adversariale a révélé 12 failles, contradictions ou angles morts dans le design. Ce document contient la résolution actée pour chacun d'eux, ainsi que les décisions architecturales complémentaires qui en découlent.

Les 12 findings ont été traités dans un ordre de criticité pour le design du socle.

---

## Finding #2 — Zero-knowledge vs IA qui croise tout

**Le problème :** Contradiction directe entre la volonté d'une IA qui croise toutes les données pour révéler des patterns, et le chiffrement zero-knowledge des données critiques qui rend ces données invisibles au serveur (et donc à un LLM cloud).

### Résolution

**Modèle hybride à 3 niveaux avec déverrouillage ponctuel et LLM local pour le sensible**

#### 3 niveaux de chiffrement par défaut

| Niveau | Nom | Lisible par | Exemples |
|---|---|---|---|
| **1** | Zero-knowledge strict | Client uniquement | Mots de passe, journal intime, documents juridiques critiques |
| **2** | Chiffré serveur avec audit | Serveur + LLM local | Santé, finances, données privées |
| **3** | Chiffré au repos | Serveur + tout le système | Domotique, media, données du foyer |

#### LLM dual

- **LLM local** — tourne sur la machine cliente (ton serveur self-hosted), peut lire les niveaux 1 et 2 sans rien envoyer à l'extérieur. Permet les corrélations sensibles sans exposition.
- **LLM cloud optionnel** — pour les tâches gourmandes sur données non sensibles. Ne touche jamais aux données de niveau 1.

#### Déverrouillage ponctuel

- Pour utiliser un LLM cloud sur des données sensibles, l'utilisateur déverrouille explicitement un périmètre précis pour une requête donnée
- Audit log systématique de ces déverrouillages
- Modèle analogue à une validation 3D Secure pour un paiement

#### Implications pour le tag `encrypted`

Le tag unique `encrypted` de la session 002 est remplacé par **3 tags distincts** :
- `zero-knowledge`
- `encrypted-server`
- `encrypted-rest`

Chaque database choisit son niveau à la création.

---

## Finding #11 — Contrat plugin non défini

**Le problème :** "Extensible par plugins" était un slogan sans définition du périmètre réel des capacités d'un plugin et sans règles d'interaction entre plugins.

### Résolution

**Plugin = templates + logique métier + connecteurs API + nouveaux blocks/vues via interface contractuelle, avec interactions multi-mode entre plugins**

#### Capacités d'un plugin

- **Templates** — Databases pré-configurées avec propriétés, vues, workflows
- **Logique métier** — Workflows et formules spécifiques au domaine
- **Connecteurs API** — Intégration avec services externes via SDK fourni par le socle
- **Nouveaux blocks** — Via interface contractuelle (pas d'accès brut à l'UI)
- **Nouvelles vues** — Via interface contractuelle (plan de maison, graphiques spécialisés...)
- **Événements émis** — Déclarés dans le manifeste
- **Événements écoutés** — Déclarés dans le manifeste

#### Modes d'interaction inter-plugins (3 modes combinés)

1. **Event bus** — Pour le temps réel : un plugin émet un événement, d'autres l'écoutent
2. **Databases partagées** — Pour la donnée persistante qui vit longtemps
3. **Interdiction stricte des appels directs** plugin-à-plugin (évite le couplage fort)

#### Manifeste déclaratif (type Android)

Chaque plugin déclare à l'installation :
- Ce qu'il **fournit** (databases, blocks, vues, événements émis, endpoints)
- Ce qu'il **consomme** (événements écoutés, databases lues/écrites)
- Ses **permissions** (accès réseau, accès données sensibles, portée d'écriture)
- L'utilisateur **valide explicitement** avant activation

#### Gestion des conflits

- Conflit de création de database → erreur à l'installation
- Plusieurs listeners sur un événement → OK, tous reçoivent
- Dépendance cassée → alerte + cascade de désactivation

#### Sandbox

- Chaque plugin tourne dans son propre contexte
- Communique avec le socle via une API bien définie
- Bug ou crash d'un plugin n'impacte pas les autres

---

## Finding #8 — Multi-utilisateur absent du modèle de données

**Le problème :** La session 001 évoquait le multi-utilisateur, mais la session 002 concevait tout en mono-utilisateur. Pas de modèle de permissions, pas de notion de propriétaire, pas de partage granulaire.

### Résolution

**Multi-utilisateur avec permissions granulaires basées sur Zanzibar**

#### Modèle Zanzibar

Système de tuples relationnels : `(objet) # (relation) @ (sujet)`

Exemples :
- `database:finances#owner@user:rcaillat`
- `database:finances#viewer@group:foyer`
- `page:journal-intime#owner@user:rcaillat` (personne d'autre)

#### Relations de base

- `owner` — propriétaire, tous droits
- `editor` — peut lire et modifier
- `viewer` — lecture seule
- `commenter` — peut ajouter des commentaires sans modifier

#### Granularité

- Permissions au niveau : database, page, bloc, propriété, vue, dashboard
- Héritage naturel : database → pages → blocs
- Groupes définissables : `group:foyer`, `group:famille-elargie`

#### Identités

- Admin principal (toi) peut créer/inviter d'autres utilisateurs
- Support SSO possible (Authelia, Authentik)

#### Cas limites couverts

- **Journal intime** : `page:journal#owner@user:rcaillat` uniquement, pas d'héritage
- **Finances partagées** : `database:finances#viewer@group:foyer` + `database:finances#editor@user:rcaillat`
- **Zero-knowledge par utilisateur** : le niveau 1 de chiffrement est lié à une identité, personne d'autre ne peut déchiffrer
- **LLM local context-aware** : le LLM hérite des permissions de l'utilisateur qui le sollicite — il ne peut lire que ce que cet utilisateur a le droit de voir

#### Extensibilité plugins

- Les plugins peuvent déclarer leurs propres types de relations dans leur manifeste
- Ex: un plugin "Santé" peut définir une relation `medical-proxy` pour un partage ponctuel avec un médecin

#### Défaut simple, puissance à la demande

- Création d'un objet → par défaut, owner = créateur, personne d'autre
- Partage rapide via presets : "partager avec le foyer", "partager en lecture avec untel"
- Permissions fines accessibles pour les cas avancés

---

## Finding #4 — Frontière types vs tags floue

**Le problème :** L'analogie SQL types/contraintes était séduisante mais sans critère de décision objectif. `encrypted`, `workflow`, `auto-captured` étaient classés comme tags alors qu'ils touchent au stockage et au lifecycle.

### Résolution

**Système à 3 niveaux : Types / Décorateurs / Tags avec critère de décision objectif**

#### Définitions

- **Type** = l'essence de la donnée. Sans lui, la donnée n'existe plus.
- **Décorateur** = transformation technique qui change le stockage ou le lifecycle, sans changer la nature de la donnée.
- **Tag** = règle métier qu'on applique à la donnée, sans changer ni sa nature ni son traitement technique.

#### Règle de décision

| Question | Catégorie |
|---|---|
| "Sans ça, la donnée n'existe plus ?" | **Type** |
| "Sans ça, la donnée existe mais est stockée/traitée différemment ?" | **Décorateur** |
| "Sans ça, la donnée existe pareil mais sans cette règle ?" | **Tag** |

#### Analogie mentale — la voiture

- **Type** = carrosserie (berline, SUV...) — sans elle, pas de voiture
- **Décorateur** = motorisation, peinture (électrique, rouge...) — transforme sans changer la nature
- **Tag** = obligations légales (assurance, contrôle technique...) — règle externe qui ne change pas la voiture

#### Classification des éléments existants

| Catégorie | Éléments |
|---|---|
| **Types** | Texte, Nombre, Date, Booléen, Select, Multi-select, Relation, Fichier, API/Embed, Formule, Rollup |
| **Décorateurs** | `zero-knowledge`, `encrypted-server`, `encrypted-rest`, `workflow`, `auto-captured` |
| **Tags** | `required`, `indexed`, `shared`, `deprecated` |

#### Extensibilité

- Plugins peuvent ajouter de nouveaux **tags** librement
- Plugins peuvent ajouter de nouveaux **décorateurs** via une API contractuelle (car ça touche au stockage/lifecycle)
- Nouveaux **types** nécessitent une évolution du socle (cas rare)

---

## Finding #3 — Query engine cross-database non détaillé

**Le problème :** "Query engine type SQL" sur des schémas dynamiques hétérogènes est un problème technique majeur. Le calendrier global transversal était la killer feature, mais son mécanisme technique n'était pas défini.

### Résolution

**Query engine cross-database basé sur tags sémantiques + index inversé + moteur de requête structuré**

#### 1. Tags sémantiques sur les propriétés

Le socle définit un set de tags sémantiques qui décrivent l'**intention** d'une propriété :

- `is-deadline` — échéance à venir
- `is-event` — événement ponctuel
- `is-location` — lieu (adresse, GPS, pièce...)
- `is-amount` — valeur monétaire
- `is-person` — référence à un humain
- `is-file` — pièce jointe indexable
- `is-status` — état dans un workflow
- *Extensible par les plugins*

Chaque propriété peut être taguée sémantiquement à sa création.

#### 2. Index inversé global

Le socle maintient un index central indexé par :
- Type de propriété
- Tag sémantique
- Owner / espace de permissions Zanzibar
- Décorateurs pertinents (`zero-knowledge` → pas indexable)

Mis à jour à chaque écriture. Queries globales en millisecondes.

#### 3. Moteur de requête structuré

API de requête structurée (inspiration GraphQL simplifié). Exemple conceptuel :

```
query {
  all_properties(
    semantic_tag: "is-deadline"
    filter: { date: { gte: today, lte: today + 30d } }
    permissions: current_user
  ) { ... }
}
```

#### 4. Interface utilisateur double

- **Builder visuel** pour construire une query simple par clic
- **Langage naturel via LLM** — "montre-moi toutes les échéances du mois prochain" → le LLM traduit en requête structurée

#### 5. Vues globales = requêtes sauvegardées

Chaque vue globale est un objet de première classe :
- Stockée, versionnée, partageable via Zanzibar
- Affichable dans un dashboard ou consultable directement

#### 6. Matérialisation à la carte

- **Temps réel** pour les queries rapides ou peu fréquentes
- **Matérialisée** pour les vues consultées très souvent (calendrier global)
- Choix automatique par le socle selon usage

#### Responsabilité des plugins

Les plugins taguent sémantiquement les propriétés qu'ils créent. Le socle expose l'API de tag sémantique.

---

## Finding #6 — Scope et réutilisation des workflows LLM

**Le problème :** Le modèle "validation au premier usage, réutilisable ensuite" pour les workflows créés par LLM avait des failles (réutilisation hors contexte, effets irréversibles, accumulation de pouvoir).

### Résolution

**Validation à 4 niveaux de risque avec expiration, audit et protection cascade**

#### Niveau de risque calculé automatiquement

Dérivé des permissions du workflow (Zanzibar + manifest du plugin) :

| Niveau | Critère | Validation |
|---|---|---|
| **Faible** | Lit/affiche uniquement des données | Validation unique permanente |
| **Moyen** | Modifie des données internes | Validation unique permanente |
| **Élevé** | Action externe réversible (notifs, IoT modifiable) | Validation unique avec **expiration 3 mois** |
| **Critique / Irréversible** | Action externe irréversible (paiement, mail sortant, action physique bloquante) | **Re-validation à chaque exécution** — pas de permanent possible |

#### Détection automatique du niveau critique

Actions tagées "irréversible" au niveau plugin/socle et forçant le niveau critique :
- Transactions bancaires
- Envoi de mail/SMS à un tiers externe
- Modification de données médicales partagées avec un professionnel
- Coupure de systèmes vitaux (chauffage hiver, réfrigérateur, sécurité)

#### Audit log

- **Chaque exécution** loggée : timestamp, paramètres, déclencheur, résultat
- L'audit log est une **database de première classe** dans le système
- Consultable, filtrable, queryable
- Protégé en écriture (seul le socle peut écrire)

#### Protection cascade

- Un workflow A qui déclenche un workflow B non validé → **blocage** et demande de validation groupée de A+B
- Évite qu'un workflow "englobant" contourne la validation des sous-workflows
- Une chaîne ne peut pas dépasser les permissions de chaque maillon

#### Révocation

- Tout workflow validé peut être **révoqué à tout moment** depuis l'audit log
- Révocation immédiate, bloque les exécutions futures
- Historique d'exécutions conservé même après révocation

#### Dry-run (niveaux élevé et critique)

- Le LLM propose un dry-run avant première exécution : "voici ce que je vais faire, avec ces paramètres précis"
- Validation de l'action concrète, pas juste du template abstrait

#### Expiration

- Validations niveau Élevé expirent à 3 mois par défaut
- Notification avant expiration : "tu veux reconduire ?"
- Exécution après expiration → re-validation requise

---

## Finding #12 — Synchronisation offline/online

**Le problème :** Le modèle assumait une connectivité permanente, incompatible avec les usages mobiles réels (métro, avion, zone blanche).

### Résolution

**Architecture 3 zones (LAN/WAN/offline) avec réplication sélective et résolution CRDT**

#### Architecture en 3 zones réseau

| Zone | Contexte | Accès |
|---|---|---|
| **LAN** | Réseau local de la maison | Accès direct au serveur, latence minimale |
| **WAN** | Internet hors du LAN | Tunnel sécurisé auto-provisionné (Tailscale/Wireguard) |
| **Offline** | Pas de connexion | Cache local + file de modifications en attente |

Détection automatique du contexte réseau — le client adapte son comportement sans intervention.

#### Réplication sélective par tag

| Tag | Comportement | Exemples |
|---|---|---|
| `always-offline` | Répliqué complètement sur chaque device | Calendrier, contacts récents, notes, listes de courses |
| `opportunistic-cache` | Cache à la demande | Factures, documents, photos récentes |
| `online-only` | Jamais répliqué localement | Données zero-knowledge, journal intime, mots de passe |

Le socle expose ces tags, les plugins peuvent les déclarer sur leurs databases.

#### Modifications offline

- Autorisées sur toutes les données `always-offline` et sur le cache `opportunistic-cache`
- Stockées dans une file de modifications locale avec timestamp et contexte
- Synchronisation automatique à la reconnexion

#### Résolution de conflits via CRDT

- Structures de données en CRDT (Conflict-free Replicated Data Types)
- Avantage : pas de conflit par construction — deux modifications simultanées convergent
- Cas couverts : texte collaboratif, listes, compteurs, sets
- Fallback versioning avec résolution manuelle pour les cas non CRDT (uploads...)

#### LLM dual

- **LLM principal** — sur le serveur, plein pouvoir, inaccessible hors ligne
- **Micro-LLM embarqué** sur chaque device client, capacités réduites, disponible offline :
  - Catégorisation rapide d'une photo
  - OCR
  - Structuration basique d'une note vocale
  - Actions différées synchronisées à la reconnexion

#### Capture offline

- Photos, notes, enregistrements vocaux stockés dans la file locale
- Micro-LLM fait un premier traitement
- À la reconnexion, LLM principal prend le relais pour analyse approfondie

#### Sécurité offline

- Données répliquées localement restent chiffrées au repos sur le device
- Déverrouillage biométrique/PIN obligatoire pour données sensibles offline
- Données `online-only` ne sortent jamais du serveur — aucun risque en cas de vol

#### Tunnel WAN auto-provisionné

- Devotion installe automatiquement un tunnel Tailscale ou Wireguard entre serveur et devices
- Pas de configuration manuelle de VPN
- Sécurité by design, pas de port exposé en clair sur internet

---

## Finding #9 — Déduplication dans la capture omnivore

**Le problème :** Avec 7 modes de capture, le même événement du monde réel peut arriver par plusieurs canaux (facture par mail + photo, rdv par sync + mail + dictée...), créant des doublons.

### Résolution

**Modèle Événement racine + Sources multiples avec déduplication hybride et priorité de source**

#### Modèle fondamental

**`Source`** — chaque capture brute
- Créée à chaque ingestion (sync, photo, vocal, forward, import...)
- Contient les données brutes, le canal d'origine, le timestamp, le niveau de confiance
- Jamais supprimée, jamais modifiée (immuable, append-only)

**`Event`** — entité racine qui agrège des sources
- Représente un événement du monde réel
- Contient les propriétés résolues (celles qui font foi)
- Lié à une ou plusieurs Sources via une relation

#### Pipeline d'ingestion

1. Capture arrive → création d'une `Source`
2. Le socle cherche un `Event` existant qui pourrait correspondre
3. **Règles déterministes** appliquées en premier (rapide)
4. Si ambigu → **LLM local** fait un matching sémantique
5. Si confiance élevée → attachement automatique à l'Event existant
6. Si confiance faible → création d'un nouvel Event OU demande de validation humaine

#### Règles déterministes

Utilisent les tags sémantiques du Finding #3 :
- Même émetteur + même date + même montant dans une fenêtre ±7 jours → même événement
- Même référence externe (ID Doctolib, référence de facture) → même événement
- Paramètres configurables par utilisateur ou plugin

#### LLM local en fallback

- Appelé uniquement sur les cas ambigus (≈5-10%)
- Compare sémantiquement les sources récentes
- Propose une action avec un score de confiance
- Audit log de chaque décision LLM

#### Priorité de source

Table par type de propriété (ou tag sémantique) :

| Propriété | Ordre de priorité |
|---|---|
| Date d'un rdv | Modification manuelle utilisateur > sync calendrier > mail > capture vocale |
| Montant d'une facture | Sync bancaire > PDF officiel > photo OCR > estimation vocale |
| Adresse d'un lieu | Sync API (Maps) > mail > vocal |

- Configurable globalement, surchargeable par plugin
- Source prioritaire fait foi dans l'Event, les autres restent en historique

#### Relations sémantiques (paiement / facture)

- Pas des doublons mais des entités liées
- Relation Zanzibar : `facture:X#paid-by@payment:Y`
- Le LLM local peut proposer ces liaisons lors de l'ingestion d'un paiement bancaire

#### Validation humaine en cas d'incertitude

- Source créée mais en attente d'attachement
- Notification : "cette facture ressemble à celle-ci, c'est un doublon ?"
- Interface simple (un tap pour valider/rejeter)
- Apprentissage implicite — les décisions alimentent des règles personnalisées

#### Audit complet

- Toutes les sources conservées pour toujours
- On peut toujours remonter à l'origine exacte d'une donnée
- Utile pour obligations légales

#### Fenêtre de déduplication

- Par défaut ±7 jours pour factures, rdv, transactions
- Configurable par type
- Ajustable par plugin

---

## Finding #1 — Frontière intégrer vs réimplémenter

**Le problème :** "Remplacer 1000 outils spécialisés" est irréaliste. Les outils existants (Home Assistant, Jellyfin, agrégateurs bancaires...) représentent des années de développement. Où est la ligne entre remplacer, intégrer, embedder ?

### Résolution

**Classification par domaine + metadata layer universel + qualification du niveau de connectabilité**

#### Stratégie par défaut

- **Devotion = metadata layer universel** pour les données lourdes externes
- Le socle stocke les **métadonnées** et les **relations**, pas les données volumineuses
- Les plugins sont des **connecteurs + adaptateurs** vers les outils existants
- Remplacement limité aux domaines centraux ou sans outil mature

#### Grille de décision par domaine

| Critère | Poids |
|---|---|
| Maturité d'un outil open-source existant | Élevé |
| Criticité / sensibilité des données | Élevé |
| Valeur de l'intégration IA cross-domaine | Moyen |
| Coût de maintenance si réimplémenté | Élevé |
| Fréquence d'usage | Moyen |

#### Niveau de connectabilité des outils externes

| Niveau | Description | Exemples | Implication |
|---|---|---|---|
| **Open** | API REST/GraphQL documentée, webhooks, standards | Home Assistant, Jellyfin, Immich, Vaultwarden, CalDAV | Connexion profonde possible, bidirectionnelle |
| **Limited** | API partielle ou non officielle, doc pauvre | Certains outils moins matures | Connexion partielle, souvent lecture seule |
| **Scraping** | Pas d'API, interface web uniquement | Certains sites administratifs | Dernier recours, fragile |
| **Closed** | Complètement fermé | Apps mobiles sans backend ouvert | Impossible : embed iframe, remplacer, ou abandonner |

#### Stratégie par niveau de connectabilité

| Niveau | Stratégie |
|---|---|
| **Open** | Connecte — plugin avec connecteur complet, bidirectionnel si possible |
| **Limited** | Connecte en lecture + metadata layer |
| **Scraping** | Évite sauf si critique et pas d'alternative |
| **Closed** | Embed basique OU Remplace si coeur OU Abandonne |

#### Attribution stratégique par domaine

| Domaine | Stratégie | Outil cible typique | Niveau |
|---|---|---|---|
| Notes, documents, databases | **Remplace** | — | Coeur Devotion |
| Calendrier | Connecte bidirectionnel | CalDAV | Open |
| Contacts | Connecte bidirectionnel | CardDAV | Open |
| Mots de passe | Connecte OU Remplace | Vaultwarden | Open |
| Finances / banque | Connecte lecture + enrichissement | Agrégateur (Bridge, Powens) | Limited |
| Domotique | Connecte bidirectionnel | Home Assistant | Open |
| Media (films, séries) | Connecte metadata + embed lecteur | Jellyfin | Open |
| Photos | Connecte metadata | Immich, Photoprism | Open |
| Email | Connecte lecture | IMAP | Open |
| Notes santé | **Remplace** | — | Pas d'outil mature |
| Inventaire matériel | **Remplace** | — | Coeur Devotion |
| Projets perso | Remplace + Connecte Claude Code | Claude Code | Open |
| Documents administratifs | **Remplace** + Connecte email | — | Pas d'outil mature |

#### Principe de dépendance minimale

- Quand Devotion connecte un outil externe, il stocke ses propres métadonnées en doublon
- Si l'outil externe disparaît, Devotion garde au moins la trace de ce qui a été indexé
- Pas de dépendance fatale — Devotion reste fonctionnel même si un outil tiers devient indisponible

---

## Finding #5 — MVP blocks vs set complet

**Le problème :** "Set complet de blocks dès le départ" entre en tension avec la valeur "solidité avant vitesse". Un rich text editor complet est un projet de plusieurs mois pour un solo dev.

### Résolution

**Éditeur custom Devotion avec ProseMirror comme moteur bas niveau, phasage par valeur livrée**

#### Architecture de l'éditeur

- **Moteur bas niveau** : ProseMirror (transactions, schéma de document, sélection, undo/redo, collaboration)
- **Couche Devotion** : tous les blocks, le rendu, l'UI, les interactions, les raccourcis, le drag & drop, les menus contextuels, les intégrations avec les plugins
- **Pas de framework d'éditeur opinionated** (pas de TipTap, pas de BlockNote, pas de Lexical)
- Contrôle total sur l'identité de Devotion, pas de perte de temps sur le moteur éprouvé

#### Set de blocks complet dès le départ

Décision maintenue : le set complet est disponible au lancement du socle.

Blocks cibles :
- Paragraphes, Headings (H1-H3)
- Listes (bullet, numbered, toggle, checklist)
- Images, Videos, Fichiers attachés
- Embeds (YouTube, Twitter, etc.)
- Code blocks avec syntax highlighting
- Quotes / Callouts
- Dividers
- Tables inline
- Toggles nestés récursifs
- Colonnes / layouts
- Mentions (pages, personnes, databases)
- Liens

#### Phasage par valeur livrée

Principe : **à chaque jalon, Devotion doit résoudre une vraie tâche de la vraie vie.**

| Jalon | Livrable | Valeur |
|---|---|---|
| **J1 — Socle éditeur** | Éditeur blocks + databases + propriétés typées + vue tableau locale | Premières notes, première database "Factures" manuelle |
| **J2 — Killer feature** | Vues globales transversales + calendrier global | Vue unifiée de toutes les dates |
| **J3 — Douleur n°1** | Plugin Finances + pipeline de capture (photo + forward mail) | La gestion documentaire fonctionne vraiment |
| **J4 — IA native** | LLM local + query engine + automations basiques | Capture auto-catégorisée, premières automations |
| **J5 — Extension** | Plugins domotique, santé, calendrier/contacts, etc. | Couverture des domaines de vie |

Chaque jalon est une version utilisable de Devotion, pas un palier intermédiaire mort.

#### Claude Code comme multiplicateur

- Claude Code accélère l'implémentation de chaque jalon
- Stratégie : Claude Code lit les patterns dans les libs open source (ProseMirror, Lexical, BlockNote, AppFlowy) et les adapte au contexte Devotion
- L'éditeur reste 100% du code Devotion, mais l'inspiration est libre
- Les décisions d'architecture restent prises par l'utilisateur, pas déléguées à l'IA

---

## Finding #7 — Dashboards context-aware trop ambitieux dès le départ

**Le problème :** Les dashboards context-aware (heure/lieu/événement) étaient présentés comme fondamentaux alors que ce sont des features avancées qui triplent la complexité d'un dashboard statique composable.

### Résolution

**Dashboards statiques composables avec phasage en 3 étapes, contexte délégué au système d'automations**

#### Phasage

| Phase | Livrable | Principe |
|---|---|---|
| **V1 — Dashboard statique composable** | Layout + bibliothèque de widgets + configuration + persistence | Page de widgets comme Home Assistant, mais statique |
| **V2 — Multi-pages + contexte via automations** | Plusieurs dashboards swipables + automations qui activent le bon dashboard selon le contexte | Ajoute juste des triggers/actions, réutilise les automations |
| **V3 — Widgets dynamiques (optionnel)** | Widgets qui s'adaptent au contexte en temps réel | Reporté — à évaluer selon besoin réel après V2 |

#### Principe architectural — contexte dans les automations, pas dans les dashboards

Le contexte (heure, lieu, événement, état capteur) est géré **entièrement par le système d'automations** du Finding #6 :

- **Trigger** : arrivée zone, heure, événement, état de propriété
- **Action** : afficher tel dashboard sur tel device
- Les dashboards restent statiques et composables — ce qui change c'est quel dashboard est affiché

**Avantage** : pas de nouveau système. Le contexte est une utilisation avancée des automations déjà prévues.

#### Couverture de l'exemple fondateur (rentrer chez soi / partir)

Résolu en V2 avec 2 dashboards + 2 automations :

- Dashboard "Rentre à la maison" — widget température intérieure, messages, calendrier du soir, listes de courses
- Dashboard "Matin" — widget météo, rdv du jour, briefing
- Automation `trigger: arrivée zone domicile` → `action: afficher "Rentre à la maison" sur écran mural`
- Automation `trigger: 07h00 weekdays` → `action: afficher "Matin" sur écran mural`

#### Set de widgets V1

- Texte / markdown
- Liste d'items d'une database (avec filtre)
- Métriques (nombre, somme, moyenne, min, max)
- Calendrier (vue locale ou globale transversale)
- État d'un objet (capteur, appareil, propriété)
- Graphique simple (ligne, barre, pie)
- Embed (iframe vers outil externe)
- Image / média
- Vue globale sauvegardée

#### Extensibilité via plugins

- Plugins peuvent ajouter de nouveaux widgets via l'interface contractuelle du Finding #11
- Chaque widget respecte un contrat imposé par le socle
- Isolation : un widget plugin en crash ne casse pas le dashboard entier

#### Support multi-device

- Dashboard portable entre devices (web, mobile, écran mural, wearable)
- Adaptation responsive selon la taille d'écran
- Chaque device peut avoir son dashboard actif propre, contrôlé par les automations

#### Persistence et partage

- Chaque dashboard est un objet de première classe dans Devotion
- Protégé par Zanzibar : personnel, foyer, partagé ponctuel
- Versionné, révocable, éditable

---

## Finding #10 — Calendrier cross-platform (protocoles)

**Le problème :** "Compatible avec iCloud, Android, Windows" n'est pas une spécification. Chaque plateforme a ses standards (CalDAV) ou ses APIs propriétaires (Microsoft Graph, Google API).

### Résolution

**Devotion = serveur CalDAV/CardDAV natif + ingestion en lecture seule des calendriers externes, phasée**

#### Phase 1 — Devotion comme serveur CalDAV/CardDAV

Devotion expose des endpoints standards (RFC 4791 et RFC 6352) accessibles à n'importe quel client standard.

| Plateforme | Mécanisme |
|---|---|
| iOS / iPadOS / macOS | Apple Calendar → CalDAV natif |
| Android | DAVx5 (app tierce open source) → CalDAV |
| Windows | Thunderbird / eM Client → CalDAV |
| Linux | Evolution / Thunderbird / KOrganizer → CalDAV |

**Authentification** :
- OAuth2 pour les clients qui le supportent
- App-specific passwords pour les autres
- Tunnel Tailscale/Wireguard (Finding #12) pour l'accès hors LAN

#### Phase 2 — Ingestion en lecture seule des calendriers externes

Plugins dédiés :
- **Plugin Google Calendar** — OAuth2, Google Calendar API
- **Plugin iCloud Calendar** — CalDAV avec app-specific password
- **Plugin Outlook / Microsoft 365** — Microsoft Graph API avec OAuth2

**Principe strict : lecture seule.** Modifications dans le calendrier d'origine, Devotion re-ingère. Évite boucles de sync et bugs de bidirectionnalité.

#### Phase 3 — Synchronisation bidirectionnelle (reportée)

À évaluer uniquement si l'usage réel démontre un besoin réel après Phase 2. Hypothèse de travail : Phase 1 + Phase 2 couvrent 90% des cas, la bidirectionnalité ajoute 10x de complexité pour peu de valeur.

#### Gestion des cas limites

| Cas limite | Stratégie |
|---|---|
| Événements récurrents (RRULE) | Implémentation stricte iCalendar RFC 5545, tests extensifs |
| Fuseaux horaires | Stockage UTC + TZ d'origine, affichage dans TZ du client |
| Heure d'été | Base de données IANA (tzdata), pas de calcul manuel |
| Exceptions de récurrence | Support EXDATE et overrides d'occurrence |
| Invités et RSVP | Phase 1 : liste basique. Phase 3 si besoin. |
| Conflits CalDAV | CRDT sur propriétés modifiables, fallback versioning |

#### Intégration avec le reste de Devotion

- Événements dans une database "Calendrier" (ou plusieurs : Personnel, Foyer, Pro...)
- Tags sémantiques `is-event` ou `is-deadline` (Finding #3)
- Apparition automatique dans la vue globale calendrier transversale — killer feature
- Filtrables, queryables par le query engine
- Permissions Zanzibar (Finding #8)
- CRDT (Finding #12) pour les conflits de sync

#### Limites acceptées

- Microsoft 365 nécessite Graph API (pas CalDAV fiable)
- Google Calendar features avancées (Meet, notifs custom) non importées
- Bidirectionnalité avec APIs propriétaires reportée

---

## Synthèse — Cohérence architecturale

### Les 12 résolutions forment un ensemble cohérent

Les décisions s'emboîtent naturellement et se renforcent mutuellement :

- Le **query engine** (#3) dépend des **tags sémantiques** qui dépendent de la classification **Type/Décorateur/Tag** (#4)
- Les **workflows LLM** (#6) utilisent les permissions **Zanzibar** (#8) pour calculer leur niveau de risque
- La **déduplication** (#9) s'appuie sur les **tags sémantiques** (#3) et le **LLM local** (#2)
- Les **dashboards** (#7) délèguent le contexte au système d'**automations** (#6)
- L'**intégration calendrier** (#10) alimente la **killer feature** (#3) via les tags sémantiques
- Le **multi-utilisateur Zanzibar** (#8) s'applique à tous les objets (blocks, databases, vues, dashboards, workflows, audit log, events)
- La **réplication offline** (#12) utilise les mêmes tags que le reste pour définir ce qui est local
- Le **contrat plugin** (#11) respecte toutes les décisions transversales

### Composants transversaux du socle

Les résolutions définissent 8 composants fondamentaux du socle :

1. **Éditeur blocks** (ProseMirror comme moteur, set complet Devotion)
2. **Système de données** (Types + Décorateurs + Tags)
3. **Permissions Zanzibar**
4. **Query engine** (tags sémantiques + index inversé + moteur structuré)
5. **Système d'automations** (4 niveaux de risque + audit + cascade)
6. **Système de capture** (Event racine + Sources multiples + déduplication)
7. **Système de réplication** (3 zones réseau + CRDT)
8. **Système de plugins** (manifest + event bus + databases partagées + sandbox)

### Composants transversaux de l'IA

Le LLM est dual, pensé dès la conception :

- **LLM local** sur le serveur — lit les données sensibles, permet les corrélations privées
- **Micro-LLM embarqué** sur chaque device client — offline, actions basiques
- **LLM cloud optionnel** — uniquement pour tâches gourmandes sur données non sensibles, avec déverrouillage ponctuel pour accès aux données sensibles

### Philosophie cohérente

Toutes les résolutions respectent les 6 valeurs fondamentales de la session 001 :

1. **Sérénité mentale** — déduplication, capture omnivore, vues globales
2. **Souveraineté** — self-hosted, zero-knowledge, tunnel auto-provisionné, metadata layer indépendant
3. **Effort minimal** — capture multi-canal, LLM qui propose, automations
4. **Fiabilité** — validation humaine, audit log, niveaux de risque, CRDT
5. **Vue d'ensemble** — query engine, vues globales, dashboards
6. **Facilité** — interface double builder/LLM, défauts simples, permissions granulaires optionnelles

### Feuille de route consolidée (phasage par valeur livrée)

| Jalon | Composants socle livrés | Valeur utilisateur |
|---|---|---|
| **J1 — Socle éditeur** | Éditeur blocks (ProseMirror+Devotion) + Types/Décorateurs/Tags + Databases + Zanzibar (basique) + Vues locales | Premières notes, première database manuelle |
| **J2 — Killer feature** | Query engine + tags sémantiques + vues globales transversales + calendrier global + serveur CalDAV/CardDAV natif | Vue unifiée de toutes les dates, calendrier accessible depuis tous devices |
| **J3 — Douleur n°1** | Pipeline de capture (photo + forward mail) + Event/Sources + déduplication basique + plugin Finances | Gestion documentaire fonctionne vraiment |
| **J4 — IA native** | LLM local + micro-LLM embarqué + automations + audit log + niveaux de risque | Capture auto-catégorisée, premières automations, corrélations privées |
| **J5 — Offline et multi-device** | Architecture 3 zones réseau + CRDT + réplication sélective + tunnel WAN auto-provisionné | Usage mobile complet, offline fonctionnel |
| **J6 — Extension** | Plugins domotique, santé, media, email, photos + dashboards statiques | Couverture des domaines de vie, widgets composables |
| **J7 — Contexte et raffinement** | Dashboards multi-pages + context-aware via automations + ingestion calendriers externes | Expérience immersive, unification totale |

---

## Checklist — Rien oublié ?

### Findings traités

- [x] Finding #1 — Frontière intégrer vs réimplémenter
- [x] Finding #2 — Zero-knowledge vs IA qui croise tout
- [x] Finding #3 — Query engine cross-database
- [x] Finding #4 — Frontière types vs tags
- [x] Finding #5 — MVP blocks vs set complet
- [x] Finding #6 — Scope et réutilisation des workflows LLM
- [x] Finding #7 — Dashboards context-aware
- [x] Finding #8 — Multi-utilisateur dans le modèle de données
- [x] Finding #9 — Déduplication dans la capture omnivore
- [x] Finding #10 — Protocoles calendrier cross-platform
- [x] Finding #11 — Définition du contrat plugin
- [x] Finding #12 — Synchronisation offline/online

### Composants mentionnés dans les sessions originales et confirmés ici

- [x] Blocks + Databases + Pages + Widgets
- [x] Types de propriétés (texte, nombre, date, booléen, select, multi-select, relation, fichier, API/embed, formule, rollup)
- [x] Vues locales (tableau, kanban, calendrier, galerie, timeline)
- [x] Vues globales transversales
- [x] Relations (lien + agrégation)
- [x] Automations (trigger → condition → action)
- [x] Dashboards de widgets composables
- [x] Capture omnivore (7 modes)
- [x] Hiérarchie de sensibilité des données
- [x] Pipeline documentaire (douleur n°1)
- [x] Intégration Claude Code
- [x] Self-hosted / souveraineté
- [x] Extensibilité par plugins

### Valeurs fondamentales préservées

- [x] Sérénité mentale
- [x] Souveraineté des données
- [x] Effort minimal
- [x] Fiabilité avant tout
- [x] Vue d'ensemble
- [x] Facilité d'utilisation

### Questions ouvertes restantes (non traitées ici car hors scope des findings)

- Stack technique détaillée (choix de base de données, format de stockage des CRDT, impl Zanzibar...)
- Spec détaillée des endpoints API socle ↔ plugins
- Design UI concret (wireframes, interactions)
- Stratégie de tests
- Modèle de déploiement (Docker Compose, Kubernetes, binaire standalone...)
- Licensing (GPL v3 déjà choisi, mais implications pour les plugins tiers ?)
- Stratégie d'onboarding utilisateur

Ces points relèvent de la phase de cadrage technique (next step), pas du cadrage fonctionnel.

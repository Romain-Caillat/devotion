---
stepsCompleted: [1, 2, 3, 4]
inputDocuments: []
session_topic: 'Socle Notion-like de Devotion — modèle de données, propriétés, vues, blocks, relations'
session_goals: 'Cadrer les concepts fondamentaux du coeur de la plateforme avant de coder'
selected_approach: 'ai-recommended'
techniques_used: ['first-principles-thinking', 'analogical-thinking', 'morphological-analysis']
ideas_generated: [28]
context_file: ''
session_active: false
workflow_completed: true
facilitation_notes: 'User makes sharp architectural decisions quickly. Key insight: the SQL analogy for types vs tags. Strong opinions on what to keep vs discard from existing tools.'
---

# Brainstorming Session Results

**Facilitator:** Rcaillat
**Date:** 2026-04-07

## Session Overview

**Topic:** Socle Notion-like de Devotion — modèle de données, propriétés, vues, blocks, relations
**Goals:** Cadrer les concepts fondamentaux du coeur de la plateforme avant de coder
**Parent Session:** brainstorming-session-2026-04-07-001.md (cadrage global Devotion)

### Session Setup

_Session ciblée sur le design du socle. Approche AI-recommended avec 3 techniques : First Principles Thinking → Analogical Thinking → Morphological Analysis._

## Technique Selection

**Approach:** AI-Recommended Techniques

**Recommended Techniques:**

- **First Principles Thinking:** Déconstruire Notion pour identifier les primitives irréductibles du modèle
- **Analogical Thinking:** Confronter les primitives à d'autres modèles (Obsidian, Airtable, filesystem, SQL)
- **Morphological Analysis:** Structurer systématiquement la matrice blocks × propriétés × vues × relations

**AI Rationale:** On part du connu (Notion) qu'on déconstruit, on enrichit avec des inspirations externes, puis on structure le résultat en modèle complet. Séquence qui évite de copier aveuglément.

## Technique Execution Results

### First Principles Thinking — Déconstruire Notion

**Interactive Focus:** Identifier les primitives irréductibles du modèle en partant de Notion

**Principes fondamentaux identifiés :**

**1. Dualité Blocks + Databases — Modèle éprouvé, on le garde**
- Block = plus petite unité de contenu, nestable (texte, image, heading, toggle, embed...)
- Database = collection d'objets (pages) avec propriétés typées, filtrables, triables
- Chaque entrée de database = une page (block container)
- Pas de fusion block/database — la distinction est éprouvée par Notion et d'autres

**2. Types = Essence, Tags = Comportements (Analogie SQL)**
- **Types de propriétés** (nature de la donnée) :
  - Texte, Nombre, Date, Booléen
  - Select, Multi-select
  - Relation (lien entre objets)
  - Fichier/Pièce jointe
  - API/Embed (connexion à un service externe)
  - Formule, Rollup
- **Tags/comportements** (enrichissement sans toucher au socle) :
  - `encrypted` — chiffrement zero-knowledge
  - `workflow` — transitions d'état
  - `required` — obligatoire
  - `indexed` — recherche optimisée
  - `auto-captured` — rempli par le pipeline de capture
  - `shared` — partageable avec un tiers
- Nouveaux types et tags ajoutés à la demande — pas de sur-engineering

**3. Set complet de blocks dès le départ**
- Texte, Heading (H1-H3), Liste (bullets, numbered, toggle), Image, Video, Embed, Code, Quote, Divider, Table, Callout, etc.
- Base riche pour que les plugins ajoutent des blocks spécifiques plus tard (widget domotique, graphique financier...)

**Creative Breakthrough:** L'analogie SQL pour distinguer types (data types) et tags (constraints/behaviors) — donne un modèle mental clair et extensible.

---

### Analogical Thinking — S'inspirer d'ailleurs

**Interactive Focus:** Confronter le modèle aux patterns d'autres outils

**Inspirations retenues :**

**1. Airtable → Automations/Workflows déclaratifs**
- "Quand X alors Y" sur les données
- Créables par l'utilisateur OU par le LLM en langage naturel
- Le format doit être lisible par un humain ET par un LLM — déclaratif, pas du code
- Colle parfaitement avec la valeur "effort minimal"

**2. Home Assistant → Dashboards de widgets composables**
- Pages de widgets comme un iPad — swipable, composable
- Multi-pages par contexte (domotique, finances, santé...)
- **Context-aware** : le contenu s'adapte à l'heure, la géolocalisation, l'événement
  - Rentrer chez soi → température intérieure
  - Partir le matin → météo du jour
- Écran mural dans la maison comme support de dashboard

**Inspiration écartée :**

**3. Obsidian graph view → Écarté**
- Visuellement intéressant mais gadget — pas de valeur d'usage réelle pour le projet

---

### Morphological Analysis — Structurer le modèle

**Interactive Focus:** Croisement systématique de tous les axes pour valider le modèle complet

**Croisement 1 : Vues locales + globales**

- **Vues locales** — liées à 1 database : tableau, kanban, calendrier, galerie, timeline
- **Vues globales** — transversales multi-database via query engine
  - Par type de propriété : "tout ce qui a une date"
  - Par tag : "tout ce qui est tagué workflow"
  - Par query libre : requête composée type SQL
  - Les trois niveaux sont compatibles — ce sont des niveaux de complexité de la même requête
- **Killer feature vs Notion** : le calendrier global qui aspire toutes les dates de toutes les databases

**Croisement 2 : Automations × portée**

- Structure : Trigger → Condition → Action
- **Aucune limite de portée** : modifier des données, envoyer des notifs, piloter des appareils IoT, créer des objets
- **Modèle de confiance pour le LLM :**
  - LLM crée un nouveau workflow → template non validé → validation humaine obligatoire
  - Template déjà validé par l'utilisateur → exécution directe
  - Workflow créé par l'utilisateur → validé par défaut
  - Le LLM gagne la confiance workflow par workflow — ni carte blanche, ni blocage permanent

**Croisement 3 : Relations × vues globales**

- Les relations servent un double usage :
  - **Lier** des objets entre eux (facture → fournisseur)
  - **Agréger** des données pour les vues globales (query cross-database)

### Creative Facilitation Narrative

_Session efficace et tranchée. L'utilisateur fait des choix architecturaux rapides et bien argumentés. Moment clé : l'analogie SQL pour types vs tags, qui a structuré toute la réflexion sur l'extensibilité. Autre moment fort : le rejet net du graph Obsidian ("gadget") et l'adoption immédiate des automations Airtable + dashboards Home Assistant. La décision sur la validation des workflows LLM montre une pensée mature sur la confiance humain-IA._

### Session Highlights

**User Creative Strengths:** Décisions rapides et assumées, pensée par analogie (SQL), pragmatisme (garder ce qui marche, jeter le superflu)
**AI Facilitation Approach:** Déconstruction progressive, confrontation avec des outils existants, croisements matriciels
**Breakthrough Moments:** (1) Analogie SQL types/tags (2) Vues globales transversales comme killer feature (3) Modèle de confiance workflow par workflow pour le LLM
**Energy Flow:** Direct et efficace, pas de digressions, décisions nettes

## Idea Organization and Prioritization

### Le Modèle Conceptuel du Socle Devotion

#### Primitives

| Primitive | Rôle | Détail |
|---|---|---|
| **Block** | Contenu nestable | Set complet Notion (texte, heading, liste, toggle, image, video, embed, code, quote, divider, table, callout...). Extensible par plugins. |
| **Database** | Collection structurée | Propriétés typées, filtrables, triables, avec vues locales et globales |
| **Page** | Container | Block qui contient d'autres blocks. Entrée de database. |
| **Widget** | Brique de dashboard | Affiche une donnée, une vue, un état. Composable sur les dashboards. |

#### Système de données

| Couche | Éléments | Extensibilité |
|---|---|---|
| **Types** (essence) | Texte, Nombre, Date, Booléen, Select, Multi-select, Relation, Fichier, API/Embed, Formule, Rollup | Nouveaux types à la demande |
| **Tags** (comportements) | encrypted, workflow, required, indexed, auto-captured, shared | Plugins ajoutent de nouveaux tags sans toucher au socle |

#### Système de vues

| Niveau | Types | Mécanisme |
|---|---|---|
| **Vue locale** | Tableau, Kanban, Calendrier, Galerie, Timeline | Liée à 1 database |
| **Vue globale** | Query transversale | Query engine type SQL — par type, par tag, ou query libre. Killer feature. |
| **Dashboard** | Pages de widgets | Multi-pages, composables, context-aware (heure/lieu/événement) |

#### Système d'automations

| Composant | Détail |
|---|---|
| **Structure** | Trigger → Condition → Action |
| **Format** | Déclaratif, lisible par humain ET LLM |
| **Portée** | Sans limite (données, notifs, IoT, création d'objets) |
| **Création** | Par l'utilisateur (validé par défaut) OU par le LLM (validation au premier usage, réutilisable ensuite) |

#### Système de relations

| Usage | Exemple |
|---|---|
| **Lien entre objets** | Facture → Fournisseur, Appareil → Pièce de la maison |
| **Agrégation pour vues globales** | Toutes les dates de toutes les databases → calendrier global |

### Inspirations adoptées vs écartées

| Source | Emprunté | Statut |
|---|---|---|
| **Notion** | Blocks + Databases + Pages + Vues locales | Fondation |
| **Airtable** | Automations/workflows déclaratifs | Adopté |
| **Home Assistant** | Dashboards widgets composables context-aware | Adopté |
| **SQL** | Analogie types/contraintes pour le modèle de données | Adopté comme principe |
| **Obsidian** | Graph view | Écarté (gadget) |

### Décisions architecturales clés

1. **Dualité blocks/databases** — on ne fusionne pas, le modèle Notion est éprouvé
2. **Types vs Tags** — séparation nette, extensible par plugins
3. **Vues globales transversales** — différenciation majeure vs Notion
4. **Workflows validés par confiance** — LLM gagne la confiance template par template
5. **Set complet de blocks dès le départ** — base riche pour les plugins futurs
6. **Dashboards context-aware** — adaptation automatique heure/lieu/événement

## Session Summary and Insights

**Key Achievements:**

- Modèle conceptuel complet du socle, prêt à être traduit en spécifications techniques
- Séparation claire types/tags qui garantit l'extensibilité sans complexifier le coeur
- Identification d'une killer feature (vues globales transversales) qui différencie Devotion de Notion
- Modèle de confiance LLM pour les workflows — ni trop permissif, ni trop restrictif
- Inspirations empruntées à Airtable et Home Assistant, intégrées de façon cohérente

**Session Reflections:**

Session ciblée et efficace. Le socle de Devotion n'est pas une copie de Notion — c'est un modèle qui prend ce qui fonctionne (blocks, databases), l'enrichit avec des concepts d'ailleurs (automations déclaratives, dashboards context-aware), et ajoute des innovations propres (vues globales, système types/tags, validation de confiance LLM). Le tout reste cohérent avec les 6 valeurs fondamentales de la session 001.

**Next Steps:**

1. Traduire ce modèle conceptuel en spécifications techniques pour le socle
2. Définir le schéma de base de données (ironie : une database pour designer le système de databases)
3. Prototyper le block editor + le système de propriétés typées
4. Implémenter une première vue locale (tableau) puis la première vue globale (calendrier)

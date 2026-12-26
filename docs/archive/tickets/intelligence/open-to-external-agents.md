# `intelligence/open-to-external-agents` · doing (livré, essayé avec Claude le 1er nov. 2026)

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

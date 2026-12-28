# `intelligence/connect-claude-everywhere` · doing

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

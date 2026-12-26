# `calendar-server/enrich-calendar-events` · doing (livré, iPhone jamais essayé)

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

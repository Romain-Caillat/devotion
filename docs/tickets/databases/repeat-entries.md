# databases/repeat-entries · Create what comes back every month

**State** : to specify

**Implements** : to define with the specification

**Goal** : Rent, subscriptions and maintenance appear on their own, ready to tick.

**Scope** :

- An entry can repeat: every week, month or year, until a date or for good.
- The next one is created ahead of time, with the same values and a new date.
- Changing one can change only that one, or all the following ones.
- To settle: whether a missed one is still created after the server was off.

**Done when** : A monthly rent set once gives one entry a month, never two, and shows in the calendar.

**Start** : Reminders come from `alerts/send-push-notifications`. No recurrence exists in Devotion's own entries: only calendars read from elsewhere have it.

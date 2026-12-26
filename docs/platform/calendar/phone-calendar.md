# Calendars served to the phone

**State** : settled · 2026-10-28

**Resolves** : [Only chosen columns leave for the phone's calendar](../../rules/calendar/only-chosen-columns-leave.md)

**Solution** : Each date column is a read-only calendar. A setting on the database names the extra columns.

**Diagram** :

```text
properties.calendarEvent {location, description, alarmMinutes}
```

**How** : 

- **Calendar events carry only the title unless the database says so** (`properties.calendarEvent` = {location?, description?, alarmMinutes?}, enrich-calendar-events): columns are named, read through `protected_value::cleartext`.

Reference: [caldav.md](../../caldav.md), [external-calendars.md](../../external-calendars.md).

**Tickets** : [`trials/try-the-iphone`](../../tickets/trials/try-the-iphone.md)

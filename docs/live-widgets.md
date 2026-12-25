# Live widgets

A dashboard's "Live" widget shows the current state of the machine around
Devotion: which services answer, who is on the Minecraft server, what is being
played on Jellyfin. Nothing is
stored and there is no history.

Devotion does not probe anything itself. The operator runs a collector and names
it in `.env`:

```
DEVOTION_LIVE_URL=http://192.168.1.180:8092/live
DEVOTION_LIVE_TOKEN=<the collector's secret>
```

Both unset: the widget says that no collector is set.

## Who sees it

`GET /api/live` answers an administrator, in person, on a trusted device. On a
shared dashboard, everyone else (members, wall screens, restricted devices,
share links, agents) sees a neutral line. The dashboard stores the panel's name
only, never a value.

## What the collector answers

`GET DEVOTION_LIVE_URL` with the header `X-Statut-Secret`, 10 s and 1 MiB at
most, no redirect:

```json
{
  "at": 1798160000000,
  "panels": {
    "services": { "services": [
      { "name": "Jellyfin", "url": "https://…", "status": "up", "ms": 12,
        "icon": "data:image/png;base64,…" }
    ] },
    "minecraft": { "online": true, "title": "…", "address": "…", "url": "https://…",
      "playersOnline": 1, "playersMax": 20, "players": ["Noa"] },
    "jellyfin": { "online": true, "url": "https://…", "streams": [
      { "user": "Noa", "title": "…", "detail": "S1E2 · …", "device": "TV",
        "paused": false, "mode": "direct", "position": 60, "duration": 5400 }
    ] }
  }
}
```

`status` is `up`, `slow` or `down`. `mode` is `direct`, `light` (sound or
container converted) or `video` (picture converted); times are in seconds. A
panel left out shows "Nothing to show". Visible widgets share one request every
15 seconds; a hidden tab asks nothing.

## Adding a panel

1. its name in `LIVE_PANELS`, in `widget_service.rs` and in `front/src/lib/live.ts`;
2. its parser in `live.ts` and its body in `LiveWidgetBody.tsx`;
3. its texts under `dashboard:live.panel`, in French and English.

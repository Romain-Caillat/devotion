/**
 * Story 4.4 — shown when a guest share link has expired or been
 * revoked (the token no longer validates). No login prompt, no retry —
 * a guest has no account to fall back to.
 */
export function GuestLinkExpired() {
  return (
    <div
      className="flex min-h-screen flex-col items-center justify-center gap-3 px-6 text-center"
      data-testid="guest-link-expired"
    >
      <h1 className="text-2xl font-semibold text-foreground">This link has expired</h1>
      <p className="max-w-md text-sm text-muted-foreground">
        This sharing link has expired or been revoked. Ask the person who shared it for a new
        link.
      </p>
    </div>
  )
}

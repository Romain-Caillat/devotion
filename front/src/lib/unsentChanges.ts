/**
 * access/account-menu — what signing out would leave behind: edits of
 * the signed-in account the server does not have yet (titles and
 * bodies in the save queue, page bodies edited live while offline).
 * They stay on this device under the account's id and are sent at its
 * next sign-in here, but not before.
 */
import { flushAll, hasUnsentEdits } from './saveQueue'
import { hasOfflineStates, replayOfflineStates } from './liveBody'

export function hasUnsentChanges(): boolean {
  return hasUnsentEdits() || hasOfflineStates()
}

/** Give waiting edits one chance to reach the server, for at most
 *  `timeoutMs`: a server that does not answer must not hold the
 *  sign-out. */
export async function trySendingUnsentChanges(timeoutMs = 3_000): Promise<void> {
  let timer: ReturnType<typeof setTimeout> | undefined
  const deadline = new Promise<void>((resolve) => {
    timer = setTimeout(resolve, timeoutMs)
  })
  try {
    await Promise.race([
      Promise.allSettled([flushAll(), replayOfflineStates()]).then(() => undefined),
      deadline,
    ])
  } finally {
    clearTimeout(timer)
  }
}

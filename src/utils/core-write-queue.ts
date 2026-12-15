/**
 * Runs full-document dw-core writes one at a time, in the order they were
 * requested. `save_settings` and the voice-library saves are last-write-wins,
 * so an older request must not be allowed to finish after a newer one.
 */
export function createCoreWriteQueue(): (write: () => Promise<unknown>) => void {
  let chain: Promise<unknown> = Promise.resolve()
  return (write) => {
    chain = chain.catch(() => undefined).then(write)
  }
}

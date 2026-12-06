import { rm } from 'node:fs/promises'

/** Removes the run's database, with SQLite's journal files. */
export default async function teardown() {
  const db = process.env.LEDGER_E2E_DB
  if (!db) return
  await Promise.all(['', '-wal', '-shm', '-journal'].map((suffix) => rm(db + suffix, { force: true })))
}

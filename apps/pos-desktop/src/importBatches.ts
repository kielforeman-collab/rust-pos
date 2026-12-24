// Batched upload for the GUI product import (see productImport.ts).
//
// The confirm step POSTs parsed rows to POST /pos/inventory/import,
// which upserts by SKU. A full master (2,771 rows) takes a while in
// one request, and the screen had no progress UI — only a disabled
// button. So the upload is split into batches of 250 rows, each
// POSTed through the same importProducts() call; the backend upserts
// row by row with no wrapping transaction, so splitting the upload
// is behavior-preserving. Progress (rows sent + running
// created/updated/failed counts) is reported after every batch so
// the screen can show a determinate progress bar.
//
// A batch that fails (network / server error) stops the upload: the
// rows already sent stay imported, and the thrown ImportBatchError
// carries the partial progress so the screen can say exactly how
// far it got.

import type { ProductImportResponse, ProductImportRow } from './types'

/** Rows per POST; small enough to keep each request quick. */
export const IMPORT_BATCH_SIZE = 250

export interface ImportProgress {
  /** Batches completed so far. */
  batchesDone: number
  /** Total batches the upload is split into. */
  batchesTotal: number
  /** Rows sent so far (across all completed batches). */
  done: number
  /** Total rows to send. */
  total: number
  created: number
  updated: number
  failed: number
}

export type ImportBatchFn = (
  rows: ProductImportRow[],
  refreshTypeUom: boolean,
) => Promise<ProductImportResponse>

/** Thrown when a batch fails mid-upload. `progress` is how far the
 * upload got — the rows in completed batches are already imported. */
export class ImportBatchError extends Error {
  readonly progress: ImportProgress
  constructor(progress: ImportProgress, cause: unknown) {
    const reason = cause instanceof Error ? cause.message : String(cause)
    super(`Import stopped after ${progress.done} of ${progress.total} rows: ${reason}`)
    this.name = 'ImportBatchError'
    this.progress = progress
  }
}

/** Thrown when the operator cancels between batches. Batches
 * already sent stay imported — `progress` says exactly how far
 * it got ("stopped at batch N"). */
export class ImportCancelledError extends Error {
  readonly progress: ImportProgress
  constructor(progress: ImportProgress) {
    super(
      `Import stopped at batch ${progress.batchesDone} of ${progress.batchesTotal} — ` +
        `${progress.done} of ${progress.total} rows sent; earlier batches are imported.`,
    )
    this.name = 'ImportCancelledError'
    this.progress = progress
  }
}

/**
 * Upload `rows` in batches of IMPORT_BATCH_SIZE through `importFn`,
 * reporting progress after every batch. Resolves with the accumulated
 * totals on success; throws ImportBatchError (with partial progress)
 * when a batch fails. An empty row list resolves with zero totals
 * and calls neither importFn nor onProgress.
 */
export async function importRowsInBatches(
  rows: ProductImportRow[],
  refreshTypeUom: boolean,
  importFn: ImportBatchFn,
  onProgress: (progress: ImportProgress) => void,
  signal?: AbortSignal,
): Promise<ProductImportResponse> {
  const total = rows.length
  const batchesTotal = Math.ceil(total / IMPORT_BATCH_SIZE)
  const result: ProductImportResponse = { created: 0, updated: 0, failed: 0, failures: [] }
  if (total === 0) return result
  for (let start = 0; start < total; start += IMPORT_BATCH_SIZE) {
    // Cancel lands between batches: a batch already in flight
    // finishes (its rows are imported), the next never starts.
    if (signal?.aborted) {
      throw new ImportCancelledError({
        batchesDone: start / IMPORT_BATCH_SIZE,
        batchesTotal,
        done: start,
        total,
        created: result.created,
        updated: result.updated,
        failed: result.failed,
      })
    }
    const batch = rows.slice(start, start + IMPORT_BATCH_SIZE)
    let res: ProductImportResponse
    try {
      res = await importFn(batch, refreshTypeUom)
    } catch (e) {
      throw new ImportBatchError(
        {
          batchesDone: start / IMPORT_BATCH_SIZE,
          batchesTotal,
          done: start,
          total,
          created: result.created,
          updated: result.updated,
          failed: result.failed,
        },
        e,
      )
    }
    result.created += res.created
    result.updated += res.updated
    result.failed += res.failed
    result.failures.push(...res.failures)
    onProgress({
      batchesDone: start / IMPORT_BATCH_SIZE + 1,
      batchesTotal,
      done: Math.min(start + batch.length, total),
      total,
      created: result.created,
      updated: result.updated,
      failed: result.failed,
    })
  }
  return result
}
